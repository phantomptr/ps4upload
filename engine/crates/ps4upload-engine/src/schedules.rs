//! Automations (scheduled tasks), run by the engine at a time of day: `GET/POST /api/schedules`,
//! `POST /api/schedules/{id}`, `POST /api/schedules/{id}/remove`, `POST /api/schedules/{id}/run`,
//! `POST /api/schedules/{id}/stop`.
//!
//! A task is daily, weekly (on chosen days) or once, at a wall-clock time of the person's clock,
//! and does a list of `steps` for a PS4 (automations.rs): wake it, install new packages from a
//! folder, run the queue, back up saves, look for leftovers, rest mode, or only a reminder. One
//! step alone is kept as the `action` it was before there were steps (`save_backup`,
//! `cleanup_scan`, `rest`, `reminder`); every other list has the action `steps`.
//!
//! The engine runs them, so they happen with no app window open while the engine runs. On one PS4
//! they run one at a time: one that comes due meanwhile is next. A run that came due while the
//! engine was not running is not done late (more than 15 minutes): it is marked missed, and the
//! app shows it. A run the engine was closed in the middle of is not started again.
//!
//! The clock: each task keeps the time zone of the app that made it (`tz`, `Europe/Berlin`), so
//! summer time needs nobody. A task from before that takes the zone of the next app that looks; a
//! client that only sends an offset from UTC (`tz_offset_min`, minutes east) moves the tasks that
//! have no zone. Kept in `<data dir>/schedules.json`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use jiff::tz::{Offset, TimeZone};
use jiff::{civil, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::automations::{check_steps, Memory, Step, StepResult};
use crate::{api_err, AppState};

pub const FILE: &str = "schedules.json";
/// How late a run may still start.
pub const CATCH_UP_MS: u64 = 15 * 60 * 1000;
const MAX_TASKS: usize = 100;
const MAX_LABEL_CHARS: usize = 100;
const DAY_MS: i64 = 86_400_000;
/// A task's times further ahead than this are from a clock that was wrong then. (A run dealt with
/// today can be a little over a day ahead: the person's clock moved west, [`moved_due`].)
const WRONG_CLOCK_MS: u64 = 2 * DAY_MS as u64;
/// 2026-12-01, before there was a PS4Upload: an earlier time is from a clock not set yet (a small
/// computer starts at 1970 until it has asked the network), and says nothing about any task.
const CLOCK_SET_MS: u64 = 1_796_083_200_000;
/// How often a task's work is looked at while it runs.
const POLL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    SaveBackup,
    CleanupScan,
    Rest,
    Reminder,
    /// Its `steps`, in order.
    Steps,
}

impl Action {
    /// As it is stored, and as alerts.rs knows it.
    fn name(self) -> &'static str {
        match self {
            Action::SaveBackup => "save_backup",
            Action::CleanupScan => "cleanup_scan",
            Action::Rest => "rest",
            Action::Reminder => "reminder",
            Action::Steps => "steps",
        }
    }

    /// The one step it stands for.
    fn step(self) -> Option<Step> {
        Some(match self {
            Action::SaveBackup => Step::BackUpSaves,
            Action::CleanupScan => Step::CleanupScan,
            Action::Rest => Step::Rest,
            Action::Reminder => Step::Reminder,
            Action::Steps => return None,
        })
    }

    /// The action that does just `steps`, else [`Action::Steps`].
    fn of(steps: &[Step]) -> Action {
        [
            Action::SaveBackup,
            Action::CleanupScan,
            Action::Rest,
            Action::Reminder,
        ]
        .into_iter()
        .find(|a| a.step().as_slice() == steps)
        .unwrap_or(Action::Steps)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    Daily,
    Weekly,
    Once,
}

/// How the last run went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub at_ms: u64,
    pub ok: bool,
    /// What it did or why not, in words.
    pub message: String,
    /// A reason token when it did not (`busy`, `helper_not_running`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Figures: backed-up games, leftovers found and their bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figures: Option<Value>,
    /// How each step went, in order. (None from an engine before 0.0.39, or a run cut off.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepResult>,
}

impl RunResult {
    /// A run that did `steps`.
    fn of(steps: Vec<StepResult>) -> RunResult {
        let failed = steps.iter().find(|s| !s.ok);
        RunResult {
            at_ms: crate::logs::now_ms(),
            ok: failed.is_none(),
            message: steps
                .iter()
                .map(StepResult::words)
                .collect::<Vec<_>>()
                .join("; "),
            reason: failed.map(|s| s.reason.clone().unwrap_or_else(|| s.code.clone())),
            figures: steps.iter().find_map(|s| s.figures.clone()),
            steps,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub label: String,
    pub action: Action,
    /// What it does, for the action `steps`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    /// The PS4 (every task but one that only reminds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addr: Option<String>,
    pub repeat: Repeat,
    /// `HH:MM` on the person's clock (daily, weekly).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// 0 Sunday to 6 Saturday (weekly).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<u8>,
    /// When, for `once`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    /// The time zone `time` is in, as its IANA name; None: the offset the engine keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
    pub enabled: bool,
    /// Runs due before this are neither run nor missed (added, or switched on, then).
    pub armed_ms: u64,
    /// The latest due time dealt with (run or missed).
    #[serde(default)]
    pub last_due_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<RunResult>,
    /// The latest run that came due while the engine could not start it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed_ms: Option<u64>,
    /// It runs since then. Still there when the engine starts: it was closed in the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    /// The packages it installed from its folder.
    #[serde(default, skip_serializing_if = "Memory::is_empty")]
    pub memory: Memory,
}

impl Task {
    fn all_steps(&self) -> Vec<Step> {
        self.action
            .step()
            .map_or_else(|| self.steps.clone(), |s| vec![s])
    }

    fn needs_console(&self) -> bool {
        self.all_steps().iter().any(|s| *s != Step::Reminder)
    }

    /// The clock its time of day is on; `offset_min` for a task with no zone of its own.
    fn zone(&self, offset_min: i32) -> TimeZone {
        self.tz
            .as_deref()
            .and_then(|z| TimeZone::get(z).ok())
            .unwrap_or_else(|| fixed(offset_min))
    }
}

/// A clock `offset_min` minutes east of UTC.
fn fixed(offset_min: i32) -> TimeZone {
    Offset::from_seconds(offset_min.saturating_mul(60)).map_or(TimeZone::UTC, TimeZone::fixed)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    tz_offset_min: i32,
    #[serde(default)]
    tasks: Vec<Task>,
    /// In the file only: the tasks with `steps`. An engine from before them reads `tasks` as it
    /// always did and passes over these, rather than finding the whole file unreadable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    automations: Vec<Task>,
}

/// The file as it is read: each task by itself, as a newer version can have saved one with an
/// action or a step this one does not know.
#[derive(Default, Deserialize)]
struct InFile {
    #[serde(default)]
    tz_offset_min: i32,
    #[serde(default)]
    tasks: Vec<Value>,
    #[serde(default)]
    automations: Vec<Value>,
}

/// A task that runs now.
struct Running {
    /// Its PS4 (lower case), when it has one: one task at a time there.
    host: Option<String>,
    /// Set: it ends after the step it is at.
    stop: AtomicBool,
}

pub struct Schedules {
    file: Option<PathBuf>,
    stored: Mutex<Stored>,
    /// Tasks in the file this version does not know (`tasks`, `automations`): never run or shown,
    /// and written back with the rest.
    unknown: (Vec<Value>, Vec<Value>),
    /// Held while the file is written ([`Self::save`]).
    saving: Mutex<()>,
    api: OnceLock<Router>,
    running: Mutex<HashMap<String, Arc<Running>>>,
    /// Due times that found another task busy with the same PS4: next in turn, however late.
    waiting: Mutex<HashMap<String, u64>>,
    started: AtomicBool,
    next: AtomicU64,
    pub tick: Duration,
    /// How often a task's work is looked at while it runs (tests shorten it).
    pub poll: Duration,
}

impl Default for Schedules {
    fn default() -> Self {
        Schedules::build(None, Duration::from_secs(30), POLL)
    }
}

fn for_ps4(t: &Task, addr: &str) -> bool {
    let host = ps4upload_ava1::client::host_of;
    t.addr
        .as_deref()
        .is_some_and(|a| host(a).eq_ignore_ascii_case(&host(addr)))
}

/// Parses `HH:MM`.
pub fn parse_time(t: &str) -> Option<(i64, i64)> {
    let (h, m) = t.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

/// When a daily or weekly task is due on `day`. A time the clocks skip in spring is the moment
/// after the gap; one that comes twice in autumn is the first of the two.
fn due_on(t: &Task, day: civil::Date, zone: &TimeZone) -> Option<u64> {
    let (h, m) = parse_time(t.time.as_deref()?)?;
    let weekday = day.weekday().to_sunday_zero_offset() as u8;
    if t.repeat == Repeat::Weekly && !t.weekdays.contains(&weekday) {
        return None;
    }
    let time = civil::Time::new(h as i8, m as i8, 0, 0).ok()?;
    instant(day.to_datetime(time), zone)
}

fn instant(at: civil::DateTime, zone: &TimeZone) -> Option<u64> {
    let at = zone.to_ambiguous_zoned_datetime(at).compatible().ok()?;
    u64::try_from(at.timestamp().as_millisecond()).ok()
}

/// The wall clock of `zone` at `ms`.
fn wall(ms: u64, zone: &TimeZone) -> Option<civil::DateTime> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    Some(zone.to_datetime(at))
}

/// The due times from `now_ms`'s day on, one for each day `step` days further (8 days: a week from
/// any day of it).
fn dues<'a>(
    t: &'a Task,
    now_ms: u64,
    zone: &'a TimeZone,
    step: i64,
) -> impl Iterator<Item = u64> + 'a {
    let today = wall(now_ms, zone).map(|w| w.date());
    (0..=8).filter_map(move |n| {
        let day = today?.checked_add(jiff::Span::new().days(n * step)).ok()?;
        due_on(t, day, zone)
    })
}

/// The latest time at or before `now_ms` the task was due, on a clock `offset_min` east of UTC
/// (unless it has a zone of its own).
pub fn latest_due(t: &Task, now_ms: u64, offset_min: i32) -> Option<u64> {
    if t.repeat == Repeat::Once {
        return t.at_ms.filter(|a| *a <= now_ms);
    }
    let zone = t.zone(offset_min);
    let latest = dues(t, now_ms, &zone, -1).find(|d| *d <= now_ms);
    latest
}

/// The next time after `now_ms` the task is due.
pub fn next_due(t: &Task, now_ms: u64, offset_min: i32) -> Option<u64> {
    if t.repeat == Repeat::Once {
        return t.at_ms.filter(|a| *a > now_ms);
    }
    let zone = t.zone(offset_min);
    let next = dues(t, now_ms, &zone, 1).find(|d| *d > now_ms);
    next
}

/// A task's `last_due_ms` after its clock changed from `was` to `now`: the same day's run on the
/// new clock. A daily or weekly run already dealt with today is at another instant on the new
/// clock (an hour later after summer time ends); left where it was, that run read as a new one and
/// was started again or marked missed.
fn moved_due(t: &Task, was: &TimeZone, now: &TimeZone) -> u64 {
    if t.repeat == Repeat::Once || t.last_due_ms == 0 {
        return t.last_due_ms;
    }
    wall(t.last_due_ms, was)
        .and_then(|at| instant(at, now))
        .unwrap_or(0)
}

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

impl Schedules {
    pub fn build(file: Option<PathBuf>, tick: Duration, poll: Duration) -> Schedules {
        let read = file
            .as_ref()
            .and_then(|f| crate::settings_store::read_kept_or_aside::<InFile>(f))
            .unwrap_or_default();
        let known = |list| crate::settings_store::split_known::<Task>("schedules", list);
        let (mut tasks, unknown_tasks) = known(read.tasks);
        let (automations, unknown_automations) = known(read.automations);
        tasks.extend(automations);
        let mut stored = Stored {
            tz_offset_min: read.tz_offset_min,
            tasks,
            automations: Vec::new(),
        };
        for t in &mut stored.tasks {
            if let Some(at_ms) = t.started_ms.take() {
                t.last = Some(RunResult {
                    at_ms,
                    ok: false,
                    message: "PS4Upload was closed while it ran".into(),
                    reason: Some("interrupted".into()),
                    ..RunResult::default()
                });
            }
        }
        Schedules {
            file,
            stored: Mutex::new(stored),
            unknown: (unknown_tasks, unknown_automations),
            saving: Mutex::new(()),
            api: OnceLock::new(),
            running: Mutex::default(),
            waiting: Mutex::default(),
            started: AtomicBool::new(false),
            next: AtomicU64::new(0),
            tick,
            poll,
        }
    }

    pub fn from_data_dir(dir: Option<&std::path::Path>) -> Schedules {
        Schedules::build(dir.map(|d| d.join(FILE)), Duration::from_secs(30), POLL)
    }

    /// A wait of `d`, as much shorter as `poll` is in a test.
    pub fn scaled(&self, d: Duration) -> Duration {
        d.mul_f64(self.poll.as_secs_f64() / POLL.as_secs_f64())
    }

    #[cfg(test)]
    pub fn quick() -> Schedules {
        Schedules::build(None, Duration::from_millis(30), Duration::from_millis(20))
    }

    /// The engine's API, which tasks call (only the first call counts).
    pub fn attach(&self, api: Router) {
        let _ = self.api.set(api);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stored> {
        self.stored.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self) {
        if let Err(e) = self.try_save() {
            ps4upload_core::clog!(Warn, "schedule", "cannot save {FILE}: {e}");
        }
    }

    fn try_save(&self) -> std::io::Result<()> {
        let Some(f) = &self.file else { return Ok(()) };
        // One save at a time, what it writes read inside: a run's end and a removal save at the
        // same moment, and the older list written last brought the removed task back.
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = self.lock().clone();
        let (automations, tasks) = std::mem::take(&mut stored.tasks)
            .into_iter()
            .partition(|t| t.action == Action::Steps);
        (stored.automations, stored.tasks) = (automations, tasks);
        let mut out = serde_json::to_value(&stored).map_err(std::io::Error::other)?;
        for (list, unknown) in [("tasks", &self.unknown.0), ("automations", &self.unknown.1)] {
            if unknown.is_empty() {
                continue;
            }
            match out[list].as_array_mut() {
                Some(all) => all.extend(unknown.iter().cloned()),
                None => out[list] = json!(unknown),
            }
        }
        let bytes = serde_json::to_vec_pretty(&out)?;
        // Its own temporary file each time: the runner and a request save at the same moment, and
        // one shared name let the file be renamed into place half written.
        crate::settings_store::write_atomic(f, &bytes)
    }

    /// Whether a task is for the PS4 at `addr`.
    pub fn has(&self, addr: &str) -> bool {
        self.lock().tasks.iter().any(|t| for_ps4(t, addr))
    }

    /// The PS4 at `from` is at `to` now: its tasks go there.
    pub fn move_console(&self, from: &str, to: &str) -> std::io::Result<()> {
        for t in self.lock().tasks.iter_mut().filter(|t| for_ps4(t, from)) {
            t.addr = Some(to.to_string());
        }
        self.try_save()
    }

    /// A client's clock: its offset from UTC, and its time zone when it says one. The tasks with no
    /// zone of their own go by it: they take that zone, else the offset.
    fn note_clock(&self, offset: Option<i32>, tz: Option<&str>) {
        let offset = offset.filter(|o| (-14 * 60..=14 * 60).contains(o));
        let tz = tz.filter(|z| zone_ok(z));
        let changed = {
            let mut s = self.lock();
            let was = s.tz_offset_min;
            let now = offset.unwrap_or(was);
            s.tz_offset_min = now;
            let mut changed = was != now;
            let clock_tasks = s
                .tasks
                .iter_mut()
                .filter(|t| t.tz.is_none() && t.repeat != Repeat::Once);
            for t in clock_tasks {
                if let Some(tz) = tz {
                    t.tz = Some(tz.to_string());
                    changed = true;
                }
                let (before, after) = (fixed(was), t.zone(now));
                if after != before {
                    t.last_due_ms = moved_due(t, &before, &after);
                }
            }
            changed
        };
        if changed {
            self.save();
        }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Running>>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a task runs now.
    pub fn any_running(&self) -> bool {
        !self.running().is_empty()
    }

    /// Takes a task to run it: None when it runs already, or another one does on its PS4.
    fn claim(&self, t: &Task) -> Option<Arc<Running>> {
        let host = t
            .addr
            .as_deref()
            .map(host_key)
            .filter(|_| t.needs_console());
        let mut running = self.running();
        let busy = running.contains_key(&t.id)
            || host.is_some() && running.values().any(|r| r.host == host);
        if busy {
            return None;
        }
        let r = Arc::new(Running {
            host,
            stop: AtomicBool::new(false),
        });
        running.insert(t.id.clone(), r.clone());
        Some(r)
    }

    /// Ends a running task after the step it is at. False when it does not run.
    fn stop(&self, id: &str) -> bool {
        self.running()
            .get(id)
            .map(|r| r.stop.store(true, Ordering::SeqCst))
            .is_some()
    }

    /// Keeps what a running task installed ([`Memory`]).
    pub(crate) fn remember(&self, id: &str, memory: &Memory) {
        let changed = match self.lock().tasks.iter_mut().find(|t| t.id == id) {
            Some(t) if t.memory != *memory => {
                t.memory = memory.clone();
                true
            }
            _ => false,
        };
        if changed {
            self.save();
        }
    }

    /// Starts the runner (once).
    pub fn start(self: &Arc<Self>, st: AppState) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(me.tick).await;
                me.tick_once(&st, crate::logs::now_ms());
            }
        });
    }

    /// [`Self::tick_once`] as if it were `now` (tests).
    #[cfg(test)]
    pub fn tick_once_at(self: &Arc<Self>, st: &AppState, now: u64) {
        self.tick_once(st, now);
    }

    /// Starts every task that came due, and marks the ones too late as missed.
    fn tick_once(self: &Arc<Self>, st: &AppState, now: u64) {
        if now < CLOCK_SET_MS {
            return;
        }
        let mut to_run = Vec::new();
        let mut changed = false;
        {
            let mut s = self.lock();
            let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
            waiting.retain(|id, _| s.tasks.iter().any(|t| t.enabled && t.id == *id));
            let off = s.tz_offset_min;
            // Due together on one PS4: rest mode comes last.
            let mut in_turn: Vec<&mut Task> = s.tasks.iter_mut().filter(|t| t.enabled).collect();
            in_turn.sort_by_key(|t| t.all_steps().contains(&Step::Rest));
            for t in in_turn {
                // Written while this computer's clock was days ahead: they would hold the task
                // back until it got there.
                let ahead = |at: u64| at > now + WRONG_CLOCK_MS;
                let set_back = ahead(t.last_due_ms) || ahead(t.armed_ms);
                if ahead(t.armed_ms) {
                    t.armed_ms = 0;
                }
                if ahead(t.last_due_ms) {
                    t.last_due_ms = 0;
                }
                let Some(due) = latest_due(t, now, off) else {
                    continue;
                };
                if due <= t.last_due_ms || due < t.armed_ms {
                    continue;
                }
                let its_turn = waiting.get(&t.id) == Some(&due);
                let runs = self.running().contains_key(&t.id);
                if runs {
                    // Still at it when its next time comes: that is this run, not another one.
                } else if now - due > CATCH_UP_MS && !its_turn {
                    // (Whether that one ran, before the clock was set back, is not known.)
                    if !set_back {
                        t.missed_ms = Some(due);
                    }
                } else if let Some(r) = self.claim(t) {
                    t.started_ms = Some(now);
                    to_run.push((t.clone(), r));
                } else {
                    // Another one is busy with that PS4: this one is next.
                    waiting.insert(t.id.clone(), due);
                    continue;
                }
                waiting.remove(&t.id);
                t.last_due_ms = due;
                changed = true;
                if t.repeat == Repeat::Once {
                    t.enabled = false;
                }
            }
        }
        // Written down before it starts: an engine that stops now does not run it again.
        if changed {
            self.save();
        }
        for (t, r) in to_run {
            self.run_claimed(st.clone(), t, r);
        }
    }

    /// Runs a task now in the background. False when it is not there, runs already, or another one
    /// runs on its PS4.
    pub fn spawn_run(self: &Arc<Self>, st: AppState, id: &str) -> bool {
        let (task, r) = {
            let mut s = self.lock();
            let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) else {
                return false;
            };
            let Some(r) = self.claim(t) else {
                return false;
            };
            t.started_ms = Some(crate::logs::now_ms());
            (t.clone(), r)
        };
        self.save();
        self.run_claimed(st, task, r);
        true
    }

    fn run_claimed(self: &Arc<Self>, st: AppState, task: Task, running: Arc<Running>) {
        let me = self.clone();
        tokio::spawn(async move {
            let id = task.id.clone();
            let steps = task.all_steps();
            let names: Vec<_> = steps.iter().map(Step::name).collect();
            let told = (
                st.clone(),
                task.action,
                task.label.clone(),
                task.addr.clone(),
            );
            ps4upload_core::clog!(Info, "schedule", "{id} ({}) starts", names.join(", "));
            // On a task of its own: one that panics still ends as a run that failed.
            let work = tokio::spawn(async move {
                crate::automations::run(&st, &task, &steps, &running.stop).await
            });
            let r = match work.await {
                Ok(steps) => RunResult::of(steps),
                Err(_) => RunResult {
                    at_ms: crate::logs::now_ms(),
                    message: "it stopped unexpectedly (see the engine log)".into(),
                    reason: Some("internal".into()),
                    ..RunResult::default()
                },
            };
            ps4upload_core::clog!(Info, "schedule", "{id} ended: {}", r.message);
            crate::events::notify(
                if r.ok { "info" } else { "warn" },
                if r.ok {
                    "schedule_done"
                } else {
                    "schedule_failed"
                },
                None,
                &format!("scheduled task {id}: {}", r.message),
            );
            // To the person's phone, when they asked for that. Not of a run they stopped.
            if r.reason.as_deref() != Some("stopped") {
                let (st, action, label, addr) = &told;
                let addr = addr.as_deref();
                crate::alerts::task_ended(st, action.name(), label, addr, r.ok, &r.message);
            }
            if let Some(t) = me.lock().tasks.iter_mut().find(|t| t.id == id) {
                t.last = Some(r);
                t.started_ms = None;
            }
            me.save();
            me.running().remove(&id);
        });
    }

    pub(crate) async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let Some(api) = self.api.get() else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({ "error": "the engine's API is not ready" }),
            );
        };
        let mut b = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1")
            .header(crate::audit::VIA_HEADER, "schedule");
        let req_body = match body {
            Some(j) => {
                b = b.header(header::CONTENT_TYPE, "application/json");
                Body::from(j.to_string())
            }
            None => Body::empty(),
        };
        let Ok(req) = b.body(req_body) else {
            return (StatusCode::INTERNAL_SERVER_ERROR, Value::Null);
        };
        let resp = match api.clone().oneshot(req).await {
            Ok(r) => r,
            Err(never) => match never {},
        };
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 4 << 20)
            .await
            .unwrap_or_default();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

fn task_json(t: &Task, now: u64, off: i32, running: bool) -> Value {
    let mut v = json!(t);
    if let Some(o) = v.as_object_mut() {
        o.remove("memory");
        o.remove("started_ms");
    }
    v["steps"] = json!(t.all_steps());
    v["next_ms"] = json!(t.enabled.then(|| next_due(t, now, off)).flatten());
    v["running"] = json!(running);
    v
}

fn list_json(s: &Schedules) -> Value {
    let now = crate::logs::now_ms();
    let stored = s.lock().clone();
    let running: Vec<String> = s.running().keys().cloned().collect();
    json!({
        "tz_offset_min": stored.tz_offset_min,
        "tasks": stored
            .tasks
            .iter()
            .map(|t| task_json(t, now, stored.tz_offset_min, running.contains(&t.id)))
            .collect::<Vec<_>>(),
    })
}

#[derive(Deserialize)]
pub struct ListQuery {
    tz_offset_min: Option<i32>,
    /// The person's time zone: `Europe/Berlin`.
    tz: Option<String>,
}

/// `GET /api/schedules?tz_offset_min=&tz=` → `{tz_offset_min, tasks:[{id, label, action, steps,
/// addr?, repeat, time?, weekdays?, at_ms?, tz?, enabled, armed_ms, last_due_ms, last?:{at_ms, ok,
/// message, reason?, figures?, steps?:[{step, ok, code, detail?, reason?, figures?}]}, missed_ms?,
/// next_ms, running}]}`. `tz` (the person's time zone) and `tz_offset_min` (minutes east of UTC)
/// are for the tasks that have no zone of their own yet.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    st.schedules.note_clock(q.tz_offset_min, q.tz.as_deref());
    Json(list_json(&st.schedules)).into_response()
}

#[derive(Deserialize, Default)]
pub struct TaskBody {
    label: Option<String>,
    action: Option<Action>,
    /// What it does, in order; `action` can then be left out.
    steps: Option<Vec<Step>>,
    #[serde(alias = "console", alias = "host")]
    addr: Option<String>,
    repeat: Option<Repeat>,
    time: Option<String>,
    weekdays: Option<Vec<u8>>,
    at_ms: Option<u64>,
    enabled: Option<bool>,
    tz_offset_min: Option<i32>,
    /// The time zone `time` is in: `Europe/Berlin`.
    tz: Option<String>,
    /// Forget the last missed run (it was dealt with).
    clear_missed: Option<bool>,
}

fn zone_ok(tz: &str) -> bool {
    tz.len() <= 64 && TimeZone::get(tz).is_ok()
}

/// Applies `b` to `t`, then checks the whole task.
fn apply(t: &mut Task, b: TaskBody) -> Result<(), String> {
    let when = |t: &Task| {
        (
            t.repeat,
            t.time.clone(),
            t.weekdays.clone(),
            t.at_ms,
            t.tz.clone(),
        )
    };
    let was = when(t);
    if let Some(l) = b.label {
        t.label = l.trim().chars().take(MAX_LABEL_CHARS).collect();
    }
    if let Some(steps) = b.steps {
        check_steps(&steps)?;
        t.action = Action::of(&steps);
        t.steps = steps;
    } else if let Some(a) = b.action {
        t.action = a;
    }
    if t.action != Action::Steps {
        t.steps.clear();
    } else if t.steps.is_empty() {
        return Err("the action steps needs a list of steps".into());
    }
    if let Some(a) = b.addr {
        let to = crate::given_addr(Some(a));
        if to.as_deref().map(host_key) != t.addr.as_deref().map(host_key) {
            // What it installed is on the PS4 it was for.
            t.memory = Memory::default();
        }
        t.addr = to;
    }
    if let Some(tz) = b.tz {
        if !zone_ok(&tz) {
            return Err("tz is a time zone, like Europe/Berlin".into());
        }
        t.tz = Some(tz);
    }
    if let Some(r) = b.repeat {
        t.repeat = r;
    }
    if let Some(time) = b.time {
        t.time = Some(time.trim().to_string());
    }
    if let Some(w) = b.weekdays {
        let mut w: Vec<u8> = w.into_iter().filter(|d| *d < 7).collect();
        w.sort_unstable();
        w.dedup();
        t.weekdays = w;
    }
    if let Some(a) = b.at_ms {
        t.at_ms = Some(a);
    }
    if let Some(e) = b.enabled {
        // Switched on: runs due while it was off are not missed ones.
        if e && !t.enabled {
            t.armed_ms = crate::logs::now_ms();
        }
        t.enabled = e;
    }
    if b.clear_missed == Some(true) {
        t.missed_ms = None;
    }
    // Its time changed: it counts from now. The new time may be one that passed earlier today,
    // which is not a run to start at once or to call missed.
    if was != when(t) {
        t.armed_ms = crate::logs::now_ms();
    }
    if t.needs_console() && t.addr.is_none() {
        return Err("addr is the PS4 this task acts on".into());
    }
    match t.repeat {
        Repeat::Once if t.at_ms.is_none() => return Err("a task that runs once needs at_ms".into()),
        Repeat::Daily | Repeat::Weekly if t.time.as_deref().and_then(parse_time).is_none() => {
            return Err("time is HH:MM, like 03:30".into())
        }
        Repeat::Weekly if t.weekdays.is_empty() => {
            return Err("weekdays lists the days, 0 (Sunday) to 6 (Saturday)".into())
        }
        _ => {}
    }
    if t.label.is_empty() {
        t.label = match t.action {
            Action::SaveBackup => "Save backup",
            Action::CleanupScan => "Look for leftovers",
            Action::Rest => "Rest mode",
            Action::Reminder => "Reminder",
            Action::Steps => "Automation",
        }
        .to_string();
    }
    Ok(())
}

/// `POST /api/schedules {label?, steps:[{do: wake|install_folder|run_queue|back_up_saves|
/// cleanup_scan|rest|reminder, path?}], addr?, repeat: daily|weekly|once, time?: "HH:MM",
/// weekdays?: [0-6], at_ms?, enabled?, tz?: "Europe/Berlin", tz_offset_min?}` → 201 with the task.
/// `path` is the folder of `install_folder`, on the engine's computer. `action`
/// (save_backup|cleanup_scan|rest|reminder) in place of `steps` does that one thing. A task that
/// does not fit: 400 `bad_request`.
pub async fn add(State(st): State<AppState>, Json(b): Json<TaskBody>) -> Response {
    st.schedules.note_clock(b.tz_offset_min, None);
    let action = b.action.or(b.steps.is_some().then_some(Action::Steps));
    let (Some(action), Some(repeat)) = (action, b.repeat) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "steps (or action) and repeat are needed",
        );
    };
    let now = crate::logs::now_ms();
    let n = st.schedules.next.fetch_add(1, Ordering::Relaxed) + 1;
    let mut t = Task {
        id: format!("s{now}-{n}"),
        label: String::new(),
        action,
        steps: Vec::new(),
        addr: None,
        repeat,
        time: None,
        weekdays: Vec::new(),
        at_ms: None,
        tz: None,
        enabled: true,
        armed_ms: now,
        last_due_ms: 0,
        last: None,
        missed_ms: None,
        started_ms: None,
        memory: Memory::default(),
    };
    let enabled = b.enabled.unwrap_or(true);
    if let Err(e) = apply(&mut t, TaskBody { enabled: None, ..b }) {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", e);
    }
    t.enabled = enabled;
    {
        let mut s = st.schedules.lock();
        if s.tasks.len() >= MAX_TASKS {
            return api_err(
                StatusCode::CONFLICT,
                "busy",
                format!("there are {MAX_TASKS} scheduled tasks already"),
            );
        }
        s.tasks.push(t.clone());
    }
    st.schedules.save();
    let off = st.schedules.lock().tz_offset_min;
    (StatusCode::CREATED, Json(task_json(&t, now, off, false))).into_response()
}

/// `POST /api/schedules/{id} {..the fields to change}` → the task. Switching a task on again
/// counts from then: runs due while it was off are not missed ones.
pub async fn update(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<TaskBody>,
) -> Response {
    st.schedules.note_clock(b.tz_offset_min, None);
    let t = {
        let mut s = st.schedules.lock();
        let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) else {
            return api_err(StatusCode::NOT_FOUND, "not_found", "no such task");
        };
        let mut next = t.clone();
        if let Err(e) = apply(&mut next, b) {
            return api_err(StatusCode::BAD_REQUEST, "bad_request", e);
        }
        *t = next.clone();
        next
    };
    st.schedules.save();
    let off = st.schedules.lock().tz_offset_min;
    let running = st.schedules.running().contains_key(&id);
    Json(task_json(&t, crate::logs::now_ms(), off, running)).into_response()
}

/// `POST /api/schedules/{id}/remove` → `{removed: true, id}`. One that runs stops, as
/// `POST /api/schedules/{id}/stop` does it.
pub async fn remove(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let gone = {
        let mut s = st.schedules.lock();
        let before = s.tasks.len();
        s.tasks.retain(|t| t.id != id);
        s.tasks.len() != before
    };
    if !gone {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no such task");
    }
    st.schedules.save();
    st.schedules.stop(&id);
    Json(json!({ "removed": true, "id": id })).into_response()
}

/// `POST /api/schedules/{id}/run` → 202 `{started: true}`: the task now, whatever its time. It,
/// or another one for the same PS4, runs already: 409 `busy`.
pub async fn run_now(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    if !st.schedules.lock().tasks.iter().any(|t| t.id == id) {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no such task");
    }
    let s = st.schedules.clone();
    if !s.spawn_run(st.clone(), &id) {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "this task, or another one for this PS4, is running already",
        );
    }
    (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
}

/// `POST /api/schedules/{id}/stop` → `{stopping}`: a running task ends after what it is doing now
/// (an install under way is finished, and the ones it put behind it are taken off the queue).
/// `false`: it does not run.
pub async fn stop_now(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    Json(json!({ "stopping": st.schedules.stop(&id) })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(repeat: Repeat, time: &str, weekdays: Vec<u8>) -> Task {
        Task {
            id: "s".into(),
            label: "x".into(),
            action: Action::Reminder,
            steps: vec![],
            addr: None,
            repeat,
            time: Some(time.into()),
            weekdays,
            at_ms: None,
            tz: None,
            enabled: true,
            armed_ms: 0,
            last_due_ms: 0,
            last: None,
            missed_ms: None,
            started_ms: None,
            memory: Memory::default(),
        }
    }

    fn unix(s: &str) -> u64 {
        s.parse::<Timestamp>().unwrap().as_millisecond() as u64
    }

    /// A newer version's action, or a step in one of its automations: the other tasks run on, and
    /// it is in the file again after this version saved it.
    #[test]
    fn a_task_this_version_does_not_know_stays_in_the_file() {
        let dir = crate::sources::test_dir("schedules-newer");
        let file = dir.join(FILE);
        let newer = json!({"id": "n", "label": "x", "action": "make_coffee", "repeat": "daily",
            "enabled": true, "armed_ms": 0, "sugar": 2});
        let mut steps = serde_json::to_value(task(Repeat::Daily, "03:30", vec![])).unwrap();
        steps["action"] = json!("steps");
        steps["steps"] = json!(["reminder", "make_coffee"]);
        let known = task(Repeat::Daily, "03:30", vec![]);
        let all = json!({"tz_offset_min": 60, "tasks": [newer, known], "automations": [steps]});
        std::fs::write(&file, all.to_string()).unwrap();

        let s = Schedules::from_data_dir(Some(&dir));
        assert_eq!(s.lock().tasks, vec![known]);
        s.lock().tasks[0].label = "changed".into();
        s.try_save().unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["tz_offset_min"], 60);
        assert_eq!(saved["tasks"][0]["label"], "changed");
        assert_eq!(saved["tasks"][1], newer);
        assert_eq!(saved["automations"], json!([steps]));
        assert!(!dir.join(format!("{FILE}.bad")).exists());
    }

    #[test]
    fn a_zone_needs_nobody_for_summer_time() {
        let mut t = task(Repeat::Daily, "02:00", vec![]);
        t.tz = Some("America/Los_Angeles".into());
        // Winter: 10:00 UTC. Summer: 9:00. The engine's own offset says nothing about it.
        for (now, due) in [
            ("2026-12-22T11:00:00Z", "2026-12-22T10:00:00Z"),
            ("2027-07-01T11:00:00Z", "2027-07-01T09:00:00Z"),
        ] {
            assert_eq!(latest_due(&t, unix(now), 60), Some(unix(due)));
        }
        assert_eq!(
            next_due(&t, unix("2027-03-13T11:00:00Z"), 0),
            Some(unix("2027-03-14T10:00:00Z")),
            "2:00 is skipped that night: 3:00 daylight time"
        );
        // 1:30 comes twice on 2027-11-07: only the first one counts.
        t.time = Some("01:30".into());
        let first = unix("2027-11-07T08:30:00Z");
        for later in [1, 3_600_000 + 1, 7_200_000] {
            assert_eq!(latest_due(&t, first + later, 0), Some(first));
        }
    }

    #[test]
    fn a_task_from_before_zones_takes_the_apps_and_owes_nothing_for_it() {
        let s = Schedules::build(None, Duration::from_secs(30), POLL);
        let mut done = task(Repeat::Daily, "03:30", vec![]);
        done.last_due_ms = unix("2026-12-08T02:30:00Z");
        let mut own = done.clone();
        own.tz = Some("Asia/Tokyo".into());
        s.lock().tasks = vec![done, own];
        s.note_clock(Some(60), None);
        s.note_clock(Some(60), Some("Mars/Base"));
        assert_eq!(s.lock().tasks[0].tz, None);
        s.lock().tasks[0].last_due_ms = unix("2026-12-08T02:30:00Z");
        s.note_clock(Some(60), Some("Europe/Berlin"));
        let berlin = s.lock().tasks[0].clone();
        assert_eq!(berlin.tz.as_deref(), Some("Europe/Berlin"));
        assert_eq!(berlin.last_due_ms, unix("2026-12-08T02:30:00Z"));
        // Looked at from somewhere else: the ones with a zone stay where they are.
        s.note_clock(Some(-480), Some("America/Los_Angeles"));
        let now = s.lock().tasks.clone();
        assert_eq!(now[0], berlin);
        assert_eq!(now[1].tz.as_deref(), Some("Asia/Tokyo"));
    }

    /// The file as 0.0.38 wrote it: every task is there and does what it did.
    const FROM_0_0_38: &str = r#"{"tz_offset_min": 60, "tasks": [
        {"id": "s1", "label": "Nightly", "action": "save_backup", "addr": "192.0.2.10",
         "repeat": "daily", "time": "03:30", "enabled": true, "armed_ms": 5, "last_due_ms": 7,
         "last": {"at_ms": 8, "ok": true, "message": "m", "figures": {"backed_up": 2}}},
        {"id": "s2", "label": "Look", "action": "cleanup_scan", "addr": "192.0.2.10",
         "repeat": "weekly", "time": "04:00", "weekdays": [0, 6], "enabled": false, "armed_ms": 5,
         "last_due_ms": 0, "missed_ms": 6},
        {"id": "s3", "label": "Sleep", "action": "rest", "addr": "192.0.2.11", "repeat": "once",
         "at_ms": 99, "enabled": true, "armed_ms": 5, "last_due_ms": 0},
        {"id": "s4", "label": "Cheats", "action": "reminder", "repeat": "daily", "time": "20:00",
         "enabled": true, "armed_ms": 5, "last_due_ms": 0}]}"#;

    #[test]
    fn the_tasks_people_have_are_kept_and_an_older_engine_still_reads_them() {
        let dir = crate::library::fixture::temp_dir("schedules-old");
        let file = dir.join(FILE);
        std::fs::write(&file, FROM_0_0_38).unwrap();
        let s = Schedules::from_data_dir(Some(&dir));
        let was = s.lock().tasks.clone();
        assert_eq!(
            was.iter().map(Task::all_steps).collect::<Vec<_>>(),
            [
                [Step::BackUpSaves],
                [Step::CleanupScan],
                [Step::Rest],
                [Step::Reminder]
            ]
        );
        assert_eq!((was[1].missed_ms, was[2].at_ms), (Some(6), Some(99)));
        // One with steps beside them, and one of them changed into one.
        let steps = |t: &mut Task, v: Value| {
            let b: TaskBody = serde_json::from_value(json!({ "steps": v })).unwrap();
            apply(t, b).unwrap();
        };
        let mut night = was[0].clone();
        night.id = "s5".into();
        steps(&mut night, json!([{"do": "wake"}, {"do": "rest"}]));
        night.memory.installed.insert("a.pkg|1|2".into());
        s.lock().tasks.push(night.clone());
        s.save();
        // What an older engine reads: its own tasks, as they were, and no action it does not know.
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let old: Value = serde_json::from_str(FROM_0_0_38).unwrap();
        assert_eq!(v["tasks"], old["tasks"]);
        assert_eq!(v["automations"][0]["id"], "s5");
        // And after a restart everything is there.
        let again = Schedules::from_data_dir(Some(&dir));
        let mut all = was;
        all.push(night);
        assert_eq!(again.lock().tasks, all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_run_the_engine_was_closed_in_is_said_and_not_done_again() {
        let dir = crate::library::fixture::temp_dir("schedules-cut");
        let st = crate::tests::state(None);
        let s = Arc::new(Schedules::from_data_dir(Some(&dir)));
        let mut t = task(Repeat::Daily, "10:00", vec![]);
        t.action = Action::Rest;
        t.addr = Some("192.0.2.10".into());
        s.lock().tasks = vec![t];
        s.tick_once_at(&st, at(10, 0));
        assert!(s.any_running());
        // Closed there, and started again a minute later: still within the time a run may be late.
        let again = Arc::new(Schedules::from_data_dir(Some(&dir)));
        let t = again.lock().tasks[0].clone();
        assert_eq!(t.last.unwrap().reason.as_deref(), Some("interrupted"));
        assert_eq!((t.started_ms, t.last_due_ms), (None, at(10, 0)));
        again.tick_once_at(&st, at(10, 1));
        assert!(!again.any_running());
        assert_eq!(again.lock().tasks[0].missed_ms, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_step_alone_is_the_action_it_was() {
        let mut t = task(Repeat::Daily, "03:30", vec![]);
        t.addr = Some("192.0.2.10".into());
        let mut set = |v: Value| -> Result<(Action, Vec<Step>), String> {
            apply(&mut t, serde_json::from_value(v).unwrap())?;
            Ok((t.action, t.steps.clone()))
        };
        assert_eq!(
            set(json!({"steps": [{"do": "rest"}]})),
            Ok((Action::Rest, vec![]))
        );
        let two = vec![Step::Wake, Step::Rest];
        assert_eq!(
            set(json!({"steps": [{"do": "wake"}, {"do": "rest"}]})),
            Ok((Action::Steps, two.clone()))
        );
        // Another field changed: the steps stay. One action chosen: they go.
        assert_eq!(set(json!({"label": "x"})), Ok((Action::Steps, two)));
        assert_eq!(
            set(json!({"action": "save_backup"})),
            Ok((Action::SaveBackup, vec![]))
        );
        assert!(set(json!({"action": "steps"})).is_err());
        assert!(set(json!({"steps": []})).is_err());
        assert!(set(json!({"steps": [{"do": "install_folder", "path": "games"}]})).is_err());
        assert!(set(json!({"tz": "Mars/Base"})).is_err());
    }

    #[test]
    fn what_was_installed_counts_for_its_ps4_only() {
        let mut t = task(Repeat::Daily, "03:30", vec![]);
        t.addr = Some("192.0.2.10".into());
        t.memory.installed.insert("a.pkg|1|2".into());
        let mut to = |addr: &str| {
            let b = serde_json::from_value(json!({ "addr": addr })).unwrap();
            apply(&mut t, b).unwrap();
            t.memory.installed.len()
        };
        assert_eq!((to("192.0.2.10:9130"), to("192.0.2.11")), (1, 0));
    }

    /// Two for the same PS4 at the same time: one after the other, rest mode last. One still at it
    /// when its next time comes is neither run twice nor called missed.
    #[tokio::test]
    async fn one_at_a_time_on_a_ps4() {
        let s = Arc::new(Schedules::quick());
        let st = crate::tests::state(None);
        let for_ps4 = |id: &str, steps: Value, addr: &str| {
            let mut t = task(Repeat::Daily, "10:00", vec![]);
            t.id = id.into();
            let b = json!({ "steps": steps, "addr": addr });
            apply(&mut t, serde_json::from_value(b).unwrap()).unwrap();
            t
        };
        s.lock().tasks = vec![
            for_ps4("rest", json!([{"do": "rest"}]), "192.0.2.10"),
            for_ps4(
                "backup",
                json!([{"do": "back_up_saves"}]),
                "192.0.2.10:9130",
            ),
            for_ps4("other", json!([{"do": "back_up_saves"}]), "192.0.2.11"),
        ];
        let get = |id: &str| s.lock().tasks.iter().find(|t| t.id == id).cloned().unwrap();
        let running = || {
            let mut ids: Vec<String> = s.running().keys().cloned().collect();
            ids.sort();
            ids
        };
        s.tick_once_at(&st, at(10, 0));
        assert_eq!(running(), ["backup", "other"]);
        assert_eq!(get("rest").last_due_ms, 0, "its turn is still to come");
        assert!(!s.spawn_run(st.clone(), "rest"));
        // Long after its time, still not missed; and tomorrow's time of the one that runs is that
        // same run.
        s.tick_once_at(&st, at(12, 0));
        assert_eq!(get("rest").missed_ms, None);
        s.tick_once_at(&st, at(10, 1) + DAY_MS as u64);
        let b = get("backup");
        assert_eq!(
            (b.last_due_ms, b.missed_ms),
            (at(10, 0) + DAY_MS as u64, None)
        );
        // It ends: the other one's turn.
        s.running().remove("backup");
        s.tick_once_at(&st, at(10, 2) + DAY_MS as u64);
        assert!(running().contains(&"rest".to_string()));
        assert!(s.stop("rest") && !s.stop("backup"));
    }

    /// 2026-12-08 (a Tuesday) at `h:m` UTC.
    fn at(h: u64, m: u64) -> u64 {
        // Days from 1970-01-01 to 2026-12-08.
        let days = 20_795u64;
        days * DAY_MS as u64 + h * 3_600_000 + m * 60_000
    }

    /// Saves that overlap leave the newest list in the file, whichever ends last.
    #[test]
    fn overlapping_saves_never_bring_a_removed_task_back() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-schedrace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("schedules.json");
        let s = Schedules::build(Some(file.clone()), Duration::ZERO, Duration::ZERO);
        for _ in 0..40 {
            s.lock().tasks = vec![task(Repeat::Daily, "10:00", vec![])];
            std::thread::scope(|t| {
                t.spawn(|| s.save());
                t.spawn(|| {
                    s.lock().tasks.clear();
                    s.save();
                });
            });
            let kept: Stored = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            assert!(kept.tasks.is_empty(), "a removed task came back");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app sends its clock's offset every time it looks: that must not save an empty list over
    /// one that could not be read.
    #[test]
    fn a_list_that_cannot_be_read_is_kept_aside() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-schedbad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("schedules.json");
        std::fs::write(&file, b"{\"tasks\": [cut").unwrap();
        let s = Schedules::build(Some(file.clone()), Duration::ZERO, Duration::ZERO);
        s.note_clock(Some(60), None);
        let aside = std::fs::read(dir.join("schedules.json.bad")).unwrap();
        assert_eq!(aside, b"{\"tasks\": [cut");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Times written while the computer's clock was far ahead do not hold a task back; the run of
    /// today on a clock that moved west does.
    #[tokio::test]
    async fn a_clock_that_was_ahead_does_not_stop_a_task() {
        let s = Arc::new(Schedules::quick());
        let st = crate::tests::state(None);
        let mut t = task(Repeat::Daily, "10:00", vec![]);
        t.last_due_ms = at(10, 0) + 300 * DAY_MS as u64;
        t.armed_ms = t.last_due_ms;
        s.lock().tasks = vec![t.clone()];
        s.tick_once_at(&st, at(10, 1));
        assert_eq!(s.lock().tasks[0].last_due_ms, at(10, 0));
        // Set right in the evening: today's is not called missed (it may have run).
        s.lock().tasks = vec![t.clone()];
        s.tick_once_at(&st, at(20, 0));
        let now = s.lock().tasks[0].clone();
        assert_eq!((now.last_due_ms, now.missed_ms), (at(10, 0), None));
        // Not set yet, after a start: today's run is neither forgotten nor missed once it is.
        t.last_due_ms = at(10, 0);
        t.armed_ms = at(9, 0);
        s.lock().tasks = vec![t.clone()];
        s.tick_once_at(&st, 12 * 3_600_000);
        s.tick_once_at(&st, at(20, 0));
        assert_eq!(s.lock().tasks[0], t);
        t.last_due_ms = at(10, 0) + DAY_MS as u64;
        t.armed_ms = 0;
        s.lock().tasks = vec![t.clone()];
        s.tick_once_at(&st, at(10, 1));
        assert_eq!(s.lock().tasks[0].last_due_ms, t.last_due_ms);
    }

    #[test]
    fn times_read_as_hours_and_minutes() {
        assert_eq!(parse_time("03:30"), Some((3, 30)));
        assert_eq!(parse_time("23:59"), Some((23, 59)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("3"), None);
    }

    #[test]
    fn a_daily_task_is_due_today_once_its_time_passed_else_yesterday() {
        let t = task(Repeat::Daily, "03:30", vec![]);
        assert_eq!(latest_due(&t, at(4, 0), 0), Some(at(3, 30)));
        assert_eq!(latest_due(&t, at(3, 0), 0), Some(at(3, 30) - DAY_MS as u64));
        assert_eq!(next_due(&t, at(3, 0), 0), Some(at(3, 30)));
        assert_eq!(next_due(&t, at(4, 0), 0), Some(at(3, 30) + DAY_MS as u64));
        // On a clock two hours ahead of UTC, 03:30 there is 01:30 UTC.
        assert_eq!(latest_due(&t, at(4, 0), 120), Some(at(1, 30)));
        // Two hours behind: 05:30 UTC, so not yet today.
        assert_eq!(
            latest_due(&t, at(4, 0), -120),
            Some(at(5, 30) - DAY_MS as u64)
        );
    }

    #[test]
    fn a_weekly_task_counts_only_its_days() {
        // 2026-12-08 is a Tuesday (2).
        let t = task(Repeat::Weekly, "10:00", vec![2]);
        assert_eq!(latest_due(&t, at(11, 0), 0), Some(at(10, 0)));
        assert_eq!(
            latest_due(&t, at(9, 0), 0),
            Some(at(10, 0) - 7 * DAY_MS as u64)
        );
        assert_eq!(next_due(&t, at(9, 0), 0), Some(at(10, 0)));
        let monday = task(Repeat::Weekly, "10:00", vec![1]);
        assert_eq!(
            latest_due(&monday, at(9, 0), 0),
            Some(at(10, 0) - DAY_MS as u64)
        );
        assert_eq!(
            latest_due(&task(Repeat::Weekly, "10:00", vec![]), at(9, 0), 0),
            None
        );
    }

    #[test]
    fn a_once_task_is_due_at_its_moment() {
        let mut t = task(Repeat::Once, "00:00", vec![]);
        t.at_ms = Some(at(5, 0));
        assert_eq!(latest_due(&t, at(4, 0), 0), None);
        assert_eq!(latest_due(&t, at(6, 0), 0), Some(at(5, 0)));
        assert_eq!(next_due(&t, at(4, 0), 0), Some(at(5, 0)));
        assert_eq!(next_due(&t, at(6, 0), 0), None);
    }

    #[test]
    fn a_run_done_today_is_not_due_again_when_the_clock_moves() {
        // 03:30 on a clock two hours east ran at 01:30 UTC. Summer time ends: one hour east.
        let s = Schedules::build(None, Duration::from_secs(30), Duration::from_secs(2));
        let mut t = task(Repeat::Daily, "03:30", vec![]);
        t.last_due_ms = at(1, 30);
        {
            let mut st = s.lock();
            st.tz_offset_min = 120;
            st.tasks.push(t);
        }
        s.note_clock(Some(60), None);
        let st = s.lock();
        let due = latest_due(&st.tasks[0], at(10, 0), st.tz_offset_min).unwrap();
        assert_eq!(due, at(2, 30));
        assert!(
            due <= st.tasks[0].last_due_ms,
            "today's run would start again"
        );
        drop(st);
        // And back: still the same day's run, and tomorrow's is still ahead.
        s.note_clock(Some(120), None);
        let st = s.lock();
        assert_eq!(st.tasks[0].last_due_ms, at(1, 30));
        // A task that never ran, and one that runs once, stay as they are.
        let mut once = task(Repeat::Once, "00:00", vec![]);
        once.last_due_ms = 5;
        assert_eq!(moved_due(&once, &fixed(60), &fixed(0)), 5);
        assert_eq!(
            moved_due(&task(Repeat::Daily, "03:30", vec![]), &fixed(60), &fixed(0)),
            0
        );
    }

    #[test]
    fn a_new_time_counts_from_now() {
        let mut t = task(Repeat::Daily, "12:00", vec![]);
        assert_eq!(t.armed_ms, 0);
        // Nothing about its time changed: as before.
        let b = TaskBody {
            label: Some("x2".into()),
            time: Some("12:00".into()),
            ..TaskBody::default()
        };
        apply(&mut t, b).unwrap();
        assert_eq!(t.armed_ms, 0);
        // Moved to a time that passed earlier today: not run at once, not missed.
        let now = crate::logs::now_ms();
        let b = TaskBody {
            time: Some("00:00".into()),
            ..TaskBody::default()
        };
        apply(&mut t, b).unwrap();
        assert!(t.armed_ms >= now);
        let due = latest_due(&t, t.armed_ms, 0).unwrap();
        assert!(due <= t.armed_ms);
    }

    #[test]
    fn a_task_is_checked_as_a_whole() {
        let mut t = task(Repeat::Daily, "03:30", vec![]);
        t.label.clear();
        assert!(apply(&mut t, TaskBody::default()).is_ok());
        assert_eq!(t.label, "Reminder");
        let mut b = TaskBody {
            action: Some(Action::Rest),
            ..TaskBody::default()
        };
        assert!(apply(&mut t.clone(), b).is_err(), "rest needs a PS4");
        b = TaskBody {
            time: Some("25:00".into()),
            ..TaskBody::default()
        };
        assert!(apply(&mut t.clone(), b).is_err());
        b = TaskBody {
            repeat: Some(Repeat::Weekly),
            weekdays: Some(vec![9]),
            ..TaskBody::default()
        };
        assert!(apply(&mut t.clone(), b).is_err(), "no real day left");
        b = TaskBody {
            repeat: Some(Repeat::Once),
            ..TaskBody::default()
        };
        assert!(apply(&mut t.clone(), b).is_err());
    }
}
