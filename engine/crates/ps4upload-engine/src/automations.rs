//! What an automation does: the steps of a scheduled task (schedules.rs keeps the tasks and their
//! clock). "Wake the PS4, install what is new in this folder, back up its saves, then rest mode."
//!
//! What it never does, whatever its steps say:
//! - put a PS4 in rest mode while a game is open there, someone uses Remote Play or a Play Room, or
//!   anything is still being copied or installed, by this device or another one;
//! - guess about a PS4 that does not answer: it is left as it is, and nothing is put on a line to
//!   run whenever it comes back;
//! - install over a game that is there, or take a package that is still being copied;
//! - carry on after a PS4 that did not wake.
//!
//! The steps are the engine's own routes, so an install here is the install the app makes. The
//! world they need is a trait: their order and their rules are tested without a PS4
//! (automations_tests.rs). None of it was tried on a PS4 yet.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::awake::Moment;
use crate::games::Game;
use crate::library::{cmp_version, status_on_ps4, Package};
use crate::AppState;

/// From rest mode to a helper that answers.
const WAKE_WAIT: Duration = Duration::from_secs(4 * 60);
/// The longest a line of installs is waited for: a night.
const WORK_WAIT: Duration = Duration::from_secs(10 * 3600);
/// How long Rest waits for something still being copied or installed.
const BUSY_WAIT: Duration = Duration::from_secs(3 * 3600);
/// The longest one save backup or one look for leftovers takes.
const ONE_WAIT: Duration = Duration::from_secs(2 * 3600);
/// A PS4 with nobody at it is told this often that it is in use, while a step works on it.
const TICK_EVERY: Duration = Duration::from_secs(120);
/// A package changed less than this ago may still be arriving.
const FRESH: Duration = Duration::from_secs(60);
/// And one that changes within this long is.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// The most a PS4 takes to fall asleep. It says "standby" at once, and its helper goes on answering
/// for some 20 seconds: a PS4 Pro (9.00) asked to work in between dropped off the network and needed
/// its power button. Nothing is asked of it until it has settled.
const FALLS_ASLEEP: Duration = Duration::from_secs(2 * 60);
/// Looks in a row that may fail before the PS4 counts as not answering.
const LOOKS: u32 = 3;
/// Packages one folder step takes. (The queue forgets its finished items past 200.)
const FOLDER_MAX: usize = 100;
pub(crate) const MAX_STEPS: usize = 12;

/// One thing it does, in the order given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Step {
    /// Wakes the PS4 and signs its user in (Remote Play's pairing), and waits for the helper.
    Wake,
    /// Installs the packages in this folder of the engine's computer that it has not installed
    /// from there yet.
    InstallFolder { path: String },
    /// Runs what waits on the engine's queue for this PS4, paused items included.
    RunQueue,
    /// Backs up the saves that changed, as Save Data › Automatic backups is set up.
    BackUpSaves,
    /// Looks for leftovers. Nothing is deleted.
    CleanupScan,
    /// Rest mode, when nothing on the PS4 stands against it.
    Rest,
    /// Only a note in the app's Activity.
    Reminder,
}

impl Step {
    pub fn name(&self) -> &'static str {
        match self {
            Step::Wake => "wake",
            Step::InstallFolder { .. } => "install_folder",
            Step::RunQueue => "run_queue",
            Step::BackUpSaves => "back_up_saves",
            Step::CleanupScan => "cleanup_scan",
            Step::Rest => "rest",
            Step::Reminder => "reminder",
        }
    }
}

/// What is wrong with a list of steps, in words.
pub(crate) fn check_steps(steps: &[Step]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("steps lists at least one thing to do".into());
    }
    if steps.len() > MAX_STEPS {
        return Err(format!("steps lists at most {MAX_STEPS}"));
    }
    for s in steps {
        if let Step::InstallFolder { path } = s {
            if !Path::new(path.trim()).is_absolute() {
                return Err("path is a folder on the computer PS4Upload runs on".into());
            }
        }
    }
    Ok(())
}

/// How one step went. `code` is for the client's words; `detail` a name, a count or a reason.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepResult {
    pub step: String,
    /// It did what it is for. A PS4 left on because it is in use is `false`.
    pub ok: bool,
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The reason token of the route that said no (`helper_not_running`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figures: Option<Value>,
}

fn good(code: &str, detail: impl Into<String>) -> StepResult {
    StepResult {
        ok: true,
        code: code.into(),
        detail: detail.into(),
        ..StepResult::default()
    }
}

/// A step that ended before it did what it is for.
type Ended = Box<StepResult>;

fn bad(code: &str, detail: impl Into<String>) -> StepResult {
    StepResult {
        ok: false,
        ..good(code, detail)
    }
}

impl StepResult {
    fn because(mut self, no: &No) -> StepResult {
        self.reason = Some(no.reason.clone()).filter(|r| !r.is_empty());
        self
    }

    /// The step in plain English: the log, the API's `message` and a notice's text.
    pub fn words(&self) -> String {
        let d = &self.detail;
        match self.code.as_str() {
            "awake" => "the PS4 woke up".into(),
            "awake_already" => "the PS4 was on already".into(),
            "no_wake" if d.is_empty() => "the PS4 did not wake up".into(),
            "no_wake" => format!("the PS4 did not wake up: {d}"),
            "not_paired" => "the PS4 could not be woken: Remote Play is not paired with it".into(),
            "no_helper" => "the PS4 is on, but its PS4Upload helper does not answer".into(),
            "no_answer" if d.is_empty() => "the PS4 did not answer, so nothing was done".into(),
            "no_answer" => format!("the PS4 did not answer, so nothing was done: {d}"),
            "installed" => format!("packages installed: {d}"),
            "games_unread" => {
                format!("the PS4's list of games could not be read, so nothing was installed: {d}")
            }
            "nothing_new" => "nothing new in the folder".into(),
            "left_out" => format!("not installed, still being copied or not a whole package: {d}"),
            "nothing_waiting" => "nothing was waiting".into(),
            "some_failed" => format!("not everything was installed: {d}"),
            "folder" => format!("the folder could not be read: {d}"),
            "backed_up" | "saves_wait" => {
                let n = |k: &str| {
                    self.figures
                        .as_ref()
                        .and_then(|f| f[k].as_u64())
                        .unwrap_or(0)
                };
                format!(
                    "games backed up: {}, unchanged: {}, waiting: {}",
                    n("backed_up"),
                    n("unchanged"),
                    n("waiting")
                )
            }
            "scanned" => {
                let f = self.figures.clone().unwrap_or_default();
                format!(
                    "leftovers found: {} ({} bytes); nothing was deleted",
                    f["items"], f["bytes"]
                )
            }
            "resting" => "the PS4 went to rest mode".into(),
            "resting_already" => "the PS4 was in rest mode already".into(),
            "game_open" => "a game is open on the PS4, so it was left on".into(),
            "friends_playing" => "friends are playing on the PS4, so it was left on".into(),
            "remote_play" => "Remote Play is in use on the PS4, so it was left on".into(),
            "busy" => format!("the PS4 was busy ({d}), so it was left on"),
            "left_on" => {
                format!("it could not be told whether the PS4 is in use, so it was left on: {d}")
            }
            "no_rest" => format!("the PS4 did not go to rest mode: {d}"),
            "too_long" => "it took too long".into(),
            "stopped" => "it was stopped".into(),
            "interrupted" => "PS4Upload was closed while it ran".into(),
            _ if d.is_empty() => self.code.clone(),
            _ => d.clone(),
        }
    }
}

/// A route's no: its reason token and its words.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct No {
    pub reason: String,
    pub text: String,
}

impl No {
    fn new(reason: &str, text: impl Into<String>) -> No {
        No {
            reason: reason.into(),
            text: text.into(),
        }
    }

    pub(crate) fn from_reply(status: StatusCode, reply: &Value) -> No {
        let word = |k: &str| reply.get(k).and_then(Value::as_str);
        No {
            reason: word("reason").unwrap_or("internal").to_string(),
            text: word("error").map_or_else(|| format!("the engine answered {status}"), Into::into),
        }
    }
}

/// How a PS4 looks from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    /// Its helper answers.
    Helper,
    /// It is on, and its helper does not answer.
    On,
    /// It says that it rests.
    Rests,
    /// Nothing answers: off, resting or away. Never taken for one of them.
    Silent,
}

/// One item of the engine's queue.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Row {
    id: String,
    status: String,
    label: String,
    error: String,
    code: String,
}

impl Row {
    fn going(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    /// On the PS4: installed now, or there before (the PS4 said so and changed nothing).
    fn is_there(&self) -> bool {
        self.status == "done" || self.code == "already_installed"
    }

    /// Nobody knows how it ended (the engine stopped, the PS4 stopped answering about it): the PS4
    /// may have it, or still be at it.
    fn unknown(&self) -> bool {
        self.status == "interrupted" || self.code == "install_lost"
    }
}

/// What a folder holds for a PS4.
#[derive(Clone, Debug, Default, PartialEq)]
struct Found {
    /// To install, in this order: the file, and the key it is remembered by.
    take: Vec<(PathBuf, String)>,
    /// On the PS4 already.
    there: Vec<String>,
    /// File names left for another time: still being copied, not whole, or their game is missing.
    left: Vec<String>,
}

enum Saves {
    /// Another backup of this PS4 runs: later.
    Later,
    Done(StepResult),
}

/// What the steps need of the world.
#[async_trait]
trait World: Send + Sync {
    async fn see(&self) -> Seen;
    /// Whether a PS4 that says it rests is done falling asleep: its helper is silent.
    async fn settled(&self) -> bool;
    /// Sends the wake. `not_registered`: Remote Play is not paired.
    async fn wake(&self) -> Result<(), No>;
    /// The PS4's idle time starts again.
    async fn tick(&self);
    /// Why the PS4 must not go to rest mode now: a code, and a name to say with it. An error: it
    /// could not be told.
    async fn in_use(&self) -> Result<Option<(&'static str, String)>, String>;
    async fn rest(&self) -> Result<(), No>;
    async fn packages(&self, folder: &str, known: &BTreeSet<String>) -> Result<Found, Ended>;
    /// Puts an install of `file` on the engine's queue: the item's id.
    async fn queue_install(&self, file: &Path) -> Result<String, No>;
    async fn queue_resume(&self, id: &str) -> Result<(), No>;
    /// Takes an item off the queue that has not started.
    async fn queue_remove(&self, id: &str);
    fn queue(&self) -> Vec<Row>;
    async fn back_up(&self) -> Saves;
    async fn scan(&self) -> StepResult;
    /// Remembers what is installed and what is on the queue, over a restart too.
    fn keep(&self, memory: &Memory);
    async fn sleep(&self, d: Duration);
    fn now(&self) -> Instant;
}

/// What an automation remembers of the packages it installs from a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// On the PS4: `name|size|time` of each file.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub installed: BTreeSet<String>,
    /// On the engine's queue (item → file), so a run cut off by a restart does not install twice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub queued: BTreeMap<String, String>,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        self.installed.is_empty() && self.queued.is_empty()
    }
}

struct Job<'a> {
    w: &'a dyn World,
    /// The automation's name: what a reminder says.
    label: &'a str,
    stop: &'a AtomicBool,
    memory: Memory,
}

/// A wait: looks every so often until the time is up or someone stops it.
struct Wait {
    since: Instant,
    ticked: Instant,
    limit: Duration,
    every: Duration,
}

impl Job<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn wait(&self, limit: Duration, every: Duration) -> Wait {
        let now = self.w.now();
        Wait {
            since: now,
            ticked: now,
            limit,
            every,
        }
    }

    /// Until the next look; the step's end when there is none.
    async fn next(&self, p: &mut Wait) -> Result<(), Ended> {
        if self.stopped() {
            return Err(bad("stopped", "").into());
        }
        let now = self.w.now();
        if now.duration_since(p.since) >= p.limit {
            return Err(bad("too_long", "").into());
        }
        if now.duration_since(p.ticked) >= TICK_EVERY {
            p.ticked = now;
            self.w.tick().await;
        }
        self.w.sleep(p.every).await;
        Ok(())
    }

    async fn step(&mut self, s: &Step) -> StepResult {
        // Work for a PS4 that does not answer would wait on the queue and start by surprise when
        // someone turns the PS4 on.
        if matches!(
            s,
            Step::InstallFolder { .. } | Step::RunQueue | Step::BackUpSaves | Step::CleanupScan
        ) {
            let mut looks = 1;
            loop {
                match self.w.see().await {
                    Seen::Helper => break,
                    // One look that failed is a busy moment.
                    _ if looks < LOOKS => looks += 1,
                    Seen::On => return bad("no_helper", ""),
                    Seen::Rests | Seen::Silent => return bad("no_answer", ""),
                }
                self.w.sleep(LOOK_AGAIN).await;
            }
        }
        let r = match s {
            Step::Wake => self.wake().await,
            Step::InstallFolder { path } => self.install_folder(path).await,
            Step::RunQueue => self.run_queue().await,
            Step::BackUpSaves => self.back_up().await,
            Step::CleanupScan => Ok(self.w.scan().await),
            Step::Rest => self.rest().await,
            Step::Reminder => Ok(good("reminder", self.label)),
        };
        r.unwrap_or_else(|e| *e)
    }

    /// Until the PS4 has settled in rest mode (true), or [`FALLS_ASLEEP`] is over.
    async fn asleep(&mut self) -> Result<bool, Ended> {
        let t0 = self.w.now();
        while !self.w.settled().await {
            if self.stopped() {
                return Err(bad("stopped", "").into());
            }
            if self.w.now().duration_since(t0) >= FALLS_ASLEEP {
                return Ok(false);
            }
            self.w.sleep(Duration::from_secs(5)).await;
        }
        Ok(true)
    }

    async fn wake(&mut self) -> Result<StepResult, Ended> {
        let mut seen = self.w.see().await;
        if seen == Seen::Helper {
            return Ok(good("awake_already", ""));
        }
        // One that is on needs no wake, only its helper; someone may be using it.
        let mut said = No::default();
        if seen == Seen::Rests {
            // On its way into rest mode a wake would be lost.
            self.asleep().await?;
        }
        if seen != Seen::On {
            if let Err(no) = self.w.wake().await {
                if no.reason == "not_registered" {
                    return Err(bad("not_paired", "").because(&no).into());
                }
                // The sign-in after the wake can fail though the PS4 wakes.
                said = no;
            }
        }
        let mut p = self.wait(WAKE_WAIT, Duration::from_secs(5));
        loop {
            match self.next(&mut p).await {
                Ok(()) => {}
                Err(e) if e.code != "too_long" => return Err(e),
                Err(_) if seen == Seen::On => return Err(bad("no_helper", "").into()),
                Err(_) => return Err(bad("no_wake", said.text.clone()).because(&said).into()),
            }
            seen = self.w.see().await;
            if seen == Seen::Helper {
                return Ok(good("awake", ""));
            }
        }
    }

    async fn install_folder(&mut self, path: &str) -> Result<StepResult, Ended> {
        // What an earlier run left on the queue when the engine stopped: still this automation's.
        self.settle();
        let known: BTreeSet<String> = self
            .memory
            .installed
            .iter()
            .chain(self.memory.queued.values())
            .cloned()
            .collect();
        let found = self.w.packages(path, &known).await?;
        self.memory.installed.extend(found.there);
        let mut refused = None;
        for (file, key) in found.take {
            if self.stopped() {
                break;
            }
            match self.w.queue_install(&file).await {
                Ok(id) => {
                    self.memory.queued.insert(id, key);
                    self.w.keep(&self.memory);
                }
                Err(no) => {
                    refused = Some(no);
                    break;
                }
            }
        }
        self.w.keep(&self.memory);
        let mine: HashSet<String> = self.memory.queued.keys().cloned().collect();
        let ends = self.follow(&mine).await?;
        if let Some(no) = refused {
            return Err(bad("some_failed", no.text.clone()).because(&no).into());
        }
        let new: Vec<Row> = ends
            .into_iter()
            .filter(|r| r.code != "already_installed")
            .collect();
        let said = say_ends(&new)?;
        let left = found.left.join(", ");
        Ok(match (new.is_empty(), left.is_empty()) {
            (false, true) => said,
            (false, false) => StepResult {
                figures: Some(json!({ "left_out": left })),
                ..said
            },
            (true, true) => good("nothing_new", ""),
            (true, false) => good("left_out", left),
        })
    }

    /// Moves what ended on the queue out of `queued`: on the PS4, or free to be tried again. What
    /// may still be going on the PS4 stays.
    fn settle(&mut self) {
        if self.memory.queued.is_empty() {
            return;
        }
        let rows = self.w.queue();
        let before = self.memory.clone();
        let Memory { installed, queued } = &mut self.memory;
        queued.retain(|id, key| match rows.iter().find(|r| r.id == *id) {
            // Someone paused it: it is theirs to start again, and never put on twice. The same for
            // one whose end nobody knows: resumed, it is installed or found there, and once it is
            // taken off the queue the next run looks at its package again.
            Some(r) if r.going() || r.status == "paused" || r.unknown() => true,
            Some(r) if r.is_there() => {
                installed.insert(std::mem::take(key));
                false
            }
            _ => false,
        });
        if self.memory != before {
            self.w.keep(&self.memory);
        }
    }

    async fn run_queue(&mut self) -> Result<StepResult, Ended> {
        let rows = self.w.queue();
        let mine: HashSet<String> = rows
            .iter()
            .filter(|r| r.going() || r.status == "paused")
            .map(|r| r.id.clone())
            .collect();
        if mine.is_empty() {
            return Ok(good("nothing_waiting", ""));
        }
        for r in rows.iter().filter(|r| r.status == "paused") {
            if let Err(no) = self.w.queue_resume(&r.id).await {
                return Err(bad("some_failed", no.text.clone()).because(&no).into());
            }
        }
        let ends = self.follow(&mine).await?;
        say_ends(&ends)
    }

    /// Waits until none of the items `mine` waits or runs, and returns their ends. When the wait
    /// ends before they do, the installs this automation put there and that have not started are
    /// taken off again; one under way goes on.
    async fn follow(&mut self, mine: &HashSet<String>) -> Result<Vec<Row>, Ended> {
        let mut p = self.wait(WORK_WAIT, Duration::from_secs(5));
        loop {
            let rows: Vec<Row> = self
                .w
                .queue()
                .into_iter()
                .filter(|r| mine.contains(&r.id))
                .collect();
            self.settle();
            if !rows.iter().any(Row::going) {
                return Ok(rows);
            }
            if let Err(e) = self.next(&mut p).await {
                for r in rows.iter().filter(|r| r.status == "queued") {
                    if self.memory.queued.contains_key(&r.id) {
                        self.w.queue_remove(&r.id).await;
                    }
                }
                self.settle();
                return Err(e);
            }
        }
    }

    async fn back_up(&mut self) -> Result<StepResult, Ended> {
        let mut p = self.wait(ONE_WAIT, Duration::from_secs(30));
        loop {
            match self.w.back_up().await {
                Saves::Done(r) => return Ok(r),
                Saves::Later => self.next(&mut p).await?,
            }
        }
    }

    async fn rest(&mut self) -> Result<StepResult, Ended> {
        // Asked, and if it can't be told, left on: never a guess. Work that ends by itself is
        // waited for: a PS4 still installing at night would otherwise stay on until morning.
        let mut p = self.wait(BUSY_WAIT, Duration::from_secs(30));
        let mut unsure = 0;
        let mut doing = String::new();
        loop {
            match self.w.see().await {
                Seen::Helper => match self.w.in_use().await {
                    Ok(None) => break,
                    Ok(Some(("busy", what))) => {
                        unsure = 0;
                        doing = what;
                    }
                    Ok(Some((code, what))) => return Err(bad(code, what).into()),
                    Err(e) => {
                        unsure += 1;
                        if unsure >= LOOKS {
                            return Err(bad("left_on", e).into());
                        }
                    }
                },
                // It went by itself.
                Seen::Rests => return Ok(good("resting_already", "")),
                other => {
                    unsure += 1;
                    if unsure >= LOOKS {
                        let on = other == Seen::On;
                        return Err(bad(if on { "no_helper" } else { "no_answer" }, "").into());
                    }
                }
            }
            match self.next(&mut p).await {
                Err(e) if e.code == "too_long" => return Err(bad("busy", doing).into()),
                r => r?,
            }
        }
        match self.w.rest().await {
            Ok(()) => {
                // The run ends when the PS4 rests, so that nothing else starts on it before.
                if self.asleep().await? {
                    return Ok(good("resting", ""));
                }
                // It took the order and stayed on: it still answers.
                let mins = FALLS_ASLEEP.as_secs() / 60;
                Err(bad(
                    "no_rest",
                    format!("its helper still answers after {mins} minutes"),
                )
                .into())
            }
            Err(no) => Err(bad("no_rest", no.text.clone()).because(&no).into()),
        }
    }
}

/// How a set of queue items ended: a count, or the first that failed.
fn say_ends(ends: &[Row]) -> Result<StepResult, Ended> {
    let done = ends.iter().filter(|e| e.status == "done").count();
    match ends.iter().find(|e| e.status != "done") {
        None => Ok(good("installed", done.to_string())),
        Some(b) => {
            let why = [&b.error, &b.status].into_iter().find(|s| !s.is_empty());
            Err(bad(
                "some_failed",
                format!(
                    "{done}/{}: {}: {}",
                    ends.len(),
                    b.label,
                    why.map_or("", |s| s)
                ),
            )
            .into())
        }
    }
}

/// Runs the steps in order. One that fails is noted and the rest still run (rest mode at the end of
/// a night matters more when an install failed, not less), except after a PS4 that did not wake, or
/// once someone stopped it.
async fn run_steps(job: &mut Job<'_>, steps: &[Step]) -> Vec<StepResult> {
    let mut out = Vec::new();
    for s in steps {
        let mut r = if job.stopped() {
            bad("stopped", "")
        } else {
            job.step(s).await
        };
        r.step = s.name().into();
        let over = r.code == "stopped" || (!r.ok && *s == Step::Wake);
        out.push(r);
        if over {
            break;
        }
    }
    out
}

// ─── The packages of a folder ────────────────────────────────────────────────

/// A .pkg in the folder, as it was looked at.
struct Pkg {
    path: PathBuf,
    /// Its name, size and time: of every part of a split one.
    key: String,
    /// It changed a moment ago, or while it was looked at.
    fresh: bool,
    read: Result<Package, String>,
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A file's size and time (ms), and whether that time is a moment ago.
fn stamp(p: &Path, now: SystemTime) -> Option<(u64, u128, bool)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let at = m.modified().ok();
    let ms = at
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    // Either way round: a NAS's clock may be a little ahead of this one.
    let fresh = at.is_some_and(|t| {
        let apart = now.duration_since(t).unwrap_or_else(|e| e.duration());
        apart < FRESH
    });
    Some((m.len(), ms, fresh))
}

/// The packages right in `folder` (a split one by its first file), each with its files.
fn list_folder(folder: &Path) -> Result<Vec<Vec<PathBuf>>, String> {
    let rd = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut all: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            !name_of(p).starts_with('.')
                && crate::split_pkg::is_package_name(&name_of(p))
                && p.is_file()
        })
        .collect();
    all.sort();
    let sets: Vec<Vec<PathBuf>> = all
        .into_iter()
        .map(|p| match crate::split_pkg::parts_of(&p) {
            Some(parts) => parts.into_iter().map(|(p, _)| p).collect(),
            None => vec![p],
        })
        .collect();
    let tails: HashSet<PathBuf> = sets.iter().flat_map(|s| s[1..].to_vec()).collect();
    Ok(sets
        .into_iter()
        .filter(|s| !tails.contains(&s[0]))
        .collect())
}

/// What of `pkgs` to install on a PS4 that has `games`.
fn choose(pkgs: Vec<Pkg>, games: &[Game]) -> Found {
    let mut out = Found::default();
    let mut take: Vec<(Package, PathBuf, String)> = Vec::new();
    let mut leave = |p: &Path| out.left.push(name_of(p));
    for p in pkgs {
        match p.read {
            Ok(pkg) if !p.fresh && !pkg.incomplete && !pkg.content_type.is_empty() => {
                take.push((pkg, p.path, p.key));
            }
            _ => leave(&p.path),
        }
    }
    let coming: HashSet<String> = take
        .iter()
        .filter(|(p, ..)| p.kind == "game")
        .map(|(p, ..)| p.title_id.clone())
        .collect();
    let mut chosen: Vec<(Package, PathBuf, String)> = Vec::new();
    for (p, path, key) in take {
        match (p.kind.as_str(), status_on_ps4(&p, games)) {
            ("update", "newer") | (_, "not_installed") => chosen.push((p, path, key)),
            // Its game installs first.
            (_, "needs_game") if coming.contains(&p.title_id) => chosen.push((p, path, key)),
            (_, "needs_game") => leave(&path),
            // An update whose version can't be compared.
            ("update", "installed") => leave(&path),
            _ => out.there.push(key),
        }
    }
    // Only the newest update of a game: an older one after it would take it back.
    let newest = |p: &Package, all: &[(Package, PathBuf, String)]| {
        !all.iter().any(|(o, ..)| {
            o.kind == "update"
                && o.title_id == p.title_id
                && cmp_version(&o.version, &p.version) == Some(std::cmp::Ordering::Greater)
        })
    };
    let mut keep: Vec<_> = chosen
        .iter()
        .filter(|(p, ..)| p.kind != "update" || newest(p, &chosen))
        .cloned()
        .collect();
    let rank = |p: &Package| match p.kind.as_str() {
        "game" => 0,
        "update" => 1,
        _ => 2,
    };
    keep.sort_by(|a, b| (rank(&a.0), &a.1).cmp(&(rank(&b.0), &b.1)));
    keep.truncate(FOLDER_MAX);
    out.take = keep.into_iter().map(|(_, path, key)| (path, key)).collect();
    out
}

// ─── The real world ──────────────────────────────────────────────────────────

struct Live<'a> {
    st: &'a AppState,
    task: &'a str,
    addr: &'a str,
}

/// Runs a task's steps on its PS4.
pub(crate) async fn run(
    st: &AppState,
    task: &crate::schedules::Task,
    steps: &[Step],
    stop: &AtomicBool,
) -> Vec<StepResult> {
    let live = Live {
        st,
        task: &task.id,
        addr: task.addr.as_deref().unwrap_or_default(),
    };
    let mut job = Job {
        w: &live,
        label: &task.label,
        stop,
        memory: task.memory.clone(),
    };
    run_steps(&mut job, steps).await
}

impl Live<'_> {
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, No> {
        let (status, reply) = self.st.schedules.call(method, path, body).await;
        if status.is_success() {
            Ok(reply)
        } else {
            Err(No::from_reply(status, &reply))
        }
    }
}

/// What this engine does on the PS4 now, as words for the log.
fn own_work(st: &AppState, addr: &str) -> Vec<&'static str> {
    let mut out = crate::helper_send::running_on(st, addr);
    // Between two items of its line nothing runs for a moment, and the next one starts right after.
    // An upload that waits for its PS4 to answer goes on there too.
    if out.is_empty() && (st.queue.queued_on(addr) || st.transfers.stuck_on(addr)) {
        out.push("queue");
    }
    if st.saves_auto.running_for(addr) || crate::console_backup::running_on(addr) {
        out.push("backup");
    }
    if st.speed_tests.running_on(addr) {
        out.push("speed test");
    }
    if crate::mesh_drive::syncing_on(addr) {
        out.push("sync");
    }
    // A save copy, a restore, a delete: a request still being answered.
    if crate::audit::changing(addr) {
        out.push("other work");
    }
    out
}

/// What stands against rest mode on the PS4 at `addr`, as a code and its detail: someone plays, or
/// something is being done there, by this engine, another device or the PS4 itself. `Err`: it
/// cannot be told, so the PS4 is left on. Automations and Home Assistant (console_look.rs) ask this.
pub(crate) async fn in_use(
    st: &AppState,
    addr: &str,
) -> Result<Option<(&'static str, String)>, String> {
    use ps4upload_ava1::{classify, gen, CALL_TIMEOUT};
    if let Some(friend) = crate::join::friends_playing(addr).into_iter().next() {
        return Ok(Some(("friends_playing", friend)));
    }
    // An open room with nobody in it yet: friends were asked to come.
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    let here = |a: &str| ps4upload_ava1::client::host_of(a).to_ascii_lowercase() == host;
    if crate::join::open_consoles().iter().any(|c| here(c)) {
        return Ok(Some(("busy", "a Play Room is open".into())));
    }
    if st
        .rp
        .get(addr)
        .is_some_and(|s| s.shared.phase() != crate::rp_ws::Phase::Idle)
        || st.rp.running_on(here).is_some()
    {
        return Ok(Some(("remote_play", String::new())));
    }
    let c = st.client.as_ref().ok_or("the engine has no key")?;
    // An open game counts when it is paused too: rest mode keeps it, but whoever plays on the
    // TV right now would see the picture go.
    let r = c
        .call(
            addr,
            gen::METHOD_APP_LIFECYCLE,
            br#"{"op":"running"}"#,
            CALL_TIMEOUT,
        )
        .await
        .map_err(|e| classify(&e).message)?;
    let r: Value = serde_json::from_slice(&r).unwrap_or_default();
    match r["running"].as_bool() {
        Some(true) => {
            let title = r["title_id"].as_str().unwrap_or_default().to_string();
            return Ok(Some(("game_open", title)));
        }
        Some(false) => {}
        None => return Err("the PS4 did not say whether a game is open".into()),
    }
    // The other devices, and this one's own windows.
    let others = crate::mesh_api::others_on(st, addr).await?;
    let (mut plays, mut work) = work_in(&crate::mesh_api::windows_on(addr));
    let mut who = Vec::new();
    for d in &others {
        let (p, w) = work_in(d["items"].as_array().map_or(&[], Vec::as_slice));
        plays |= p;
        if w {
            work = true;
            who.push(d["name"].as_str().unwrap_or("another device").to_string());
        }
    }
    if plays {
        return Ok(Some(("remote_play", String::new())));
    }
    // What the PS4 itself is at (Minion's installs and saves, an extract, a copy).
    let status = c
        .node_status(addr)
        .await
        .map_err(|e| classify(&e).message)?;
    let there = crate::busy_of(&status).ok_or("this helper does not say what it does")?;
    let jobs = c.job_list(addr).await.map_err(|e| classify(&e).message)?;
    let mut doing: Vec<String> = own_work(st, addr).into_iter().map(String::from).collect();
    doing.extend(who);
    if let Some(there) = there.as_object() {
        doing.extend(
            there
                .iter()
                .filter(|(_, v)| !matches!(v, Value::Null | Value::Bool(false)) && **v != 0)
                .map(|(k, _)| format!("{k} on the PS4")),
        );
    }
    if jobs.iter().any(|j| j.state == 0) {
        doing.push("a job on the PS4".into());
    }
    if work && doing.is_empty() {
        doing.push("other work".into());
    }
    Ok((!doing.is_empty()).then(|| ("busy", doing.join(", "))))
}

/// The work among `items` (what a device says it does on a PS4). A line of Activity about an
/// automation is not work of its own: its installs and backups say so themselves.
fn work_in(items: &[Value]) -> (bool, bool) {
    let kinds = || items.iter().filter_map(|i| i["kind"].as_str());
    let plays = |k: &str| k == crate::mesh_api::REMOTE_PLAY;
    (
        kinds().any(plays),
        kinds().any(|k| !plays(k) && !matches!(k, "schedule" | "browsers")),
    )
}

#[async_trait]
impl World for Live<'_> {
    async fn see(&self) -> Seen {
        let host = ps4upload_ava1::client::host_of(self.addr);
        // The PS4's own word first: its helper still answers while it falls asleep.
        let said = tokio::task::spawn_blocking(move || {
            match ps4upload_core::ddp::probe(&host, Duration::from_secs(2)) {
                Ok(s) if s.is_ps4() && s.power() == "standby" => Seen::Rests,
                Ok(s) if s.is_ps4() && s.power() == "awake" => Seen::On,
                Ok(_) => Seen::Silent,
                // Its answer may be lost on the way (Docker, a VPN).
                Err(_) if ps4upload_core::ddp::tcp_look(&host).helper => Seen::On,
                Err(_) => Seen::Silent,
            }
        })
        .await
        .unwrap_or(Seen::Silent);
        if said == Seen::Rests {
            return said;
        }
        if let Some(c) = &self.st.client {
            if c.node_status(self.addr).await.is_ok() {
                return Seen::Helper;
            }
        }
        said
    }

    async fn settled(&self) -> bool {
        let host = ps4upload_ava1::client::host_of(self.addr);
        tokio::task::spawn_blocking(move || !ps4upload_core::ddp::tcp_look(&host).helper)
            .await
            .unwrap_or(true)
    }

    async fn wake(&self) -> Result<(), No> {
        // Signed in, the PS4 stays on; after a plain wake it goes back to rest in a few minutes.
        self.call(
            Method::POST,
            "/api/ps4/power/wake-login",
            Some(json!({ "addr": self.addr })),
        )
        .await
        .map(drop)
    }

    async fn tick(&self) {
        let body = json!({ "addr": self.addr });
        let _ = self
            .call(Method::POST, "/api/ps4/power/tick", Some(body))
            .await;
    }

    async fn in_use(&self) -> Result<Option<(&'static str, String)>, String> {
        in_use(self.st, self.addr).await
    }

    async fn rest(&self) -> Result<(), No> {
        self.call(
            Method::POST,
            "/api/ps4/power",
            Some(json!({ "addr": self.addr, "op": "rest" })),
        )
        .await
        .map(drop)
    }

    async fn packages(&self, folder: &str, known: &BTreeSet<String>) -> Result<Found, Ended> {
        let lost = || bad("folder", "reading the folder stopped");
        let dir = PathBuf::from(folder.trim());
        let looked = tokio::task::spawn_blocking(move || {
            let now = SystemTime::now();
            list_folder(&dir).map(|sets| {
                sets.into_iter()
                    .map(|s| {
                        let stamps: Vec<_> = s.iter().map(|p| stamp(p, now)).collect();
                        (s, stamps)
                    })
                    .collect::<Vec<_>>()
            })
        })
        .await
        .map_err(|_| lost())?
        .map_err(|e| bad("folder", e))?;
        let new: Vec<_> = looked
            .into_iter()
            .map(|(files, stamps)| {
                let key = files
                    .iter()
                    .zip(&stamps)
                    .map(|(p, s)| {
                        let (len, ms, _) = s.unwrap_or_default();
                        format!("{}|{len}|{ms}", name_of(p))
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                (files, stamps, key)
            })
            .filter(|(_, _, key)| !known.contains(key))
            .collect();
        if new.is_empty() {
            return Ok(Found::default());
        }
        // Some programs give a file its old date, or its whole size, before its last byte is in.
        self.sleep(LOOK_AGAIN).await;
        let pkgs = tokio::task::spawn_blocking(move || {
            let now = SystemTime::now();
            new.into_iter()
                .map(|(files, before, key)| {
                    let moved = files.iter().zip(&before).any(|(p, was)| {
                        let is = stamp(p, now);
                        is.is_none_or(|s| s.2) || is.map(|s| (s.0, s.1)) != was.map(|s| (s.0, s.1))
                    });
                    Pkg {
                        fresh: moved || before.iter().any(|s| s.is_none_or(|s| s.2)),
                        read: crate::library::read_package(&files[0]),
                        path: files.into_iter().next().unwrap_or_default(),
                        key,
                    }
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|_| lost())?;
        // What is on the PS4 must be known first: nothing is installed over a game that is there.
        let Some(c) = &self.st.client else {
            return Err(bad("no_answer", "the engine has no key").into());
        };
        match crate::games::installed(self.st, c, self.addr).await {
            Ok(games) => Ok(choose(pkgs, &games)),
            Err(r) => {
                let status = r.status();
                let body = axum::body::to_bytes(r.into_body(), 64 << 10)
                    .await
                    .unwrap_or_default();
                let no = No::from_reply(status, &serde_json::from_slice(&body).unwrap_or_default());
                Err(bad("games_unread", no.text.clone()).because(&no).into())
            }
        }
    }

    async fn queue_install(&self, file: &Path) -> Result<String, No> {
        let body = json!({
            "addr": self.addr,
            "kind": "install",
            "request": { "src": file.to_string_lossy() },
        });
        let r = self.call(Method::POST, "/api/queue", Some(body)).await?;
        r["id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| No::new("internal", "the queue gave no id"))
    }

    async fn queue_resume(&self, id: &str) -> Result<(), No> {
        self.call(Method::POST, &format!("/api/queue/{id}/resume"), None)
            .await
            .map(drop)
    }

    async fn queue_remove(&self, id: &str) {
        let _ = self
            .call(Method::POST, &format!("/api/queue/{id}/remove"), None)
            .await;
    }

    fn queue(&self) -> Vec<Row> {
        let host = ps4upload_ava1::client::host_of(self.addr).to_ascii_lowercase();
        self.st
            .queue
            .items()
            .into_iter()
            .filter(|i| i.console == host)
            .map(|i| Row {
                status: json!(i.status).as_str().unwrap_or_default().to_string(),
                id: i.id,
                label: i.label,
                error: i.error.unwrap_or_default(),
                code: i.code.unwrap_or_default(),
            })
            .collect()
    }

    async fn back_up(&self) -> Saves {
        let auto = &self.st.saves_auto;
        if !auto.spawn_pass(self.st.clone(), self.addr.to_string()) {
            return Saves::Later;
        }
        let began = Moment::now();
        while auto.running_for(self.addr) {
            if began.elapsed() > ONE_WAIT {
                return Saves::Done(bad("too_long", ""));
            }
            tokio::time::sleep(self.st.schedules.poll).await;
        }
        let pass = auto.last_pass(self.addr).unwrap_or_default();
        let (n, waiting) = (pass.backed_up.len(), pass.waiting.len());
        let mut r = match crate::saves_auto::failure(&pass) {
            Some(why) => bad("backup", why),
            None if n == 0 && waiting > 0 => good("saves_wait", waiting.to_string()),
            None => good("backed_up", n.to_string()),
        };
        r.reason = pass.reason;
        if pass.error.is_none() {
            r.figures =
                Some(json!({ "backed_up": n, "unchanged": pass.unchanged, "waiting": waiting }));
        }
        Saves::Done(r)
    }

    async fn scan(&self) -> StepResult {
        let no = |n: No| bad("scan", n.text.clone()).because(&n);
        let body = json!({ "addr": self.addr });
        let mut last = match self
            .call(Method::POST, "/api/ps4/cleanup/scan", Some(body))
            .await
        {
            Ok(v) => v,
            Err(e) => return no(e),
        };
        let Some(id) = last["id"].as_str().map(String::from) else {
            return no(No::new("internal", "the scan has no id"));
        };
        let began = Moment::now();
        while last["state"] == "running" {
            if began.elapsed() > ONE_WAIT {
                return bad("too_long", "");
            }
            tokio::time::sleep(self.st.schedules.poll).await;
            let path = format!("/api/ps4/cleanup/scan/{id}");
            last = match self.call(Method::GET, &path, None).await {
                Ok(v) => v,
                Err(e) => return no(e),
            };
        }
        if last["state"] != "done" {
            let why = last["error"].as_str().unwrap_or("the scan stopped");
            return no(No::new("cancelled", why));
        }
        let items = last["items"].as_array().map_or(0, Vec::len);
        let bytes = last["total_bytes"].as_u64().unwrap_or(0);
        StepResult {
            figures: Some(json!({ "items": items, "bytes": bytes })),
            ..good("scanned", items.to_string())
        }
    }

    fn keep(&self, memory: &Memory) {
        self.st.schedules.remember(self.task, memory);
    }

    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(self.st.schedules.scaled(d)).await;
    }

    fn now(&self) -> Instant {
        // A limit is not over because this computer slept.
        Moment::now().instant()
    }
}

#[cfg(test)]
#[path = "automations_tests.rs"]
mod tests;
