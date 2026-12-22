//! Scheduled tasks, run by the engine at a time of day: `GET/POST /api/schedules`,
//! `POST /api/schedules/{id}`, `POST /api/schedules/{id}/remove`, `POST /api/schedules/{id}/run`.
//!
//! A task is daily, weekly (on chosen days) or once, at a wall-clock time of the person's clock,
//! and does one thing: `save_backup` (a pass of the automatic save backups for a PS4),
//! `cleanup_scan` (look for leftovers on a PS4: nothing is deleted), `rest` (put a PS4 in rest
//! mode, only when nothing runs on it) or `reminder` (only a note in the app's Activity).
//!
//! The engine runs them, so they happen with no app window open while the engine runs. A run that
//! came due while the engine was not running is not done late (more than 15 minutes): it is marked
//! missed, and the app shows it. The clock: the engine keeps the offset from UTC that the app last
//! sent (`tz_offset_min`, minutes east of UTC); a client that sends a different one (summer time)
//! moves every task with it. Kept in `<data dir>/schedules.json`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;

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
/// The longest a task's work is followed (a big cleanup scan, a long backup).
const MAX_RUN: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    SaveBackup,
    CleanupScan,
    Rest,
    Reminder,
}

impl Action {
    fn needs_console(self) -> bool {
        self != Action::Reminder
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub label: String,
    pub action: Action,
    /// The PS4 (every action but `reminder`).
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
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    tz_offset_min: i32,
    #[serde(default)]
    tasks: Vec<Task>,
}

pub struct Schedules {
    file: Option<PathBuf>,
    stored: Mutex<Stored>,
    /// Held while the file is written ([`Self::save`]).
    saving: Mutex<()>,
    api: OnceLock<Router>,
    running: Mutex<std::collections::HashSet<String>>,
    started: AtomicBool,
    next: AtomicU64,
    pub tick: Duration,
    /// How often a task's work is looked at while it runs (tests shorten it).
    pub poll: Duration,
}

impl Default for Schedules {
    fn default() -> Self {
        Schedules::build(None, Duration::from_secs(30), Duration::from_secs(2))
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

/// The latest time at or before `now_ms` the task was due, on a clock `offset_min` east of UTC.
pub fn latest_due(t: &Task, now_ms: u64, offset_min: i32) -> Option<u64> {
    match t.repeat {
        Repeat::Once => t.at_ms.filter(|a| *a <= now_ms),
        Repeat::Daily | Repeat::Weekly => {
            let (h, m) = parse_time(t.time.as_deref()?)?;
            if t.repeat == Repeat::Weekly && t.weekdays.is_empty() {
                return None;
            }
            let off = i64::from(offset_min) * 60_000;
            let local_now = now_ms as i64 + off;
            let today = local_now.div_euclid(DAY_MS);
            for back in 0..=7 {
                let day = today - back;
                // 1970-01-01 was a Thursday (4).
                let weekday = (day + 4).rem_euclid(7) as u8;
                if t.repeat == Repeat::Weekly && !t.weekdays.contains(&weekday) {
                    continue;
                }
                let local = day * DAY_MS + h * 3_600_000 + m * 60_000;
                if local <= local_now {
                    return u64::try_from(local - off).ok();
                }
            }
            None
        }
    }
}

/// A task's `last_due_ms` after the clock moved `moved_ms` east: the same day's run on the new
/// clock. A daily or weekly run already dealt with today is at another instant on the new clock
/// (an hour later after summer time ends); left where it was, that run read as a new one and was
/// started again or marked missed.
fn moved_due(t: &Task, moved_ms: i64) -> u64 {
    if t.repeat == Repeat::Once || t.last_due_ms == 0 {
        return t.last_due_ms;
    }
    u64::try_from(t.last_due_ms as i64 - moved_ms).unwrap_or(0)
}

/// The next time after `now_ms` the task is due.
pub fn next_due(t: &Task, now_ms: u64, offset_min: i32) -> Option<u64> {
    match t.repeat {
        Repeat::Once => t.at_ms.filter(|a| *a > now_ms),
        Repeat::Daily | Repeat::Weekly => {
            // The latest due time seen from up to 8 days ahead, walked back a day at a time.
            let mut best = None;
            for ahead in 1..=8u64 {
                let probe = now_ms + ahead * DAY_MS as u64;
                if let Some(d) = latest_due(t, probe, offset_min) {
                    if d > now_ms && best.is_none_or(|b| d < b) {
                        best = Some(d);
                    }
                }
            }
            best
        }
    }
}

impl Schedules {
    pub fn build(file: Option<PathBuf>, tick: Duration, poll: Duration) -> Schedules {
        let stored = file
            .as_ref()
            .and_then(|f| crate::settings_store::read_kept_or_aside::<Stored>(f))
            .unwrap_or_default();
        Schedules {
            file,
            stored: Mutex::new(stored),
            saving: Mutex::new(()),
            api: OnceLock::new(),
            running: Mutex::default(),
            started: AtomicBool::new(false),
            next: AtomicU64::new(0),
            tick,
            poll,
        }
    }

    pub fn from_data_dir(dir: Option<&std::path::Path>) -> Schedules {
        Schedules::build(
            dir.map(|d| d.join(FILE)),
            Duration::from_secs(30),
            Duration::from_secs(2),
        )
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
        let bytes = serde_json::to_vec_pretty(&*self.lock()).unwrap_or_default();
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

    fn note_offset(&self, offset: Option<i32>) {
        let Some(o) = offset.filter(|o| (-14 * 60..=14 * 60).contains(o)) else {
            return;
        };
        let changed = {
            let mut s = self.lock();
            let changed = s.tz_offset_min != o;
            if changed {
                let moved = i64::from(o - s.tz_offset_min) * 60_000;
                for t in s.tasks.iter_mut() {
                    t.last_due_ms = moved_due(t, moved);
                }
            }
            s.tz_offset_min = o;
            changed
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
            let off = s.tz_offset_min;
            for t in s.tasks.iter_mut().filter(|t| t.enabled) {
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
                t.last_due_ms = due;
                changed = true;
                if now - due > CATCH_UP_MS {
                    // (Whether that one ran, before the clock was set back, is not known.)
                    if !set_back {
                        t.missed_ms = Some(due);
                    }
                } else {
                    to_run.push((t.id.clone(), due));
                }
                if t.repeat == Repeat::Once {
                    t.enabled = false;
                }
            }
        }
        if changed {
            self.save();
        }
        let mut skipped = false;
        for (id, due) in to_run {
            // Its last run is still going (a long backup): this one is not run on top of it.
            if !self.spawn_run(st.clone(), &id) {
                if let Some(t) = self.lock().tasks.iter_mut().find(|t| t.id == id) {
                    t.missed_ms = Some(due);
                    skipped = true;
                }
            }
        }
        if skipped {
            self.save();
        }
    }

    /// Runs a task now in the background. False when it runs already or is not there.
    pub fn spawn_run(self: &Arc<Self>, st: AppState, id: &str) -> bool {
        let Some(task) = self.lock().tasks.iter().find(|t| t.id == id).cloned() else {
            return false;
        };
        if !self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string())
        {
            return false;
        }
        let me = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            ps4upload_core::clog!(Info, "schedule", "{id} ({:?}) starts", task.action);
            let r = match tokio::time::timeout(MAX_RUN, me.run(&st, &task)).await {
                Ok(r) => r,
                Err(_) => RunResult {
                    ok: false,
                    message: "it did not finish in two hours".into(),
                    reason: Some("timeout".into()),
                    ..RunResult::default()
                },
            };
            let r = RunResult {
                at_ms: crate::logs::now_ms(),
                ..r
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
            if let Some(t) = me.lock().tasks.iter_mut().find(|t| t.id == id) {
                t.last = Some(r);
            }
            me.save();
            me.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        });
        true
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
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

    fn failed(status: StatusCode, reply: &Value) -> RunResult {
        RunResult {
            ok: false,
            message: reply
                .get("error")
                .and_then(Value::as_str)
                .map_or_else(|| format!("the engine answered {status}"), String::from),
            reason: Some(
                reply
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("internal")
                    .to_string(),
            ),
            ..RunResult::default()
        }
    }

    async fn run(&self, st: &AppState, t: &Task) -> RunResult {
        let addr = t.addr.clone().unwrap_or_default();
        match t.action {
            Action::Reminder => RunResult {
                ok: true,
                message: t.label.clone(),
                ..RunResult::default()
            },
            Action::Rest => {
                let mut running = crate::helper_send::running_on(st, &addr);
                if st.saves_auto.running_for(&addr) || crate::console_backup::running_on(&addr) {
                    running.push("backup");
                }
                if !running.is_empty() {
                    return RunResult {
                        ok: false,
                        message: format!(
                            "the PS4 was busy ({}), so it was left on",
                            running.join(", ")
                        ),
                        reason: Some("busy".into()),
                        ..RunResult::default()
                    };
                }
                let (status, reply) = self
                    .call(
                        Method::POST,
                        "/api/ps4/power",
                        Some(json!({ "addr": addr, "op": "rest" })),
                    )
                    .await;
                if !status.is_success() {
                    return Self::failed(status, &reply);
                }
                RunResult {
                    ok: true,
                    message: "the PS4 went to rest mode".into(),
                    ..RunResult::default()
                }
            }
            Action::SaveBackup => {
                if !st.saves_auto.spawn_pass(st.clone(), addr.clone()) {
                    return RunResult {
                        ok: false,
                        message: "a backup of this PS4's saves was running already".into(),
                        reason: Some("busy".into()),
                        ..RunResult::default()
                    };
                }
                while st.saves_auto.running_for(&addr) {
                    tokio::time::sleep(self.poll).await;
                }
                let pass = st.saves_auto.last_pass(&addr).unwrap_or_default();
                match pass.error {
                    Some(e) => RunResult {
                        ok: false,
                        message: e,
                        reason: pass.reason,
                        ..RunResult::default()
                    },
                    None => RunResult {
                        ok: true,
                        message: format!(
                            "games backed up: {}, unchanged: {}, waiting: {}",
                            pass.backed_up.len(),
                            pass.unchanged,
                            pass.waiting.len()
                        ),
                        figures: Some(json!({
                            "backed_up": pass.backed_up.len(),
                            "unchanged": pass.unchanged,
                            "waiting": pass.waiting.len(),
                        })),
                        ..RunResult::default()
                    },
                }
            }
            Action::CleanupScan => {
                let (status, reply) = self
                    .call(
                        Method::POST,
                        "/api/ps4/cleanup/scan",
                        Some(json!({ "addr": addr })),
                    )
                    .await;
                if !status.is_success() {
                    return Self::failed(status, &reply);
                }
                let Some(id) = reply.get("id").and_then(Value::as_str).map(String::from) else {
                    return Self::failed(status, &json!({ "error": "the scan has no id" }));
                };
                let mut last = reply;
                while last.get("state").and_then(Value::as_str) == Some("running") {
                    tokio::time::sleep(self.poll).await;
                    let (status, r) = self
                        .call(Method::GET, &format!("/api/ps4/cleanup/scan/{id}"), None)
                        .await;
                    if !status.is_success() {
                        return Self::failed(status, &r);
                    }
                    last = r;
                }
                if last.get("state").and_then(Value::as_str) != Some("done") {
                    return RunResult {
                        ok: false,
                        message: last
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("the scan stopped")
                            .to_string(),
                        reason: Some("cancelled".into()),
                        ..RunResult::default()
                    };
                }
                let items = last
                    .get("items")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let bytes = last.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
                RunResult {
                    ok: true,
                    message: format!(
                        "leftovers found: {items} ({bytes} bytes); nothing was deleted"
                    ),
                    figures: Some(json!({ "items": items, "bytes": bytes })),
                    ..RunResult::default()
                }
            }
        }
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

fn task_json(t: &Task, now: u64, off: i32, running: bool) -> Value {
    let mut v = json!(t);
    v["next_ms"] = json!(t.enabled.then(|| next_due(t, now, off)).flatten());
    v["running"] = json!(running);
    v
}

fn list_json(s: &Schedules) -> Value {
    let now = crate::logs::now_ms();
    let stored = s.lock().clone();
    let running = s.running.lock().unwrap_or_else(|e| e.into_inner()).clone();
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
}

/// `GET /api/schedules?tz_offset_min=` → `{tz_offset_min, tasks:[{id, label, action, addr?,
/// repeat, time?, weekdays?, at_ms?, enabled, armed_ms, last_due_ms, last?:{at_ms, ok, message,
/// reason?, figures?}, missed_ms?, next_ms, running}]}`. `tz_offset_min` (minutes east of UTC, the
/// person's clock) is kept for every task's time of day.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    st.schedules.note_offset(q.tz_offset_min);
    Json(list_json(&st.schedules)).into_response()
}

#[derive(Deserialize, Default)]
pub struct TaskBody {
    label: Option<String>,
    action: Option<Action>,
    #[serde(alias = "console", alias = "host")]
    addr: Option<String>,
    repeat: Option<Repeat>,
    time: Option<String>,
    weekdays: Option<Vec<u8>>,
    at_ms: Option<u64>,
    enabled: Option<bool>,
    tz_offset_min: Option<i32>,
    /// Forget the last missed run (it was dealt with).
    clear_missed: Option<bool>,
}

/// Applies `b` to `t`, then checks the whole task.
fn apply(t: &mut Task, b: TaskBody) -> Result<(), String> {
    let when = (t.repeat, t.time.clone(), t.weekdays.clone(), t.at_ms);
    if let Some(l) = b.label {
        t.label = l.trim().chars().take(MAX_LABEL_CHARS).collect();
    }
    if let Some(a) = b.action {
        t.action = a;
    }
    if let Some(a) = b.addr {
        t.addr = crate::given_addr(Some(a));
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
    if when != (t.repeat, t.time.clone(), t.weekdays.clone(), t.at_ms) {
        t.armed_ms = crate::logs::now_ms();
    }
    if t.action.needs_console() && t.addr.is_none() {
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
        }
        .to_string();
    }
    Ok(())
}

/// `POST /api/schedules {label?, action: save_backup|cleanup_scan|rest|reminder, addr?, repeat:
/// daily|weekly|once, time?: "HH:MM", weekdays?: [0-6], at_ms?, enabled?, tz_offset_min?}` → 201
/// with the task. A task that does not fit: 400 `bad_request`.
pub async fn add(State(st): State<AppState>, Json(b): Json<TaskBody>) -> Response {
    st.schedules.note_offset(b.tz_offset_min);
    let (Some(action), Some(repeat)) = (b.action, b.repeat) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "action and repeat are needed",
        );
    };
    let now = crate::logs::now_ms();
    let n = st.schedules.next.fetch_add(1, Ordering::Relaxed) + 1;
    let mut t = Task {
        id: format!("s{now}-{n}"),
        label: String::new(),
        action,
        addr: None,
        repeat,
        time: None,
        weekdays: Vec::new(),
        at_ms: None,
        enabled: true,
        armed_ms: now,
        last_due_ms: 0,
        last: None,
        missed_ms: None,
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
    st.schedules.note_offset(b.tz_offset_min);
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
    Json(task_json(&t, crate::logs::now_ms(), off, false)).into_response()
}

/// `POST /api/schedules/{id}/remove` → `{removed: true, id}`.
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
    Json(json!({ "removed": true, "id": id })).into_response()
}

/// `POST /api/schedules/{id}/run` → 202 `{started: true}`: the task now, whatever its time. One
/// already running: 409 `busy`.
pub async fn run_now(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    if !st.schedules.lock().tasks.iter().any(|t| t.id == id) {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no such task");
    }
    let s = st.schedules.clone();
    if !s.spawn_run(st.clone(), &id) {
        return api_err(StatusCode::CONFLICT, "busy", "this task is running already");
    }
    (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(repeat: Repeat, time: &str, weekdays: Vec<u8>) -> Task {
        Task {
            id: "s".into(),
            label: "x".into(),
            action: Action::Reminder,
            addr: None,
            repeat,
            time: Some(time.into()),
            weekdays,
            at_ms: None,
            enabled: true,
            armed_ms: 0,
            last_due_ms: 0,
            last: None,
            missed_ms: None,
        }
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
        let dir = std::env::temp_dir().join(format!("ps4upload-schedrace-{}", std::process::id()));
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
        let dir = std::env::temp_dir().join(format!("ps4upload-schedbad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("schedules.json");
        std::fs::write(&file, b"{\"tasks\": [cut").unwrap();
        let s = Schedules::build(Some(file.clone()), Duration::ZERO, Duration::ZERO);
        s.note_offset(Some(60));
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
        s.note_offset(Some(60));
        let st = s.lock();
        let due = latest_due(&st.tasks[0], at(10, 0), st.tz_offset_min).unwrap();
        assert_eq!(due, at(2, 30));
        assert!(
            due <= st.tasks[0].last_due_ms,
            "today's run would start again"
        );
        drop(st);
        // And back: still the same day's run, and tomorrow's is still ahead.
        s.note_offset(Some(120));
        let st = s.lock();
        assert_eq!(st.tasks[0].last_due_ms, at(1, 30));
        // A task that never ran, and one that runs once, stay as they are.
        let mut once = task(Repeat::Once, "00:00", vec![]);
        once.last_due_ms = 5;
        assert_eq!(moved_due(&once, 3_600_000), 5);
        assert_eq!(
            moved_due(&task(Repeat::Daily, "03:30", vec![]), 3_600_000),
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
