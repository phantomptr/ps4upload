//! The engine's own queue: `GET/POST /api/queue`, `GET /api/queue/{id}`,
//! `POST /api/queue/{id}/pause|resume|remove|move`.
//!
//! One line per PS4, kept in `<data dir>/engine-queue.json` and shared by every client of this
//! engine (the app, the web UI, an AI assistant). An item is an upload (`/api/transfers`), an
//! archive extracted on the way (`/api/transfers/archive`) or an install
//! (`/api/ps4/install/stream` for a package on this computer, on a saved network source or behind
//! an http(s) link; `/api/ps4/install` for one on the PS4), called in-process the same way a
//! client calls them, so there is one way to move bytes.
//!
//! An archive's password stays in memory: it is not written to disk or shown. An archive item
//! that needs one after a restart comes back `interrupted` (`code` `secret_not_kept`).
//!
//! Rules a client can rely on:
//! - In order, one at a time per PS4; different PS4s run side by side.
//! - The queue waits while an upload this engine was given directly runs on that PS4, and while
//!   the PS4's helper does not answer, so a PS4 that is off holds its line instead of failing
//!   every item in it. Nothing here sends the helper or wakes a PS4.
//! - An item that was running when the engine stopped comes back `interrupted`, never restarted:
//!   `resume` is the only way it runs again. An upload resumes from what the PS4 already holds
//!   (it keeps its upload job's id); an install starts again. An install the PS4 already had in
//!   hand is only followed again: it goes on there by itself.
//! - A failed item is not retried by itself, but for an upload whose PS4 stopped answering: it
//!   goes back to the head of the line, which waits for the PS4 (three times with nothing new
//!   landing, then it has failed). An install of a package the PS4 already has ends
//!   `failed` with `code` `already_installed` and its `title_id`; `resume` with
//!   `{"reinstall": true}` uninstalls that title first, then installs again.
//! - When a game does not install, its updates and add-ons that wait behind it are `paused` with
//!   `code` `game_not_installed` instead of failing one after another. They go back in line by
//!   themselves once the game is installed; `resume` installs one anyway.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::AppState;

pub const FILE: &str = "engine-queue.json";
/// Waiting items one PS4 may have.
const MAX_WAITING: usize = 1000;
/// Finished items kept per PS4; the oldest go first.
const MAX_FINISHED: usize = 200;
const MAX_LABEL_CHARS: usize = 200;
const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// Install status calls that may fail in a row before the install counts as lost.
const MAX_POLL_FAILURES: u32 = 15;
/// The PS4's code for "this package is already installed".
pub(crate) const ALREADY_CODE: &str = "0x80990088";
/// The PS4's code for "a download of this package is on my list already", whether the game is
/// there or not: uninstalling the game would not help.
pub(crate) const ON_THE_LIST_CODE: &str = "0x80990015";

/// Why an update or add-on waits, paused: the game it is for did not install.
pub(crate) const GAME_NOT_INSTALLED: &str = "game_not_installed";

/// What an item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A file or folder on this computer to a PS4 folder: `{src, dest}`.
    Upload,
    /// A package: `{src}` on this computer, on a saved source (`remote://...`), installed on
    /// another PS4 (`ps4://...`) or an http(s) link (Stream & install), or `{path}` on the PS4.
    Install,
    /// A `.zip`, `.7z`, `.rar` or tar on this computer extracted into a PS4 folder on the way:
    /// `{archive, dest, password?, excludes?, left_out?}` (`excludes`: the patterns of files to
    /// leave out; `left_out`: what the archive check said they leave out, kept to show).
    Archive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Waits for its turn.
    Queued,
    Running,
    /// Skipped until resumed. It keeps its place.
    Paused,
    Done,
    Failed,
    /// Someone stopped it: not a failure.
    Cancelled,
    /// Was running when the engine stopped, or its upload can no longer be found.
    Interrupted,
}

impl Status {
    fn waiting(self) -> bool {
        matches!(self, Status::Queued | Status::Paused)
    }

    /// It runs or waits for its turn.
    pub(crate) fn active(self) -> bool {
        !self.finished()
    }

    /// It waits, or `resume` runs it again.
    fn can_run(self) -> bool {
        !matches!(self, Status::Running | Status::Done)
    }

    fn finished(self) -> bool {
        !self.waiting() && self != Status::Running
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    /// Stop the running upload and keep the item, paused.
    Pause,
    /// Stop the running upload and drop the item.
    Remove,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    /// The PS4's host, lower case: what groups the line.
    pub console: String,
    /// The PS4's address as given.
    pub addr: String,
    pub kind: Kind,
    pub label: String,
    pub status: Status,
    /// The route's body, without the PS4.
    pub request: Value,
    pub added_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
    /// What the current or last run is: `uploading`, `uninstalling`, `waiting` (another device
    /// installs on that PS4), `starting`, `installing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The upload's transfer id (`/api/transfers`) or the install's task on the PS4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// Runs started, this one included.
    #[serde(default)]
    pub runs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Why it ended as it did: a route's reason token, `already_installed`, `install_failed`,
    /// `install_lost`, `cancelled`, `interrupted`, `upload_lost`, `uninstall_failed`; `changed_while_sent`
    /// on an upload that is done. Or why it is paused: `game_not_installed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The PS4's own code, when it refused or failed an install (`0x80990039`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ps4_code: Option<String>,
    /// An install's title, once known (from the package or the PS4's refusal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    /// Uninstall this title before installing (asked by `resume` with `reinstall`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall_first: Option<String>,
    /// An install's start answer: `content_id`, `title_id`, `type`, `size`, `patch`, and `parts`
    /// (how many files on the PS4 make this package) when there is more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Value>,
    /// The latest figures: an upload's bytes and files, an install's `transferred`, `length`,
    /// `rest_sec`, `preparing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Value>,
    /// The archive has a password, which only the engine's memory holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_password: bool,
    #[serde(skip)]
    password: Option<String>,
    /// The PS4 has this install in hand (`job`) from before the engine started again: it is
    /// followed, never started.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    attach: bool,
    /// The name whoever added it knows it by (a list of links, archive_links): an engine that
    /// stopped before the item's id was written down there finds the item again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(skip)]
    intent: Option<Intent>,
    /// How often its upload went back on the line because its PS4 stopped answering, and the
    /// bytes the PS4 held the last time.
    #[serde(skip)]
    came_back: (u8, u64),
}

impl Item {
    /// A new item, waiting for its turn.
    fn new(addr: String, console: String, kind: Kind, label: &str, request: Value) -> Item {
        Item {
            id: String::new(),
            console,
            addr,
            kind,
            label: label.chars().take(MAX_LABEL_CHARS).collect(),
            status: Status::Queued,
            request,
            added_at_ms: now_ms(),
            started_at_ms: None,
            finished_at_ms: None,
            phase: None,
            job: None,
            runs: 0,
            error: None,
            code: None,
            ps4_code: None,
            title_id: None,
            uninstall_first: None,
            info: None,
            progress: None,
            needs_password: false,
            password: None,
            attach: false,
            tag: None,
            intent: None,
            came_back: (0, 0),
        }
    }

    /// The PS4's install of an earlier run is not this run's. One the PS4 has in hand (`attach`)
    /// is, and an upload goes on with the transfer it had.
    fn forget_install(&mut self) {
        if self.kind == Kind::Install && !self.attach {
            self.job = None;
            self.phase = None;
        }
    }

    /// Whether an upload that ended with `code` waits for its PS4 to answer again.
    fn comes_back(&mut self, code: Option<&str>) -> bool {
        if self.kind == Kind::Install || !code.is_some_and(crate::transfers::went_away) {
            return false;
        }
        let had = self
            .progress
            .as_ref()
            .and_then(|p| p["bytes_done"].as_u64())
            .unwrap_or(0);
        if had > self.came_back.1 {
            self.came_back = (0, had);
        }
        // One that never sent a byte is for the person.
        if had == 0 || self.came_back.0 >= 3 {
            return false;
        }
        self.came_back.0 += 1;
        true
    }
}

/// Why a PS4's next item has not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingFor {
    /// An upload this engine was given directly runs on the PS4.
    OtherWork,
    /// The PS4's helper does not answer.
    Console,
    /// A short pause between items.
    Settle,
}

#[derive(Default)]
struct Book {
    items: Vec<Item>,
    waiting_for: HashMap<String, WaitingFor>,
    /// PS4s with a driver task.
    drivers: HashSet<String>,
    /// When a PS4's last item ended.
    /// And whether the next install may start at once ([`next_at_once`]).
    last_ended: HashMap<String, (Instant, bool)>,
    /// Numbers the saves, so an older one never lands after a newer one.
    generation: u64,
    /// What the file held that this engine cannot read: written back as it was, for the one that
    /// can.
    not_read: Vec<Value>,
}

impl Book {
    fn find(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    fn running_on(&self, console: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.console == console && i.status == Status::Running)
    }

    fn next_on(&self, console: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.console == console && i.status == Status::Queued)
    }

    fn position(&self, item: &Item) -> Option<usize> {
        item.status.waiting().then(|| {
            self.items
                .iter()
                .take_while(|o| o.id != item.id)
                .filter(|o| o.console == item.console && o.status.waiting())
                .count()
        })
    }

    fn view(&self, item: &Item) -> Value {
        let mut v = json!(item);
        if let Some(p) = self.position(item) {
            v["position"] = json!(p);
        }
        v
    }

    /// The item at `at` moves to `position` among the waiting items of its PS4.
    fn place(&mut self, at: usize, position: usize) {
        let item = self.items.remove(at);
        let mut seen = 0;
        let mut to = None;
        for (index, o) in self.items.iter().enumerate() {
            if o.console == item.console && o.status.waiting() {
                if seen == position {
                    to = Some(index);
                    break;
                }
                seen += 1;
            }
        }
        match to {
            Some(index) => self.items.insert(index, item),
            None => {
                // After the PS4's last waiting item.
                let last = self
                    .items
                    .iter()
                    .rposition(|o| o.console == item.console && o.status.waiting());
                match last {
                    Some(l) => self.items.insert(l + 1, item),
                    None => self.items.push(item),
                }
            }
        }
    }

    /// `title` is installed: its updates and add-ons that waited for it are in line again.
    fn release(&mut self, console: &str, title: &str) {
        for i in &mut self.items {
            if i.console == console
                && i.status == Status::Paused
                && i.code.as_deref() == Some(GAME_NOT_INSTALLED)
                && i.title_id.as_deref() == Some(title)
            {
                i.status = Status::Queued;
                i.code = None;
                i.error = None;
            }
        }
    }

    /// The oldest finished items of a PS4 go past the limit.
    fn prune(&mut self, console: &str) {
        let finished = self
            .items
            .iter()
            .filter(|i| i.console == console && i.status.finished())
            .count();
        let mut over = finished.saturating_sub(MAX_FINISHED);
        self.items.retain(|i| {
            if over > 0 && i.console == console && i.status.finished() {
                over -= 1;
                return false;
            }
            true
        });
    }

    fn console_view(&self, console: &str) -> Value {
        let running = self.running_on(console).map(|i| i.id.clone());
        let waiting = self
            .items
            .iter()
            .filter(|i| i.console == console && i.status == Status::Queued)
            .count();
        let state = if running.is_some() {
            "running"
        } else if waiting == 0 {
            "idle"
        } else {
            "waiting"
        };
        json!({
            "console": console,
            "state": state,
            "running_item": running,
            "queued": waiting,
            "waiting_for": if state == "waiting" { self.waiting_for.get(console).copied() } else { None },
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    items: Vec<Value>,
}

/// How long the queue waits between looks and between items.
#[derive(Clone, Copy)]
pub struct Timing {
    pub tick: Duration,
    pub settle: Duration,
    /// Between two looks at an install's status.
    pub install_poll: Duration,
    /// How long a PS4 that went away in the middle of an uninstall is waited for.
    pub back: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            tick: Duration::from_secs(1),
            settle: Duration::from_secs(2),
            install_poll: Duration::from_secs(2),
            back: Duration::from_secs(180),
        }
    }
}

/// Whether a PS4's helper answers.
pub type Probe = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;

/// Whether something answers on the PS4's helper port (a connection opens), within 2 s.
pub(crate) async fn helper_answers(addr: String) -> bool {
    let host = ps4upload_ava1::client::host_of(&addr);
    // Away, through Tailscale: the router says so only of a console it has online.
    if crate::tailnet_api::away(&host).await {
        return true;
    }
    let target = if host.contains(':') {
        format!("[{host}]:{}", ps4upload_core::HELPER_PORT)
    } else {
        format!("{host}:{}", ps4upload_core::HELPER_PORT)
    };
    matches!(
        tokio::time::timeout(PROBE_TIMEOUT, tokio::net::TcpStream::connect(target)).await,
        Ok(Ok(_))
    )
}

/// The queue. Lives in [`AppState`]; its items call the engine's API.
pub struct Queue {
    path: Option<PathBuf>,
    book: Mutex<Book>,
    api: OnceLock<Router>,
    transfers: OnceLock<Arc<crate::transfers::Transfers>>,
    probe: Probe,
    timing: Timing,
    written: Mutex<u64>,
    /// Installs stopped on a PS4 (its host, the install's number): nothing more comes of them.
    stopped: Mutex<HashSet<(String, i64)>>,
    /// The last status of installs that failed. A failed one is taken off the PS4's list, which then
    /// no longer knows it: whoever asks after that still hears why it failed.
    failed: Mutex<HashMap<(String, i64), Value>>,
    next: std::sync::atomic::AtomicU64,
}

fn install_key(addr: &str, task: i64) -> (String, i64) {
    let host = ps4upload_ava1::client::host_of(addr);
    (host.to_ascii_lowercase(), task)
}

fn now_ms() -> u64 {
    crate::logs::now_ms()
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The items of the file, and those this engine cannot read (a newer one wrote them).
fn read_stored(path: &std::path::Path) -> (Vec<Item>, Vec<Value>) {
    let (mut items, mut not_read) = (Vec::new(), Vec::new());
    let stored = crate::settings_store::read_kept_or_aside::<Stored>(path);
    for v in stored.map(|s| s.items).unwrap_or_default() {
        match Item::deserialize(&v) {
            Ok(i) => items.push(i),
            Err(e) => {
                ps4upload_core::clog!(
                    Warn,
                    "queue",
                    "left an item this engine cannot read in the file: {e}"
                );
                not_read.push(v);
            }
        }
    }
    (items, not_read)
}

/// What a restart means for what was on the list. True when anything changed.
fn after_restart(book: &mut Book) -> bool {
    let mut changed = false;
    for i in &mut book.items {
        // Transfer ids start again with each engine: an old one would name someone else's upload.
        if i.kind != Kind::Install && i.job.take().is_some() {
            changed = true;
        }
        let in_hand =
            i.kind == Kind::Install && i.job.is_some() && i.phase.as_deref() == Some("installing");
        if i.status == Status::Running && in_hand {
            i.status = Status::Queued;
            i.attach = true;
            changed = true;
        } else if i.status == Status::Running {
            i.status = Status::Interrupted;
            i.code = Some("interrupted".into());
            i.error = Some(if i.kind == Kind::Install {
                "The engine stopped during this install, and the PS4 may have gone on with it. \
                 Check the PS4 first: resume runs the install again."
                    .into()
            } else {
                "The engine stopped during this upload. Resume goes on from what the PS4 already \
                 holds."
                    .into()
            });
            i.finished_at_ms = Some(now_ms());
            changed = true;
        } else if i.status.waiting() && i.needs_password {
            i.status = Status::Interrupted;
            i.code = Some("secret_not_kept".into());
            i.error = Some(
                "The engine stopped, and this archive's password is not kept on disk. Add it \
                 again."
                    .into(),
            );
            i.finished_at_ms = Some(now_ms());
            changed = true;
        }
    }
    changed
}

impl Default for Queue {
    fn default() -> Self {
        Queue::build(
            None,
            Arc::new(|a| Box::pin(helper_answers(a))),
            Timing::default(),
        )
    }
}

impl Queue {
    pub fn build(path: Option<PathBuf>, probe: Probe, timing: Timing) -> Queue {
        let mut book = Book::default();
        if let Some(p) = &path {
            (book.items, book.not_read) = read_stored(p);
        }
        let changed = after_restart(&mut book);
        let q = Queue {
            path,
            book: Mutex::new(book),
            api: OnceLock::new(),
            transfers: OnceLock::new(),
            probe,
            timing,
            written: Mutex::new(0),
            stopped: Mutex::default(),
            failed: Mutex::default(),
            next: std::sync::atomic::AtomicU64::new(0),
        };
        if changed {
            q.save_now();
        }
        q
    }

    fn stopped(&self) -> MutexGuard<'_, HashSet<(String, i64)>> {
        self.stopped.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The install `task` on `addr` was stopped: whoever follows it lets go of it.
    pub fn install_stopped(&self, addr: &str, task: i64) {
        self.stopped().insert(install_key(addr, task));
    }

    /// An install `task` began on `addr` (a PS4 hands numbers out again).
    pub fn install_began(&self, addr: &str, task: i64) {
        self.stopped().remove(&install_key(addr, task));
        self.failed().remove(&install_key(addr, task));
    }

    fn failed(&self) -> MutexGuard<'_, HashMap<(String, i64), Value>> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The install `task` on `addr` failed with `status`: kept before the PS4 forgets it.
    pub fn install_failed(&self, addr: &str, task: i64, status: &Value) {
        self.failed()
            .insert(install_key(addr, task), status.clone());
    }

    /// The status the install `task` on `addr` failed with.
    pub fn install_failure(&self, addr: &str, task: i64) -> Option<Value> {
        self.failed().get(&install_key(addr, task)).cloned()
    }

    pub fn install_was_stopped(&self, addr: &str, task: i64) -> bool {
        self.stopped().contains(&install_key(addr, task))
    }

    /// For tests: in memory, every PS4 answers, short waits.
    #[cfg(test)]
    pub fn quick() -> Queue {
        Queue::build(
            None,
            Arc::new(|_| Box::pin(async { true })),
            Timing {
                tick: Duration::from_millis(20),
                settle: Duration::ZERO,
                install_poll: Duration::from_millis(20),
                back: Duration::from_millis(400),
            },
        )
    }

    /// The queue of the running engine: its file in the data folder.
    pub fn from_data_dir(dir: Option<&std::path::Path>) -> Queue {
        Queue::build(
            dir.map(|d| d.join(FILE)),
            Arc::new(|a| Box::pin(helper_answers(a))),
            Timing::default(),
        )
    }

    /// Gives the queue the engine's API (what items call) and starts what was waiting. Only the
    /// first call counts.
    pub fn attach(self: &Arc<Self>, api: Router, transfers: Arc<crate::transfers::Transfers>) {
        let _ = self.transfers.set(transfers);
        if self.api.set(api).is_err() {
            return;
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            let consoles: HashSet<String> = self
                .book()
                .items
                .iter()
                .filter(|i| i.status == Status::Queued)
                .map(|i| i.console.clone())
                .collect();
            for c in consoles {
                self.kick(&c);
            }
        }
    }

    /// Puts `item` on its PS4's line, at `position` among the waiting ones or at the end: how the
    /// API shows it, or why not.
    async fn put(
        self: &Arc<Self>,
        mut item: Item,
        position: Option<usize>,
    ) -> Result<Value, String> {
        let n = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        item.id = format!("q{}-{n}", now_ms());
        let (id, kind, console) = (item.id.clone(), item.kind, item.console.clone());
        let view = {
            let mut book = self.book();
            let waiting = book
                .items
                .iter()
                .filter(|i| i.console == console && i.status.waiting())
                .count();
            if waiting >= MAX_WAITING {
                return Err(format!("this PS4 already has {MAX_WAITING} items waiting"));
            }
            book.items.push(item);
            if let Some(p) = position {
                let at = book.items.len() - 1;
                book.place(at, p);
            }
            let at = book.find(&id).unwrap_or(0);
            book.view(&book.items[at])
        };
        ps4upload_core::clog!(Info, "queue", "{console}: {id} added ({kind:?})");
        self.save().await;
        self.kick(&console);
        Ok(view)
    }

    /// Puts the install of the package at `src` on this computer on the line of the PS4 at `addr`,
    /// as `tag`: the item's id. One that is there under that tag already stays the only one.
    pub(crate) async fn install_as(
        self: &Arc<Self>,
        addr: &str,
        src: &str,
        tag: &str,
    ) -> Result<String, String> {
        if let Some(there) = self.tagged(tag) {
            return Ok(there);
        }
        let (request, label) = check_request(Kind::Install, json!({ "src": src }))?;
        let console = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        let mut item = Item::new(addr.to_string(), console, Kind::Install, &label, request);
        item.tag = Some(tag.to_string());
        let view = self.put(item, None).await?;
        Ok(view["id"].as_str().unwrap_or_default().to_string())
    }

    /// The item that was added as `tag`.
    pub(crate) fn tagged(&self, tag: &str) -> Option<String> {
        let book = self.book();
        let found = book.items.iter().find(|i| i.tag.as_deref() == Some(tag));
        found.map(|i| i.id.clone())
    }

    pub(crate) fn item(&self, id: &str) -> Option<Item> {
        let book = self.book();
        book.find(id).map(|at| book.items[at].clone())
    }

    /// Takes an item off the line unless it runs. True when it is not there any more.
    pub(crate) async fn take_off(self: &Arc<Self>, id: &str) -> bool {
        {
            let mut book = self.book();
            let Some(at) = book.find(id) else { return true };
            if book.items[at].status == Status::Running {
                return false;
            }
            book.items.remove(at);
        }
        self.save().await;
        true
    }

    /// Whether the helper of the PS4 at `addr` answers, and the PS4 is not on its way to rest.
    pub(crate) async fn console_there(&self, addr: &str) -> bool {
        (self.probe)(addr.to_string()).await && !crate::falls_asleep::resting(addr).await
    }

    /// Whether a queue item runs on this PS4 now.
    pub fn running_on(&self, addr: &str) -> bool {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        self.book().running_on(&key).is_some()
    }

    /// Whether an item waits its turn in this PS4's line, and starts by itself. (A paused one
    /// does not.)
    pub(crate) fn queued_on(&self, addr: &str) -> bool {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        self.book().next_on(&key).is_some()
    }

    /// Whether an upload runs or waits its turn in this PS4's line.
    pub fn uploads_on(&self, addr: &str) -> bool {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        self.book().items.iter().any(|i| {
            i.console == key
                && i.kind != Kind::Install
                && matches!(i.status, Status::Queued | Status::Running)
        })
    }

    /// The PS4s an install of a line runs on or is going to by itself. (A paused, failed or stopped
    /// one is not.)
    pub(crate) fn installs_ahead(&self) -> Vec<String> {
        let book = self.book();
        let ahead = book.items.iter().filter(|i| {
            i.kind == Kind::Install && matches!(i.status, Status::Queued | Status::Running)
        });
        ahead
            .map(|i| ps4upload_ava1::client::host_of(&i.addr))
            .collect()
    }

    /// Whether an item waits in this PS4's line, and whether one runs.
    pub(crate) fn line_on(&self, addr: &str) -> (bool, bool) {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        let book = self.book();
        let waits = book
            .items
            .iter()
            .any(|i| i.console == key && i.status.waiting());
        (waits, book.running_on(&key).is_some())
    }

    /// Whether anything of this PS4 waits or can be resumed.
    pub(crate) fn has_unfinished(&self, addr: &str) -> bool {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        self.book()
            .items
            .iter()
            .any(|i| i.console == key && i.status.can_run())
    }

    /// The PS4 at `from` is at `to` now: what waits in its line waits there, and what stopped or
    /// failed is resumed there (console_move.rs). An upload goes on from what the PS4 holds: its
    /// job's id is in its request.
    pub(crate) fn move_console(self: &Arc<Self>, from: &str, to: &str) {
        let key = |a: &str| ps4upload_ava1::client::host_of(a).to_ascii_lowercase();
        let (was, now) = (key(from), key(to));
        let mut left = Vec::new();
        for i in self
            .book()
            .items
            .iter_mut()
            .filter(|i| i.console == was && i.status.can_run())
        {
            i.console = now.clone();
            i.addr = to.to_string();
            if i.kind != Kind::Install {
                left.extend(i.job.take());
            }
        }
        // Games copied from that PS4 to another are read at its new address.
        for i in self.book().items.iter_mut().filter(|i| i.status.can_run()) {
            let named = i.request["src"]
                .as_str()
                .and_then(crate::console_source::parse)
                .filter(|p| key(&p.addr) == was);
            if let Some(p) = named {
                i.request["src"] = json!(crate::console_source::link(to, &p.path));
            }
        }
        // A paused item's transfer would go on at the old address.
        if let Some(t) = self.transfers.get() {
            for id in &left {
                t.cancel(id);
            }
        }
        self.save_now();
        self.kick(&now);
    }

    /// The PS4s whose helper does not answer while an upload is next in their line.
    pub fn waits_for(&self) -> Vec<String> {
        let book = self.book();
        book.waiting_for
            .iter()
            .filter(|(_, why)| **why == WaitingFor::Console)
            .filter_map(|(console, _)| book.next_on(console))
            .filter(|i| i.kind != Kind::Install)
            .map(|i| ps4upload_ava1::client::host_of(&i.addr))
            .collect()
    }

    /// Whether the line of the PS4 at `addr` waits for its helper to answer.
    pub(crate) fn waits_for_console(&self, addr: &str) -> bool {
        let key = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        self.book().waiting_for.get(&key) == Some(&WaitingFor::Console)
    }

    /// Every item, in order (the event feed's watcher reads it).
    pub fn items(&self) -> Vec<Item> {
        self.book().items.clone()
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(&self) -> Option<(u64, Vec<u8>)> {
        self.path.as_ref()?;
        let mut book = self.book();
        book.generation += 1;
        let items = book.items.iter().map(|i| json!(i));
        let items = items.chain(book.not_read.iter().cloned()).collect();
        let bytes = serde_json::to_vec_pretty(&Stored { version: 1, items }).ok()?;
        Some((book.generation, bytes))
    }

    fn write_snapshot(&self, generation: u64, bytes: &[u8]) {
        let Some(path) = &self.path else { return };
        let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
        if *written >= generation {
            return;
        }
        match write_atomic(path, bytes) {
            Ok(()) => *written = generation,
            Err(e) => ps4upload_core::clog!(
                Warn,
                "queue",
                "cannot save the queue to {}: {e}",
                path.display()
            ),
        }
    }

    fn save_now(&self) {
        if let Some((g, b)) = self.snapshot() {
            self.write_snapshot(g, &b);
        }
    }

    async fn save(self: &Arc<Self>) {
        let Some((g, b)) = self.snapshot() else {
            return;
        };
        let me = self.clone();
        let _ = tokio::task::spawn_blocking(move || me.write_snapshot(g, &b)).await;
    }

    /// Makes sure a PS4's line is being worked on.
    fn kick(self: &Arc<Self>, console: &str) {
        if !self.book().drivers.insert(console.to_string()) {
            return;
        }
        let me = self.clone();
        let console = console.to_string();
        tokio::spawn(async move {
            let mut ending = DriverEnd {
                queue: me.clone(),
                console: console.clone(),
                finished: false,
            };
            me.drive(&console).await;
            ending.finished = true;
        });
    }

    async fn drive(self: &Arc<Self>, console: &str) {
        loop {
            match self.next_step(console).await {
                Step::Stop => return,
                Step::Wait(why) => {
                    {
                        let mut book = self.book();
                        match why {
                            Some(w) => book.waiting_for.insert(console.to_string(), w),
                            None => book.waiting_for.remove(console),
                        };
                    }
                    tokio::time::sleep(self.timing.tick).await;
                }
                Step::Run(id) => {
                    self.book().waiting_for.remove(console);
                    self.save().await;
                    self.run_item(&id).await;
                }
            }
        }
    }

    async fn next_step(self: &Arc<Self>, console: &str) -> Step {
        let (head, addr) = {
            let mut book = self.book();
            let Some((head, kind)) = book
                .next_on(console)
                .map(|i| ((i.id.clone(), i.addr.clone()), i.kind))
            else {
                // Under the lock: an item added from now on starts a new driver.
                book.drivers.remove(console);
                book.waiting_for.remove(console);
                return Step::Stop;
            };
            let settled = book.last_ended.get(console).is_none_or(|(t, at_once)| {
                (*at_once && kind == Kind::Install) || t.elapsed() >= self.timing.settle
            });
            if !settled {
                return Step::Wait(Some(WaitingFor::Settle));
            }
            head
        };
        if self.transfers.get().is_some_and(|t| t.busy_on(&addr)) {
            return Step::Wait(Some(WaitingFor::OtherWork));
        }
        if !(self.probe)(addr.clone()).await || crate::falls_asleep::resting(&addr).await {
            return Step::Wait(Some(WaitingFor::Console));
        }
        let mut book = self.book();
        // The probe took a moment: the line may have changed.
        if book.next_on(console).map(|i| i.id.as_str()) != Some(head.as_str()) {
            return Step::Wait(None);
        }
        let Some(at) = book.find(&head) else {
            return Step::Wait(None);
        };
        let i = &mut book.items[at];
        i.status = Status::Running;
        i.started_at_ms = Some(now_ms());
        i.finished_at_ms = None;
        i.error = None;
        i.code = None;
        i.ps4_code = None;
        i.runs += 1;
        // The next thing written to disk says that it runs. With an earlier run's install still
        // named there, an engine that stops now would follow that one after its restart.
        i.forget_install();
        Step::Run(head)
    }

    async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> (StatusCode, Value) {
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
            .header(crate::audit::VIA_HEADER, "queue");
        let req_body = match body {
            Some(j) => {
                b = b.header(header::CONTENT_TYPE, "application/json");
                Body::from(j.to_string())
            }
            None => Body::empty(),
        };
        let Ok(req) = b.body(req_body) else {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "the request could not be made" }),
            );
        };
        let resp = match api.clone().oneshot(req).await {
            Ok(r) => r,
            Err(never) => match never {},
        };
        let status = resp.status();
        let bytes: Bytes = to_bytes(resp.into_body(), MAX_REPLY_BYTES)
            .await
            .unwrap_or_default();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn set(&self, id: &str, f: impl FnOnce(&mut Item)) {
        let mut book = self.book();
        if let Some(at) = book.find(id) {
            f(&mut book.items[at]);
        }
    }

    fn intent_of(&self, id: &str) -> Option<Intent> {
        let book = self.book();
        book.find(id).and_then(|at| book.items[at].intent)
    }

    /// Ends an item. One someone asked to remove goes away instead.
    async fn finish(self: &Arc<Self>, id: &str, end: End) {
        // Settings › Uploads: off, an upload whose PS4 went away waits for Retry.
        let auto_resume = self
            .transfers
            .get()
            .is_none_or(|t| t.settings().auto_resume);
        let console = {
            let mut book = self.book();
            let Some(at) = book.find(id) else { return };
            let intent = book.items[at].intent.take();
            let console = book.items[at].console.clone();
            let at_once = end.status == Status::Done && next_at_once(&book.items[at]);
            let installed = (end.status == Status::Done)
                .then(|| installed_game(&book.items[at]))
                .flatten();
            book.last_ended
                .insert(console.clone(), (Instant::now(), at_once));
            if intent == Some(Intent::Remove) {
                book.items.remove(at);
            } else {
                let i = &mut book.items[at];
                i.status = if end.status == Status::Cancelled && intent == Some(Intent::Pause) {
                    Status::Paused
                } else if end.status == Status::Failed
                    && intent.is_none()
                    && auto_resume
                    && i.comes_back(end.code.as_deref())
                {
                    Status::Queued
                } else {
                    end.status
                };
                i.finished_at_ms = (i.status != Status::Queued).then(now_ms);
                i.error = end.error;
                i.code = end.code;
                if end.ps4_code.is_some() {
                    i.ps4_code = end.ps4_code;
                }
                if end.title_id.is_some() {
                    i.title_id = end.title_id;
                }
            }
            if let Some(title) = installed {
                book.release(&console, &title);
            }
            book.prune(&console);
            console
        };
        ps4upload_core::clog!(Info, "queue", "{console}: item {id} ended");
        self.save().await;
    }

    async fn run_item(self: &Arc<Self>, id: &str) {
        let start = {
            let book = self.book();
            book.find(id).map(|at| book.items[at].clone())
        };
        let Some(item) = start else { return };
        let end = match item.kind {
            Kind::Upload | Kind::Archive => self.run_upload(&item).await,
            Kind::Install => self.run_install(&item).await,
        };
        if item.kind == Kind::Install
            && matches!(end.status, Status::Failed | Status::Cancelled)
            && end.code.as_deref() != Some("already_installed")
        {
            self.hold_for_game(&item, end.title_id.clone()).await;
        }
        self.finish(id, end).await;
    }

    async fn run_upload(self: &Arc<Self>, item: &Item) -> End {
        self.set(&item.id, |i| i.phase = Some("uploading".into()));
        // A transfer of an earlier run that is still there goes on; else a new one with the
        // item's own job id, which resumes what the PS4 already holds.
        let earlier = item
            .job
            .as_ref()
            .and_then(|t| self.transfers.get().and_then(|tr| tr.get(t)))
            // Only this item's own upload, whatever its id says.
            .filter(|t| {
                let job = item.request.get("job_id").and_then(Value::as_str);
                ps4upload_ava1::client::host_of(&t.addr).eq_ignore_ascii_case(&item.console)
                    && job.is_none_or(|j| j.trim().eq_ignore_ascii_case(&t.job_id))
            });
        let transfer = match earlier {
            Some(t) if t.state != crate::transfers::State::Done => {
                let press = match t.state {
                    crate::transfers::State::Paused => "resume",
                    crate::transfers::State::Queued | crate::transfers::State::Running => "",
                    _ => "retry",
                };
                if !press.is_empty() {
                    let (status, reply) = self
                        .call(
                            Method::POST,
                            &format!("/api/transfers/{}/{press}", t.id),
                            None,
                        )
                        .await;
                    if !status.is_success() {
                        return End::refused(status, &reply);
                    }
                }
                t.id
            }
            _ => {
                let mut body = item.request.clone();
                body["addr"] = json!(item.addr);
                let route = if item.kind == Kind::Archive {
                    if let Some(pw) = &item.password {
                        body["password"] = json!(pw);
                    }
                    "/api/transfers/archive"
                } else {
                    "/api/transfers"
                };
                let (status, reply) = self.call(Method::POST, route, Some(&body)).await;
                if !status.is_success() {
                    return End::refused(status, &reply);
                }
                let Some(t) = reply.get("id").and_then(Value::as_str) else {
                    return End::failed("the upload started without an id", "no_job_id");
                };
                t.to_string()
            }
        };
        if let Some(t) = self.transfers.get() {
            // This queue keeps it over a restart, and tries it again.
            t.runs_for_the_queue(&transfer);
        }
        self.set(&item.id, |i| i.job = Some(transfer.clone()));
        self.save().await;
        let mut stop_sent = false;
        loop {
            if let Some(intent) = self.intent_of(&item.id) {
                if !stop_sent {
                    let press = if intent == Intent::Pause {
                        "pause"
                    } else {
                        "cancel"
                    };
                    self.call(
                        Method::POST,
                        &format!("/api/transfers/{transfer}/{press}"),
                        None,
                    )
                    .await;
                    stop_sent = true;
                }
            }
            let Some(t) = self.transfers.get().and_then(|tr| tr.get(&transfer)) else {
                return End {
                    status: Status::Interrupted,
                    error: Some(format!("Upload {transfer} can no longer be found.")),
                    code: Some("upload_lost".into()),
                    ..End::default()
                };
            };
            self.set(&item.id, |i| {
                i.progress = Some(json!({
                    "bytes_done": t.bytes_done,
                    "bytes_total": t.bytes_total,
                    "files_done": t.files_done,
                    "files_total": t.files_total,
                    "speed_bps": t.speed_bps,
                    "stalled": t.stalled,
                }));
            });
            use crate::transfers::State as T;
            match t.state {
                T::Done => return upload_done(&t),
                T::Failed => {
                    return End::failed(
                        t.error.as_deref().unwrap_or("the upload failed"),
                        t.reason.unwrap_or("upload_failed"),
                    )
                }
                T::Cancelled => {
                    return End {
                        code: Some("cancelled".into()),
                        ..End::with_status(Status::Cancelled)
                    }
                }
                // Paused for an upload sent now: it goes on by itself, and so does the item.
                T::Paused if t.paused_by == Some(crate::transfers::PausedBy::SendNow) => {}
                // Paused here or on Transfers: the item waits for a resume, the line goes on.
                T::Paused => {
                    if self.intent_of(&item.id) == Some(Intent::Remove) {
                        // A pause raced the remove: stop it for good.
                        self.call(
                            Method::POST,
                            &format!("/api/transfers/{transfer}/cancel"),
                            None,
                        )
                        .await;
                    }
                    return End {
                        code: Some("paused".into()),
                        ..End::with_status(Status::Paused)
                    };
                }
                T::Queued | T::Running => {}
            }
            tokio::time::sleep(self.timing.tick).await;
        }
    }

    /// Whether an install's package is there to install now, and the PS4 can get it.
    async fn can_install(&self, item: &Item) -> Result<(), End> {
        let text = |k: &str| item.request.get(k).and_then(Value::as_str);
        let addr = crate::mcp::encode_component(&item.addr);
        let Some(src) = text("src") else {
            let path = text("path").unwrap_or_default();
            let at = crate::mcp::encode_component(path);
            let route = format!("/api/ps4/fs/stat?addr={addr}&path={at}");
            let (s, reply) = self.call(Method::GET, &route, None).await;
            if !s.is_success() {
                return Err(End::refused(s, &reply));
            }
            let ask = json!({ "addr": item.addr, "path": path });
            return match self
                .call(Method::POST, "/api/ps4/install/check", Some(&ask))
                .await
            {
                (s, _) if s.is_success() => Ok(()),
                (s, reply) => Err(End::refused(s, &reply)),
            };
        };
        if let Err(r) = crate::pkg_host::check_source(src, &item.addr).await {
            let status = r.status();
            let bytes = to_bytes(r.into_body(), MAX_REPLY_BYTES)
                .await
                .unwrap_or_default();
            let reply = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            return Err(End::refused(status, &reply));
        }
        // Every source, links too, comes to the PS4 from this computer.
        let route = format!("/api/ps4/install/reach?addr={addr}");
        match self.call(Method::GET, &route, None).await {
            (s, reply) if !s.is_success() => Err(End::refused(s, &reply)),
            (_, reply) if reply["ok"] == json!(false) => Err(End::failed(
                reply["error"]
                    .as_str()
                    .unwrap_or("the PS4 cannot reach this computer"),
                "console_cannot_reach",
            )),
            _ => Ok(()),
        }
    }

    /// An update of PS4Upload's own apps (Play, Minion): the PS4 takes no whole app over an
    /// installed one, so the old one goes first (its settings are in a folder of their own and
    /// stay).
    async fn play_app_to_replace(&self, item: &Item) -> Option<String> {
        let src = item.request.get("src").and_then(Value::as_str)?;
        let app = crate::play_app_install::bundled_app(src)?;
        let addr = crate::mcp::encode_component(&item.addr);
        let route = format!("{}?addr={addr}", app.installed_route);
        let (status, v) = self.call(Method::GET, &route, None).await;
        (status.is_success() && v["action"] == "update").then(|| app.title_id.to_string())
    }

    /// The uninstall before installing again. When the PS4 went away in the middle of it, nobody knows
    /// whether the game is gone: once it is back its list of games says so. The uninstall is asked
    /// again only of a PS4 that still lists the game; one whose list cannot be read is not asked
    /// blindly. (Saying "could not uninstall" at once was wrong as often as right.)
    async fn uninstall_to_the_end(
        &self,
        item: &Item,
        body: &Value,
    ) -> Result<(StatusCode, Value), End> {
        let mut since: Option<crate::awake::Moment> = None;
        loop {
            let r = self
                .call(Method::POST, "/api/ps4/uninstall", Some(body))
                .await;
            if r.0 != StatusCode::BAD_GATEWAY {
                return Ok(r);
            }
            let since = *since.get_or_insert_with(crate::awake::Moment::now);
            self.set(&item.id, |i| i.phase = Some("waiting".into()));
            loop {
                if self.intent_of(&item.id).is_some() {
                    return Err(End::with_status(Status::Cancelled));
                }
                if since.elapsed() >= self.timing.back {
                    let mut end = End::refused(r.0, &r.1);
                    end.error = Some(format!(
                        "The PS4 went away while the old copy was being uninstalled, so it may be gone already. \
                         Run this again when the PS4 is on: {}",
                        end.error.unwrap_or_default()
                    ));
                    return Err(end);
                }
                tokio::time::sleep(self.timing.install_poll).await;
                if !(self.probe)(item.addr.clone()).await
                    || crate::falls_asleep::resting(&item.addr).await
                {
                    continue;
                }
                match self.is_installed(item, &body["title_id"]).await {
                    Some(true) => break,
                    Some(false) => return Ok((StatusCode::OK, Value::Null)),
                    None => {}
                }
            }
            self.set(&item.id, |i| i.phase = Some("uninstalling".into()));
        }
    }

    /// Whether the PS4 lists `title` among its games. None: its list could not be read.
    async fn is_installed(&self, item: &Item, title: &Value) -> Option<bool> {
        let addr = crate::mcp::encode_component(&item.addr);
        let route = format!("/api/ps4/games?addr={addr}&refresh=1");
        let (status, v) = self.call(Method::GET, &route, None).await;
        let games = v["games"].as_array().filter(|_| status.is_success())?;
        Some(games.iter().any(|g| &g["title_id"] == title))
    }

    async fn run_install(self: &Arc<Self>, item: &Item) -> End {
        if let Some(task) = item.job.clone().filter(|_| item.attach) {
            let end = self.follow_install(item, &task).await;
            // Run again, it starts again.
            self.set(&item.id, |i| i.attach = false);
            return end;
        }
        let first = match item.uninstall_first.clone() {
            Some(t) => Some(t),
            None => self.play_app_to_replace(item).await,
        };
        if let Some(title) = first {
            // What cannot be installed is no reason to lose the game that is there.
            if let Err(mut end) = self.can_install(item).await {
                // (A part's name follows the first ": " of its error.)
                if end.code.as_deref().is_some_and(|c| c.starts_with("part_")) {
                    return end;
                }
                end.error = Some(format!(
                    "Nothing was uninstalled: {}",
                    end.error.unwrap_or_default()
                ));
                return end;
            }
            self.set(&item.id, |i| i.phase = Some("uninstalling".into()));
            let body = json!({ "addr": item.addr, "title_id": title, "what": "game" });
            let (status, reply) = match self.uninstall_to_the_end(item, &body).await {
                Ok(r) => r,
                Err(end) => return end,
            };
            // Already gone is what was wanted.
            if !status.is_success() && reply.get("reason") != Some(&json!("not_found")) {
                let mut end = End::refused(status, &reply);
                end.ps4_code = ps4_code(&reply);
                end.error = Some(format!(
                    "The uninstall before installing again failed: {}",
                    end.error.unwrap_or_default()
                ));
                end.code = Some("uninstall_failed".into());
                return end;
            }
            self.set(&item.id, |i| i.uninstall_first = None);
        }
        self.set(&item.id, |i| {
            i.phase = Some("starting".into());
            i.progress = None;
            i.info = None;
        });
        let (route, field) = if item.request.get("src").is_some() {
            ("/api/ps4/install/stream", "src")
        } else {
            ("/api/ps4/install", "path")
        };
        let mut body = json!({ "addr": item.addr, field: item.request.get(field) });
        if item.request.get("over") == Some(&json!(true)) {
            body["over"] = json!(true);
        }
        let (status, reply) = loop {
            let r = self.call(Method::POST, route, Some(&body)).await;
            // Another device installs there now: wait for it, unless someone stops this one.
            if r.1.get("reason") != Some(&json!(crate::mesh_api::INSTALL_IN_USE)) {
                break r;
            }
            if self.intent_of(&item.id).is_some() {
                return End::with_status(Status::Cancelled);
            }
            self.set(&item.id, |i| {
                i.phase = Some("waiting".into());
                i.progress = Some(json!({
                    "waiting_for": r.1.get("by_name"),
                    "label": r.1.get("label"),
                }));
            });
            tokio::time::sleep(self.timing.install_poll * 2).await;
        };
        self.set(&item.id, |i| {
            i.phase = Some("starting".into());
            i.progress = None;
        });
        if !status.is_success() {
            let code = reply.get("code").and_then(Value::as_str).unwrap_or("");
            let title = reply
                .get("title_id")
                .and_then(Value::as_str)
                .map(String::from);
            let mut end = End::refused(status, &reply);
            end.title_id = title;
            end.ps4_code = ps4_code(&reply);
            if normalize_code(code) == ALREADY_CODE {
                end.code = Some("already_installed".into());
            }
            return end;
        }
        let Some(task) = reply.get("task").and_then(|t| {
            t.as_str()
                .map(String::from)
                .or_else(|| t.as_i64().map(|n| n.to_string()))
        }) else {
            return End::failed("the install started without a task", "no_job_id");
        };
        let info = json!({
            "content_id": reply.get("content_id"),
            "title_id": reply.get("title_id"),
            "type": reply.get("type"),
            "size": reply.get("size"),
            "patch": reply.get("patch"),
            "parts": reply.get("parts"),
        });
        let title = reply
            .get("title_id")
            .and_then(Value::as_str)
            .map(String::from);
        self.set(&item.id, |i| {
            i.phase = Some("installing".into());
            i.job = Some(task.clone());
            i.info = Some(info);
            if title.is_some() {
                i.title_id = title;
            }
        });
        self.save().await;
        self.follow_install(item, &task).await
    }

    /// `failed` did not install. The updates and add-ons of the same game that wait behind it could
    /// not either: they are paused, as long as the PS4 is known not to have the game. (Before
    /// `failed` ends, so none of them starts meanwhile.)
    async fn hold_for_game(&self, failed: &Item, title: Option<String>) {
        let src = |i: &Item| {
            i.request["src"]
                .as_str()
                .filter(|s| !crate::console_source::is_console(s))
                .map(|s| s.trim().to_string())
        };
        let (known, waiting) = {
            let book = self.book();
            let known = book
                .find(&failed.id)
                .and_then(|at| book.items[at].title_id.clone());
            let waiting: Vec<(String, String)> = book
                .items
                .iter()
                .filter(|i| {
                    i.console == failed.console
                        && i.kind == Kind::Install
                        && i.status == Status::Queued
                })
                .filter_map(|i| Some((i.id.clone(), src(i)?)))
                .take(100)
                .collect();
            (title.or(known), waiting)
        };
        if waiting.is_empty() {
            return;
        }
        let check = |paths: Vec<String>| async move {
            let body = json!({ "addr": failed.addr, "paths": paths });
            let (s, v) = self
                .call(Method::POST, "/api/ps4/install/preflight", Some(&body))
                .await;
            let items = v["items"].as_array().cloned().unwrap_or_default();
            if s.is_success() {
                items
            } else {
                Vec::new()
            }
        };
        let title_of = |v: &Value| v["package"]["title_id"].as_str().map(String::from);
        let title = match (known, src(failed)) {
            (Some(t), _) => t,
            (None, Some(s)) => match check(vec![s]).await.first().and_then(title_of) {
                Some(t) => t,
                None => return,
            },
            _ => return,
        };
        let checked = check(waiting.iter().map(|(_, s)| s.clone()).collect()).await;
        let held: Vec<&String> = waiting
            .iter()
            .filter(|(_, src)| {
                checked.iter().any(|v| {
                    v["path"] == json!(src)
                        && title_of(v).as_deref() == Some(title.as_str())
                        && v["checks"].as_array().is_some_and(|c| {
                            c.iter()
                                .any(|c| c["check"] == "base_game" && c["state"] == "warn")
                        })
                })
            })
            .map(|(id, _)| id)
            .collect();
        for id in held {
            self.set(id, |i| {
                // Paused or taken off meanwhile: as it was left.
                if i.status == Status::Queued {
                    i.status = Status::Paused;
                    i.code = Some(GAME_NOT_INSTALLED.into());
                    i.error = Some("The game this belongs to did not install.".into());
                    i.title_id = Some(title.clone());
                }
            });
        }
    }

    /// Follows the PS4's install `task` to its end.
    async fn follow_install(&self, item: &Item, task: &str) -> End {
        let path = format!(
            "/api/ps4/install/status?addr={}&task={}",
            crate::mcp::encode_component(&item.addr),
            crate::mcp::encode_component(task)
        );
        let mut failures = 0u32;
        let mut pace = Pace::new(self.timing.install_poll);
        loop {
            tokio::time::sleep(pace.next()).await;
            let (status, s) = self.call(Method::GET, &path, None).await;
            // Cancelled: the PS4 may not know it any more, or show it where it stopped for ever.
            let number = task.parse::<i64>().ok();
            if number.is_some_and(|n| self.install_was_stopped(&item.addr, n)) {
                return End {
                    code: Some("cancelled".into()),
                    ..End::with_status(Status::Cancelled)
                };
            }
            if !status.is_success() {
                failures += 1;
                pace.missed();
                if failures >= MAX_POLL_FAILURES {
                    return End::failed(
                        "the PS4 stopped answering about this install; look at the PS4",
                        "install_lost",
                    );
                }
                continue;
            }
            failures = 0;
            let num = |k: &str| {
                s.get(k)
                    .and_then(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str().and_then(|t| t.parse().ok()))
                    })
                    .unwrap_or(0)
            };
            let (transferred, length) = (num("transferred"), num("length"));
            pace.saw(Instant::now(), transferred, length);
            let preparing = s.get("preparing").is_some_and(|p| {
                p == &json!(true) || p == &json!(1) || p == &json!("1") || p == &json!("true")
            });
            self.set(&item.id, |i| {
                i.progress = Some(json!({
                    "transferred": transferred,
                    "length": length,
                    "rest_sec": num("rest_sec"),
                    "preparing": preparing,
                    "lately": s.get("lately"),
                }));
            });
            let code = s.get("error").and_then(Value::as_str).unwrap_or("");
            if !is_ok_code(code) {
                return End {
                    ps4_code: Some(code.to_string()),
                    ..End::failed(
                        &s.get("message").and_then(Value::as_str).map_or_else(
                            || format!("the PS4 stopped the install (code {code})"),
                            String::from,
                        ),
                        "install_failed",
                    )
                };
            }
            if length > 0 && transferred >= length {
                return End::with_status(Status::Done);
            }
        }
    }
}

/// How an item ends whose upload is done. Files that were written to while they were sent may be a
/// mix of old and new on the PS4: whoever looks at the item alone hears it too.
fn upload_done(t: &crate::transfers::View) -> End {
    let mut end = End::with_status(Status::Done);
    if t.changed_count > 0 {
        let more = t.changed_count.saturating_sub(t.changed_files.len() as u64);
        let mut files = t.changed_files.join(", ");
        if more > 0 {
            files.push_str(&format!(" +{more}"));
        }
        end.code = Some("changed_while_sent".into());
        end.error = Some(format!(
            "Changed while it was being sent: {files}. What is on the PS4 may be a mix of old and \
             new. Send it again once nothing is writing to it."
        ));
    }
    end
}

/// The title of a whole game `i` just installed; none for an update or add-on.
fn installed_game(i: &Item) -> Option<String> {
    let info = i.info.as_ref()?;
    (i.kind == Kind::Install && info["type"] == "PS4GD" && info["patch"] != json!(true))
        .then(|| i.title_id.clone())
        .flatten()
}

/// Whether an install may start right after `i` ended. After an add-on: the game it is for is there.
/// The PS4 says that a game or an update is done a moment before it is in place, and one that builds
/// on it may be next.
fn next_at_once(i: &Item) -> bool {
    let ty = i.info.as_ref().and_then(|v| v["type"].as_str());
    i.kind == Kind::Install && matches!(ty, Some("PS4AC" | "PS4AL"))
}

/// How long to wait before the next look at an install: short at first (a small update is over in
/// a second or two) and when it is about to end, so that the next one starts right after it.
struct Pace {
    usual: Duration,
    next: Duration,
    seen: Option<(Instant, u64)>,
}

impl Pace {
    fn new(usual: Duration) -> Pace {
        Pace {
            usual,
            next: usual / 8,
            seen: None,
        }
    }

    fn next(&self) -> Duration {
        self.next
    }

    /// A look had no answer: the usual pace, so that a helper being replaced has the time to come
    /// back before the install is given up.
    fn missed(&mut self) {
        self.next = self.usual;
    }

    /// What a look said, `now`.
    fn saw(&mut self, now: Instant, transferred: u64, length: u64) {
        let before = self.seen.replace((now, transferred));
        self.next = (self.next * 2).min(self.usual);
        let Some((then, had)) = before else { return };
        let (took, got) = ((now - then).as_secs_f64(), transferred.saturating_sub(had));
        if got == 0 || took <= 0.0 || length <= transferred {
            return;
        }
        let left = Duration::try_from_secs_f64((length - transferred) as f64 / (got as f64 / took));
        self.next = left.unwrap_or(self.usual).clamp(self.usual / 8, self.next);
    }
}

/// The PS4's own code in a route's refusal. Every other refusal has its reason there.
pub(crate) fn ps4_code(reply: &Value) -> Option<String> {
    let code = reply.get("code").and_then(Value::as_str)?;
    (!code.is_empty() && reply.get("reason").and_then(Value::as_str) != Some(code))
        .then(|| code.to_string())
}

/// `0x80990088`, `80990088` → `0x80990088`; anything else lower-cased.
pub(crate) fn normalize_code(code: &str) -> String {
    let c = code.trim().to_ascii_lowercase();
    let hex = c.strip_prefix("0x").unwrap_or(&c);
    if !hex.is_empty() && hex.len() <= 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("0x{hex:0>8}")
    } else {
        c
    }
}

/// A status error code that means nothing went wrong.
fn is_ok_code(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    let hex = c.strip_prefix("0x").unwrap_or(&c);
    hex.bytes().all(|b| b == b'0')
}

enum Step {
    Stop,
    Wait(Option<WaitingFor>),
    Run(String),
}

/// A driver that does not reach its end (a panic, the runtime shutting down) gives its PS4 up and
/// leaves its running item interrupted, as after a crash.
struct DriverEnd {
    queue: Arc<Queue>,
    console: String,
    finished: bool,
}

impl Drop for DriverEnd {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let changed = {
            let mut book = self.queue.book();
            book.drivers.remove(&self.console);
            let found = book
                .items
                .iter()
                .position(|i| i.console == self.console && i.status == Status::Running);
            if let Some(at) = found {
                let i = &mut book.items[at];
                i.status = Status::Interrupted;
                i.code = Some("interrupted".into());
                i.error = Some("The queue stopped following this item.".into());
                i.finished_at_ms = Some(now_ms());
                i.intent = None;
                true
            } else {
                false
            }
        };
        if changed {
            self.queue.save_now();
        }
    }
}

/// How a run ended.
struct End {
    status: Status,
    error: Option<String>,
    code: Option<String>,
    ps4_code: Option<String>,
    title_id: Option<String>,
}

impl Default for End {
    fn default() -> Self {
        End::with_status(Status::Failed)
    }
}

impl End {
    fn with_status(status: Status) -> End {
        End {
            status,
            error: None,
            code: None,
            ps4_code: None,
            title_id: None,
        }
    }

    fn failed(error: &str, code: &str) -> End {
        End {
            error: Some(error.to_string()),
            code: Some(code.to_string()),
            ..End::with_status(Status::Failed)
        }
    }

    /// The route refused: its words and reason.
    fn refused(status: StatusCode, reply: &Value) -> End {
        let error = reply
            .get("error")
            .and_then(Value::as_str)
            .map_or_else(|| format!("the engine answered {status}"), str::to_string);
        let code = reply
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("refused");
        End::failed(&error, code)
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

fn fail(status: StatusCode, reason: &str, error: impl Into<String>) -> Response {
    crate::api_err(status, reason, error)
}

fn no_such_item(id: &str) -> Response {
    fail(
        StatusCode::NOT_FOUND,
        "not_found",
        format!("no queue item {id}"),
    )
}

/// The PS4's address and the key its line goes by.
pub(crate) fn named_console(addr: Option<String>) -> Option<(String, String)> {
    let addr = crate::need_addr(addr)?;
    let key = ps4upload_ava1::client::host_of(&addr).to_ascii_lowercase();
    (!key.is_empty()).then_some((addr, key))
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default, alias = "addr", alias = "host")]
    console: Option<String>,
}

/// `GET /api/queue?console=` → `{items, consoles}`: one PS4's line, or every PS4's. Each item is
/// `{id, console, addr, kind, label, status, request, added_at_ms, started_at_ms?,
/// finished_at_ms?, phase?, job?, runs, error?, code?, ps4_code?, title_id?, info?, progress?,
/// position?}`; `status` is `queued`, `running`, `paused`, `done`, `failed`, `cancelled` or
/// `interrupted`. Each PS4 is `{console, state: idle|waiting|running, running_item, queued,
/// waiting_for: other_work|console|settle|null}`.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let wanted = q
        .console
        .filter(|c| !c.trim().is_empty())
        .and_then(|c| named_console(Some(c)))
        .map(|(_, key)| key);
    let book = st.queue.book();
    let mut consoles: Vec<String> = book.items.iter().map(|i| i.console.clone()).collect();
    consoles.sort();
    consoles.dedup();
    if let Some(key) = &wanted {
        consoles.retain(|c| c == key);
        if consoles.is_empty() {
            consoles.push(key.clone());
        }
    }
    let items: Vec<Value> = book
        .items
        .iter()
        .filter(|i| wanted.as_ref().is_none_or(|k| &i.console == k))
        .map(|i| book.view(i))
        .collect();
    let consoles: Vec<Value> = consoles.iter().map(|c| book.console_view(c)).collect();
    Json(json!({ "items": items, "consoles": consoles })).into_response()
}

#[derive(Deserialize)]
pub struct AddBody {
    #[serde(default, alias = "console", alias = "host")]
    addr: Option<String>,
    /// `upload` or `install`.
    kind: String,
    /// The route's body without the PS4: `{src, dest}` for an upload, `{src}` (a package on this
    /// computer) or `{path}` (on the PS4) for an install.
    #[serde(default)]
    request: Value,
    #[serde(default)]
    label: Option<String>,
    /// Among the PS4's waiting items, from 0. Left out: the end of the line.
    #[serde(default)]
    position: Option<usize>,
    /// Added paused: it waits until it is resumed (Start queue).
    #[serde(default)]
    paused: bool,
}

/// An http(s) link, or a package on a saved network source: the install route reads those.
fn is_link_or_remote(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://") || l.starts_with("remote://")
}

pub(crate) fn last_part(p: &str) -> String {
    // A link's query and fragment are not part of its name.
    let p = if is_link_or_remote(p) {
        p.split(['?', '#']).next().unwrap_or(p)
    } else {
        p
    };
    p.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// An item's own upload job from the start (32 hex digits): a pause, a retry or a restarted
/// engine picks up what already landed.
fn own_job(fields: &serde_json::Map<String, Value>) -> Result<String, String> {
    match fields.get("job_id").and_then(Value::as_str).map(str::trim) {
        Some(j) if crate::transfers::parse_job_id(j).is_some() => Ok(j.to_string()),
        Some(j) if !j.is_empty() => Err("job_id is 32 hex digits".into()),
        _ => {
            let id: [u8; 16] = ava1::keys::random_bytes().map_err(|e| e.to_string())?;
            Ok(ava1::hex::encode(&id))
        }
    }
}

/// An install's request with `over: true` kept when it was asked for.
fn with_over(mut request: Value, fields: &serde_json::Map<String, Value>) -> Value {
    if fields.get("over") == Some(&json!(true)) {
        request["over"] = json!(true);
    }
    request
}

/// Checks an item's request before it goes on the line, so a mistake is refused now and not
/// when its turn comes. The request as kept, and the label it gets by default.
/// Named as a package, or as a part of one: the install says what is wrong with a later part.
fn may_be_package(path: &str) -> bool {
    let name = last_part(path);
    crate::split_pkg::is_package_name(&name) || crate::split_pkg::named_as_later_part(&name)
}

fn check_request(kind: Kind, request: Value) -> Result<(Value, String), String> {
    let Value::Object(mut fields) = request else {
        return Err("request must be an object".into());
    };
    for alias in ["addr", "console", "host"] {
        fields.remove(alias);
    }
    let text = |fields: &serde_json::Map<String, Value>, k: &str| {
        fields
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    match kind {
        Kind::Upload => {
            let src = text(&fields, "src").ok_or("an upload needs src (a file or folder here)")?;
            let dest = text(&fields, "dest").ok_or("an upload needs dest (a PS4 folder)")?;
            // A file or folder on a saved source is looked for when its turn comes.
            let remote = crate::sources::path::is_remote(&src);
            if !remote && !std::path::Path::new(&src).is_absolute() {
                return Err("src must be an absolute path on this computer".into());
            }
            if !remote && !std::path::Path::new(&src).exists() {
                return Err(format!("{src} does not exist"));
            }
            if !dest.starts_with('/') {
                return Err("dest must be an absolute PS4 folder".into());
            }
            let job = own_job(&fields)?;
            let label = last_part(&src);
            Ok((json!({ "src": src, "dest": dest, "job_id": job }), label))
        }
        Kind::Install => match (text(&fields, "src"), text(&fields, "path")) {
            (Some(src), None) => {
                // A link or a source's package is checked by the install route when its turn
                // comes (it reads the package's header there).
                if !is_link_or_remote(&src) && !may_be_package(&src) {
                    return Err(
                        "src must be a .pkg file, a remote:// package, a package installed on \
                         another PS4 (ps4://) or an http(s) link"
                            .into(),
                    );
                }
                if crate::console_source::is_console(&src) {
                    // Every one of them is an `app.pkg`: named by its game.
                    let named = crate::console_source::parse(&src).ok_or(
                        "src on another PS4 must be an installed package, like \
                         ps4://192.168.1.50/user/app/CUSA00001/app.pkg",
                    )?;
                    if fields.get("over") == Some(&json!(true)) {
                        return Err("a copy from another PS4 never replaces what is there".into());
                    }
                    return Ok((json!({ "src": src }), named.title_id));
                }
                let label = last_part(&src);
                Ok((with_over(json!({ "src": src }), &fields), label))
            }
            (None, Some(path)) => {
                if !path.starts_with('/') || !may_be_package(&path) {
                    return Err("path must be a .pkg on the PS4, like /data/pkg/game.pkg".into());
                }
                let label = last_part(&path);
                Ok((with_over(json!({ "path": path }), &fields), label))
            }
            _ => Err(
                "an install needs src (a .pkg on this computer) or path (a .pkg on the PS4), \
                 not both"
                    .into(),
            ),
        },
        Kind::Archive => {
            let archive =
                text(&fields, "archive").ok_or("an archive upload needs archive (a file here)")?;
            let dest =
                text(&fields, "dest").ok_or("an archive upload needs dest (a PS4 folder)")?;
            let p = std::path::Path::new(&archive);
            if !p.is_absolute() || !p.is_file() {
                return Err(format!("{archive} is not a file on this computer"));
            }
            if !dest.starts_with('/') {
                return Err("dest must be an absolute PS4 folder".into());
            }
            let mut kept = json!({ "archive": archive, "dest": dest, "job_id": own_job(&fields)? });
            if let Some(pw) = fields.get("password").and_then(Value::as_str) {
                if !pw.is_empty() {
                    kept["password"] = json!(pw);
                }
            }
            match fields.get("excludes") {
                None | Some(Value::Null) => {}
                Some(Value::Array(list)) => {
                    let mut patterns = Vec::with_capacity(list.len());
                    for p in list {
                        let Some(p) = p.as_str() else {
                            return Err("excludes must be a list of patterns (text)".into());
                        };
                        if !p.trim().is_empty() {
                            patterns.push(p.trim().to_string());
                        }
                    }
                    kept["excludes"] = json!(patterns);
                }
                Some(_) => return Err("excludes must be a list of patterns (text)".into()),
            }
            if let Some(n) = fields.get("left_out").and_then(Value::as_u64) {
                kept["left_out"] = json!(n);
            }
            let label = last_part(&archive);
            Ok((kept, label))
        }
    }
}

/// `POST /api/queue {addr, kind: "upload"|"archive"|"install", request, label?, position?, paused?}` → 201
/// with the item. It runs in its turn, after anything else using that PS4 ends; with `paused` it
/// waits for a resume first.
pub async fn add(State(st): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let Some((addr, console)) = named_console(b.addr) else {
        return crate::missing_addr();
    };
    let kind = match b.kind.as_str() {
        "upload" => Kind::Upload,
        "install" => Kind::Install,
        "archive" => Kind::Archive,
        other => {
            return fail(
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!("kind is upload, archive or install, not {other}"),
            )
        }
    };
    let (mut request, default_label) = match check_request(kind, b.request) {
        Ok(v) => v,
        Err(e) => return fail(StatusCode::BAD_REQUEST, "bad_request", e),
    };
    // The password stays in memory only.
    let password = request
        .as_object_mut()
        .and_then(|o| o.remove("password"))
        .and_then(|v| v.as_str().map(String::from));
    let status = if b.paused {
        Status::Paused
    } else {
        Status::Queued
    };
    let label = b.label.unwrap_or_default();
    let label = Some(label.trim())
        .filter(|l| !l.is_empty())
        .unwrap_or(&default_label);
    let mut item = Item::new(addr, console, kind, label, request);
    item.status = status;
    item.needs_password = password.is_some();
    item.password = password;
    match st.queue.put(item, b.position).await {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err(e) => fail(StatusCode::CONFLICT, "busy", e),
    }
}

/// `GET /api/queue/{id}` → the item.
pub async fn get_one(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let book = st.queue.book();
    match book.find(&id) {
        Some(at) => Json(book.view(&book.items[at])).into_response(),
        None => no_such_item(&id),
    }
}

/// `POST /api/queue/{id}/pause` → the item. A waiting item is skipped until resumed. A running
/// upload stops the way a pause on Transfers does (what landed stays) and says `paused` a moment
/// later. A running install cannot pause: 409 `busy`.
pub async fn pause(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let q = st.queue.clone();
    let view = {
        let mut book = q.book();
        let Some(at) = book.find(&id) else {
            return no_such_item(&id);
        };
        let i = &mut book.items[at];
        match i.status {
            Status::Queued => i.status = Status::Paused,
            Status::Paused => {}
            Status::Running if i.kind == Kind::Install => {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "a running install cannot pause: the PS4 goes on with it",
                )
            }
            Status::Running => {
                if i.intent == Some(Intent::Remove) {
                    return fail(StatusCode::CONFLICT, "busy", "this item is being removed");
                }
                i.intent = Some(Intent::Pause);
            }
            _ => {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "this item has finished: there is nothing to pause",
                )
            }
        }
        book.view(&book.items[at])
    };
    q.save().await;
    Json(view).into_response()
}

#[derive(Default, Deserialize)]
pub struct ResumeBody {
    /// For an install that ended `already_installed`: uninstall that title first.
    #[serde(default)]
    reinstall: bool,
    /// For the same: install over the game that is there (a backport), uninstalling nothing.
    #[serde(default)]
    over: bool,
}

/// `POST /api/queue/{id}/resume {reinstall?, over?}` → the item. A paused, failed, cancelled or
/// interrupted item waits for its turn again: this is the only way an item runs a second time.
/// An upload goes on from what the PS4 holds; an install starts again. With `reinstall: true`,
/// an install that ended `already_installed` uninstalls the game first (its saves stay); with
/// `over: true` it is installed over that game instead.
pub async fn resume(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    bytes: Bytes,
) -> Response {
    let body: ResumeBody = if bytes.iter().all(u8::is_ascii_whitespace) {
        ResumeBody::default()
    } else {
        match serde_json::from_slice(&bytes) {
            Ok(b) => b,
            Err(e) => {
                return fail(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    format!("bad body: {e}"),
                )
            }
        }
    };
    let q = st.queue.clone();
    // An archive whose typed password was not kept: one of the saved ones may open it.
    let saved = match q
        .item(&id)
        .filter(|i| i.needs_password && i.password.is_none())
    {
        Some(i) => {
            let archive = PathBuf::from(i.request["archive"].as_str().unwrap_or_default());
            let on = std::sync::atomic::AtomicBool::new(false);
            st.archive_passwords
                .password_for(&archive, None, &Arc::new(on))
                .await
        }
        None => None,
    };
    let (view, console) = {
        let mut book = q.book();
        let Some(at) = book.find(&id) else {
            return no_such_item(&id);
        };
        let i = &mut book.items[at];
        if i.password.is_none() {
            i.password = saved;
        }
        let from_ps4 = i.request["src"]
            .as_str()
            .is_some_and(crate::console_source::is_console);
        if from_ps4 && (body.reinstall || body.over) {
            return fail(
                StatusCode::CONFLICT,
                "exists",
                "a copy from another PS4 never replaces what is there",
            );
        }
        if body.reinstall {
            let title = i.title_id.clone().filter(|_| {
                i.kind == Kind::Install && i.code.as_deref() == Some("already_installed")
            });
            let Some(title) = title else {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "reinstall is for an install the PS4 refused as already installed",
                );
            };
            i.uninstall_first = Some(title);
        } else if body.over {
            if i.kind != Kind::Install || i.code.as_deref() != Some("already_installed") {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "over is for an install the PS4 refused as already installed",
                );
            }
            i.request["over"] = json!(true);
        }
        match i.status {
            Status::Paused | Status::Failed | Status::Cancelled | Status::Interrupted => {
                if i.needs_password && i.password.is_none() {
                    return fail(
                        StatusCode::CONFLICT,
                        "secret_not_kept",
                        "this archive's password was not kept over a restart: add it again",
                    );
                }
                // One that ended starts anew. A paused one that the PS4 still has in hand from
                // before a restart is followed, as it was going to be.
                i.attach &= i.status == Status::Paused;
                i.forget_install();
                i.status = Status::Queued;
                i.error = None;
                i.code = None;
                i.ps4_code = None;
                i.finished_at_ms = None;
            }
            Status::Queued => {}
            Status::Running => {
                if i.intent.is_some() {
                    return fail(
                        StatusCode::CONFLICT,
                        "busy",
                        "this item is stopping: resume it once it says paused",
                    );
                }
            }
            Status::Done => {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "this item has finished: add it again to run it again",
                )
            }
        }
        let console = i.console.clone();
        (book.view(&book.items[at]), console)
    };
    q.save().await;
    q.kick(&console);
    Json(view).into_response()
}

#[derive(Default, Deserialize)]
pub struct RemoveBody {
    /// Also stop the item's running upload.
    #[serde(default)]
    cancel: bool,
}

/// `POST /api/queue/{id}/remove {cancel?}` → `{removed: true, id}`. Drops an item that is not
/// running. A running upload needs `cancel: true`: it stops and goes (202 `{removing: true}`);
/// what landed stays on the PS4. A running install is never removed (409 `busy`): the PS4 goes on
/// with it whatever the queue says.
pub async fn remove(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    bytes: Bytes,
) -> Response {
    let body: RemoveBody = if bytes.iter().all(u8::is_ascii_whitespace) {
        RemoveBody::default()
    } else {
        match serde_json::from_slice(&bytes) {
            Ok(b) => b,
            Err(e) => {
                return fail(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    format!("bad body: {e}"),
                )
            }
        }
    };
    let q = st.queue.clone();
    let gone = {
        let mut book = q.book();
        let Some(at) = book.find(&id) else {
            return no_such_item(&id);
        };
        if book.items[at].status == Status::Running {
            if book.items[at].kind == Kind::Install {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "a running install cannot be removed: the PS4 goes on with it",
                );
            }
            if !body.cancel {
                return fail(
                    StatusCode::CONFLICT,
                    "busy",
                    "this item is running: send {\"cancel\": true} to stop it and remove it",
                );
            }
            book.items[at].intent = Some(Intent::Remove);
            let view = book.view(&book.items[at]);
            return (
                StatusCode::ACCEPTED,
                Json(json!({ "removing": true, "item": view })),
            )
                .into_response();
        }
        book.items.remove(at)
    };
    q.save().await;
    drop_fetched_copy(&st, &gone).await;
    Json(json!({ "removed": true, "id": id })).into_response()
}

/// The copy fetched from a network source that a removed item read goes with it, unless something
/// else still reads it.
async fn drop_fetched_copy(st: &AppState, item: &Item) {
    let src = ["src", "archive"]
        .iter()
        .find_map(|f| item.request.get(*f).and_then(Value::as_str));
    let Some(dir) = src.and_then(|s| crate::sources::fetch::staged_copy(std::path::Path::new(s)))
    else {
        return;
    };
    if let Some(upload) = item.job.as_ref().filter(|_| item.kind != Kind::Install) {
        // Failed, it would keep the copy for a retry of its own.
        st.transfers.drop_failed(upload);
    }
    if !crate::browser_upload::still_needed(st, &dir) {
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}

#[derive(Deserialize)]
pub struct MoveBody {
    /// Among the PS4's waiting items, from 0. Past the end means the end.
    position: usize,
}

/// `POST /api/queue/{id}/move {position}` → the item, at its new place among the waiting items.
/// Only a waiting (queued or paused) item moves: else 409 `busy`.
pub async fn move_item(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<MoveBody>,
) -> Response {
    let q = st.queue.clone();
    let view = {
        let mut book = q.book();
        let Some(at) = book.find(&id) else {
            return no_such_item(&id);
        };
        if !book.items[at].status.waiting() {
            return fail(
                StatusCode::CONFLICT,
                "busy",
                "only an item that is waiting can move",
            );
        }
        book.place(at, b.position);
        let at = book.find(&id).unwrap_or(0);
        book.view(&book.items[at])
    };
    q.save().await;
    Json(view).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, console: &str, status: Status) -> Item {
        Item {
            id: id.into(),
            console: console.into(),
            addr: console.into(),
            kind: Kind::Upload,
            label: id.into(),
            status,
            request: json!({}),
            added_at_ms: 0,
            started_at_ms: None,
            finished_at_ms: None,
            phase: None,
            job: None,
            runs: 0,
            error: None,
            code: None,
            ps4_code: None,
            title_id: None,
            uninstall_first: None,
            info: None,
            progress: None,
            needs_password: false,
            password: None,
            attach: false,
            tag: None,
            intent: None,
            came_back: (0, 0),
        }
    }

    /// Add-ons go in one right after the other. A game or an update may still be on its way into
    /// place when the PS4 says it is done, so what follows it waits a moment.
    /// Only the fields the queue knows are kept: nothing else reaches a route from a request, and
    /// an agent's question shows all that counts.
    #[test]
    fn a_request_keeps_only_what_the_queue_knows() {
        let ask = json!({"path": "/data/a.pkg", "uninstall_first": "CUSA00001",
            "options": {"reinstall": true}, "reinstall": true, "delete": true});
        let (kept, _) = check_request(Kind::Install, ask).unwrap();
        assert_eq!(kept, json!({"path": "/data/a.pkg"}));
    }

    #[test]
    fn only_after_an_add_on_the_next_install_starts_at_once() {
        let ended = |ty: &str| Item {
            info: Some(json!({ "type": ty })),
            ..item("a", "ps4", Status::Running)
        };
        for (ty, at_once) in [
            ("PS4AC", true),
            ("PS4AL", true),
            ("PS4GD", false),
            ("PS4DP", false),
        ] {
            let i = Item {
                kind: Kind::Install,
                ..ended(ty)
            };
            assert_eq!(next_at_once(&i), at_once, "{ty}");
        }
        let unknown = Item {
            kind: Kind::Install,
            info: None,
            ..ended("")
        };
        assert!(!next_at_once(&unknown));
        let upload = Item {
            kind: Kind::Upload,
            ..ended("PS4AC")
        };
        assert!(!next_at_once(&upload));
    }

    /// A helper that is away for a few seconds right after the start costs no install.
    #[test]
    fn looks_without_an_answer_are_not_given_up_early() {
        let usual = Duration::from_secs(2);
        let mut p = Pace::new(usual);
        let mut waited = Duration::ZERO;
        for _ in 0..MAX_POLL_FAILURES {
            waited += p.next();
            p.missed();
        }
        assert!(waited > usual * (MAX_POLL_FAILURES - 1), "{waited:?}");
    }

    /// Looks come often at first and near the end, and at the usual pace in between.
    #[test]
    fn an_install_about_to_end_is_looked_at_soon() {
        let usual = Duration::from_secs(2);
        let mut p = Pace::new(usual);
        let mut now = Instant::now();
        let mut got = 0;
        assert_eq!(p.next(), Duration::from_millis(250));
        // 100 MB/s of 1.02 GB, from the second look on.
        for _ in 0..4 {
            p.saw(now, got, 1_020_000_000);
            now += p.next();
            got += (p.next().as_secs_f64() * 100e6) as u64;
        }
        assert_eq!(p.next(), usual);
        while got < 900_000_000 {
            p.saw(now, got, 1_020_000_000);
            assert_eq!(p.next(), usual);
            now += p.next();
            got += 200_000_000;
        }
        p.saw(now, got, 1_020_000_000);
        assert!(p.next() < Duration::from_millis(1300), "{:?}", p.next());
        // Nothing moves (a paused install): the usual pace.
        for _ in 0..4 {
            p.saw(now, got, 1_020_000_000);
        }
        assert_eq!(p.next(), usual);
    }

    #[test]
    fn an_upload_whose_ps4_went_away_waits_for_it_a_few_times() {
        let mut i = item("a", "x", Status::Running);
        // Never a byte: the helper was not running, which is for the person.
        assert!(!i.comes_back(Some("helper_not_running")));
        i.progress = Some(json!({ "bytes_done": 5 }));
        assert!(!i.comes_back(Some("no_room")));
        for _ in 0..3 {
            assert!(i.comes_back(Some("unreachable")));
        }
        assert!(!i.comes_back(Some("unreachable")), "nothing new landed");
        i.progress = Some(json!({ "bytes_done": 6 }));
        assert!(i.comes_back(Some("helper_not_running")));
        i.kind = Kind::Install;
        assert!(!i.comes_back(Some("unreachable")));
    }

    #[test]
    fn a_done_upload_says_which_files_changed_while_they_were_sent() {
        let mut t = crate::transfers::blank_view();
        let end = upload_done(&t);
        assert_eq!(
            (end.status, end.code, end.error),
            (Status::Done, None, None)
        );
        t.changed_count = 3;
        t.changed_files = vec!["a.bin".into(), "sub/b.bin".into()];
        let end = upload_done(&t);
        assert_eq!(end.status, Status::Done);
        assert_eq!(end.code.as_deref(), Some("changed_while_sent"));
        let words = end.error.unwrap();
        assert!(words.contains("a.bin, sub/b.bin +1."), "{words}");
    }

    fn ids(book: &Book) -> Vec<&str> {
        book.items.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn a_waiting_item_moves_among_its_own_consoles_items() {
        let mut book = Book {
            items: vec![
                item("a", "x", Status::Running),
                item("b", "x", Status::Queued),
                item("c", "y", Status::Queued),
                item("d", "x", Status::Paused),
                item("e", "x", Status::Done),
            ],
            ..Book::default()
        };
        assert_eq!(book.position(&book.items[3].clone()), Some(1));
        book.place(3, 0);
        assert_eq!(ids(&book), ["a", "d", "b", "c", "e"]);
        book.place(1, 99);
        assert_eq!(ids(&book), ["a", "b", "d", "c", "e"]);
        assert_eq!(book.next_on("x").unwrap().id, "b");
        assert_eq!(book.running_on("x").unwrap().id, "a");
        assert_eq!(book.console_view("y")["state"], "waiting");
    }

    #[test]
    fn a_restart_interrupts_what_ran_and_keeps_what_waited() {
        let mut book = Book {
            items: vec![
                item("a", "x", Status::Running),
                item("b", "x", Status::Queued),
            ],
            ..Book::default()
        };
        book.items[0].job = Some("t1".into());
        assert!(after_restart(&mut book));
        assert_eq!(book.items[0].job, None);
        assert_eq!(book.items[0].status, Status::Interrupted);
        assert_eq!(book.items[0].code.as_deref(), Some("interrupted"));
        assert_eq!(book.items[1].status, Status::Queued);
        assert!(!after_restart(&mut book));

        // An install the PS4 has in hand is followed again; one it was not given yet is not.
        for (phase, want) in [
            ("installing", Status::Queued),
            ("starting", Status::Interrupted),
        ] {
            let mut i = item("i", "x", Status::Running);
            i.kind = Kind::Install;
            i.job = Some("7".into());
            i.phase = Some(phase.into());
            book.items = vec![i];
            assert!(after_restart(&mut book));
            assert_eq!(book.items[0].status, want, "{phase}");
            assert_eq!(book.items[0].attach, want == Status::Queued);
            assert_eq!(book.items[0].job.as_deref(), Some("7"));
        }
    }

    /// An install that failed runs again, and the engine stops before the PS4 has it: the earlier
    /// run's install is not taken for this one's after the restart.
    #[tokio::test]
    async fn an_install_run_again_forgets_the_one_before() {
        let q = Arc::new(Queue::quick());
        let had = |id: &str, status, attach| Item {
            kind: Kind::Install,
            job: Some("7".into()),
            phase: Some("installing".into()),
            attach,
            ..item(id, id, status)
        };
        // Nothing drives the line: what it does is asked step by step.
        for id in ["again", "waits", "ended", "held"] {
            q.book().drivers.insert(id.into());
        }
        q.book().items = vec![
            had("again", Status::Queued, false),
            had("waits", Status::Queued, true),
            had("ended", Status::Interrupted, true),
            had("held", Status::Paused, true),
        ];
        let of = |id: &str| {
            let book = q.book();
            let i = &book.items[book.find(id).unwrap()];
            (i.status, i.job.clone(), i.phase.clone(), i.attach)
        };
        let in_hand = (Some("7".to_string()), Some("installing".to_string()), true);
        for id in ["again", "waits"] {
            assert!(matches!(q.next_step(id).await, Step::Run(_)));
        }
        assert_eq!(of("again"), (Status::Running, None, None, false));
        let (job, phase, attach) = in_hand.clone();
        assert_eq!(of("waits"), (Status::Running, job, phase, attach));
        after_restart(&mut q.book());
        assert_eq!(of("again").0, Status::Interrupted);
        assert_eq!(of("waits").0, Status::Queued);
        // Resume: what ended starts anew, what was paused before it was followed is followed.
        let mut st = crate::tests::state(None);
        st.queue = q.clone();
        for id in ["ended", "held"] {
            let r = resume(State(st.clone()), UrlPath(id.into()), Bytes::new()).await;
            assert_eq!(r.status(), StatusCode::OK);
        }
        assert_eq!(of("ended"), (Status::Queued, None, None, false));
        let (job, phase, attach) = in_hand;
        assert_eq!(of("held"), (Status::Queued, job, phase, attach));
    }

    #[test]
    fn finished_items_past_the_limit_go_oldest_first() {
        let mut items: Vec<Item> = (0..MAX_FINISHED + 3)
            .map(|n| item(&format!("d{n}"), "x", Status::Done))
            .collect();
        items.push(item("w", "x", Status::Queued));
        let mut book = Book {
            items,
            ..Book::default()
        };
        book.prune("x");
        assert_eq!(book.items.len(), MAX_FINISHED + 1);
        assert_eq!(book.items[0].id, "d3");
        assert_eq!(book.items.last().unwrap().id, "w");
    }

    #[test]
    fn requests_are_checked_when_added() {
        let here = std::env::temp_dir();
        let src = here.to_string_lossy().to_string();
        let (r, label) = check_request(
            Kind::Upload,
            json!({"src": src, "dest": "/data", "addr": "x"}),
        )
        .unwrap();
        assert_eq!(r["dest"], "/data");
        assert!(r.get("addr").is_none());
        assert_eq!(r["job_id"].as_str().unwrap().len(), 32);
        assert!(!label.is_empty());
        assert!(check_request(Kind::Upload, json!({"src": src, "dest": "data"})).is_err());
        assert!(check_request(Kind::Upload, json!({"src": "rel", "dest": "/data"})).is_err());
        assert!(check_request(
            Kind::Upload,
            json!({"src": src, "dest": "/d", "job_id": "x"})
        )
        .is_err());
        let (r, _) =
            check_request(Kind::Install, json!({"src": "/pc/b.pkg", "over": true})).unwrap();
        assert_eq!(r, json!({"src": "/pc/b.pkg", "over": true}));
        let (r, label) = check_request(Kind::Install, json!({"src": "/pc/A Game.PKG"})).unwrap();
        assert_eq!(
            (r, label.as_str()),
            (json!({"src": "/pc/A Game.PKG"}), "A Game.PKG")
        );
        let (r, _) = check_request(Kind::Install, json!({"path": "/data/pkg/g.pkg"})).unwrap();
        assert_eq!(r, json!({"path": "/data/pkg/g.pkg"}));
        assert!(check_request(Kind::Install, json!({"path": "data/g.pkg"})).is_err());
        assert!(check_request(Kind::Install, json!({"src": "/pc/a.zip"})).is_err());
        // A link and a source's package are read by the install route itself.
        let (_, label) = check_request(
            Kind::Install,
            json!({"src": "https://h/x/Game%201.pkg?t=1"}),
        )
        .unwrap();
        assert_eq!(label, "Game%201.pkg");
        assert!(check_request(Kind::Install, json!({"src": "remote://nas/g/a.pkg"})).is_ok());
        let zip = here.join("ps4u-queue-check.zip");
        std::fs::write(&zip, b"PK").unwrap();
        let (r, label) = check_request(
            Kind::Archive,
            json!({"archive": zip, "dest": "/data", "password": "pw"}),
        )
        .unwrap();
        assert_eq!(
            (r["password"].as_str(), label.as_str()),
            (Some("pw"), "ps4u-queue-check.zip")
        );
        // The leave-out list travels with the item (blank patterns dropped), and so does what
        // the check said it leaves out.
        let (r, _) = check_request(
            Kind::Archive,
            json!({"archive": zip, "dest": "/data", "excludes": [".DS_Store", " ", "!*.pkg"], "left_out": 3}),
        )
        .unwrap();
        assert_eq!(r["excludes"], json!([".DS_Store", "!*.pkg"]));
        assert_eq!(r["left_out"], 3);
        assert_eq!(r["job_id"].as_str().unwrap().len(), 32);
        assert!(check_request(
            Kind::Archive,
            json!({"archive": zip, "dest": "/data", "excludes": ".DS_Store"})
        )
        .is_err());
        assert!(check_request(Kind::Archive, json!({"archive": zip, "dest": "data"})).is_err());
        assert!(
            check_request(Kind::Archive, json!({"archive": "/none.zip", "dest": "/d"})).is_err()
        );
        let _ = std::fs::remove_file(&zip);
        assert!(check_request(Kind::Install, json!({"src": "/a.pkg", "path": "/b.pkg"})).is_err());
        assert!(check_request(Kind::Install, json!("x")).is_err());
    }

    #[test]
    fn install_codes_read_the_same_however_written() {
        assert_eq!(normalize_code("80990088"), "0x80990088");
        assert_eq!(normalize_code(" 0X80990015 "), "0x80990015");
        assert!(is_ok_code("0x00000000"));
        assert!(is_ok_code("0"));
        assert!(is_ok_code(""));
        assert!(!is_ok_code("0x80990039"));
    }
}
