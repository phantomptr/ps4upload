//! Automatic save backups, run by the engine: every so often, and when a PS4 comes back on the
//! network, the saves that changed since their last backup are copied to a folder on this
//! computer, `keep` versions of each game's saves kept there. Because the engine runs them, they
//! carry on with no app window open (the Docker engine runs them around the clock).
//!
//! A backup is the Saves screen's Backup (`saves::backup_titles`): each user's encrypted save
//! images and keys of one game, as the PS4 stores them, into `<dir>/<title>/<date-time>-auto/`.
//! Read-only on the PS4. Like every PS4 save backup, it goes back only to the same PS4 and user.
//!
//! - A game's saves count as changed when a save file's name, size or time differs from the last
//!   backup (its "fingerprint", kept per PS4 and game). The first pass backs up every game.
//!   One whose last backup is not in the folder any more (another folder chosen, or it was
//!   removed) is backed up again; a copy that turns out the same as the newest version is dropped.
//! - While a game or app is open on the PS4, changed saves wait for a later pass: a game may be
//!   writing its save.
//! - A game that closes has its saves backed up soon after (`when_closed`): each PS4 is asked what
//!   runs on it about once a minute.
//! - Only automatic backups count towards `keep`: a backup made by hand, one that was given a name
//!   and the safety copy made before a restore stay until someone removes them.
//!
//! - `layout`: `by_game` (the default, as above) or `by_user`: each user's saves of a game are a
//!   backup of their own, in `<dir>/<user's name>_<user>/<title>[ - <game's name>]/
//!   <date-time>-<user>-auto/`. Backups made before stay where they are, and still show.
//! - What else each pass does (a copy on a PS4 drive, folders on the PS4, the record of the runs)
//!   is in saves_extra.rs.
//!
//! Settings and what was last backed up are kept in `<data dir>/save-auto-backup.json`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::future::BoxFuture;
use ps4upload_ava1::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::saves::{self, TitleSaves};
use crate::saves_extra::{self, step};
use crate::{api_err, AppState};

pub const FILE: &str = "save-auto-backup.json";
pub const DEFAULT_KEEP: u32 = 5;
pub const DEFAULT_INTERVAL_MINUTES: u32 = 60;
/// The interval the settings may choose: 15 minutes to a week.
pub const INTERVAL_MINUTES: std::ops::RangeInclusive<u32> = 15..=10_080;
/// The suffix of an automatic backup's folder.
pub const AUTO_SUFFIX: &str = "-auto";
/// After a pass that failed, the next try comes this soon rather than a whole interval later.
const RETRY_MS: u64 = 15 * 60 * 1000;
/// The folder layout that keeps each user's backups apart.
pub const LAYOUT_BY_USER: &str = "by_user";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub enabled: bool,
    /// A folder on this computer; empty: `<data dir>/save-backups`.
    #[serde(default)]
    pub dir: String,
    /// Automatic versions kept of each game's saves (1 to 50).
    #[serde(default = "default_keep")]
    pub keep: u32,
    #[serde(default = "default_interval")]
    pub interval_minutes: u32,
    /// Also when a PS4 comes back on the network (it was off or in rest mode).
    #[serde(default = "yes")]
    pub when_seen: bool,
    /// Also when a game closes on the PS4.
    #[serde(default = "yes")]
    pub when_closed: bool,
    /// The PS4s backed up (their addresses).
    #[serde(default)]
    pub consoles: Vec<String>,
    /// Show a notice on the PS4 when a check finishes.
    #[serde(default)]
    pub notice: bool,
    /// Each backup also goes to this folder on a saved server (saves_server.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<crate::saves_server::ServerTarget>,
    /// Each backup is also copied to this drive of the PS4 (`/data`, `/mnt/usbN`, `/mnt/extN`);
    /// empty: off (saves_extra.rs).
    #[serde(default)]
    pub console_drive: String,
    /// `by_game` or `by_user`.
    #[serde(default = "by_game")]
    pub layout: String,
    /// By user: the game's name in its folder.
    #[serde(default)]
    pub game_names: bool,
    /// Folders on the PS4 backed up with every pass (saves_extra.rs).
    #[serde(default)]
    pub folders: Vec<String>,
}

fn by_game() -> String {
    "by_game".into()
}

fn default_keep() -> u32 {
    DEFAULT_KEEP
}
fn default_interval() -> u32 {
    DEFAULT_INTERVAL_MINUTES
}
fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            dir: String::new(),
            keep: DEFAULT_KEEP,
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            when_seen: true,
            when_closed: true,
            consoles: Vec::new(),
            notice: false,
            server: None,
            console_drive: String::new(),
            layout: by_game(),
            game_names: false,
            folders: Vec::new(),
        }
    }
}

/// How one pass for one PS4 went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pass {
    pub at_ms: u64,
    /// The games backed up, with where each went.
    #[serde(default)]
    pub backed_up: Vec<Value>,
    /// Games whose saves had not changed.
    #[serde(default)]
    pub unchanged: u32,
    /// Games left for a later pass, and why (`game_open`, or an error).
    #[serde(default)]
    pub waiting: Vec<Value>,
    /// Why the pass could not run (the PS4 did not answer, the folder could not be written).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What is kept for one PS4.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConsoleState {
    /// When its last pass ended.
    #[serde(default)]
    pub last_pass_ms: u64,
    #[serde(default)]
    pub last: Option<Pass>,
    /// Game (by user: `<user>/<game>`) → its last backup. (An older engine kept only
    /// `fingerprints`, which did not say where the backup was: those are not read, so each game is
    /// looked at once more.)
    #[serde(default)]
    pub titles: BTreeMap<String, TitleState>,
    /// Which PS4 answered at this address at its last pass ([`ps4_id`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ps4_id: Option<String>,
    /// Its automatic backups fail since a pass that was said ([`AutoBackup::newly_failed`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failing: bool,
    /// Console folder → what it held at its last backup.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, String>,
}

/// One game's last backup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TitleState {
    /// The fingerprint of the saves it holds.
    pub fp: String,
    /// The folder it is in.
    pub folder: String,
    /// The server `sent` is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<crate::saves_server::ServerTarget>,
    /// The versions (folder names) known to be on that server.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sent: Vec<String>,
}

impl TitleState {
    /// Whether it still holds saves with fingerprint `fp`, in `title_dir` on this computer.
    fn holds(&self, fp: &str, title_dir: &Path) -> bool {
        let folder = Path::new(&self.folder);
        self.fp == fp && folder.parent() == Some(title_dir) && folder.join("backup.json").is_file()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    settings: Settings,
    /// By PS4 host.
    #[serde(default)]
    consoles: BTreeMap<String, ConsoleState>,
    /// How the last copies to the PS4 drive went.
    #[serde(default)]
    console_copy: saves_extra::ConsoleCopy,
    /// The last runs, oldest first.
    #[serde(default)]
    runs: Vec<saves_extra::Run>,
}

/// Whether a PS4's helper answers.
pub type Probe = Arc<dyn Fn(String) -> BoxFuture<'static, bool> + Send + Sync>;

pub struct AutoBackup {
    file: Option<PathBuf>,
    stored: Mutex<Stored>,
    /// Held while the file is written, so an older state never lands after a newer one.
    saving: Mutex<()>,
    /// PS4s with a pass running now.
    running: Mutex<HashSet<String>>,
    /// Their Cancel, by PS4.
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Whether each PS4 answered at the last look (for "when it comes back").
    seen: Mutex<HashMap<String, bool>>,
    /// What ran on each PS4 at the last look (for "when a game closes").
    open: Mutex<HashMap<String, Open>>,
    /// A PS4 is asked what runs on it at most this often.
    look: Duration,
    started: AtomicBool,
    /// How often the scheduler looks.
    pub tick: Duration,
    probe: Probe,
}

impl Default for AutoBackup {
    fn default() -> Self {
        AutoBackup::build(
            None,
            Duration::from_secs(30),
            Arc::new(|a| Box::pin(crate::queue::helper_answers(a))),
        )
    }
}

/// [`AutoBackup::hold`].
pub(crate) struct Held<'a> {
    of: &'a AutoBackup,
    keys: Vec<String>,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut running = self.of.running.lock().unwrap_or_else(|e| e.into_inner());
        running.retain(|k| !self.keys.contains(k));
    }
}

/// What ran on a PS4 at the last look.
struct Open {
    at: std::time::Instant,
    /// None: it did not say.
    titles: Option<BTreeSet<String>>,
    /// A game closed since the last backup.
    closed: bool,
}

/// How often a PS4 is asked what runs on it.
const LOOK: Duration = Duration::from_secs(60);
/// And how many times less often one that does not say.
const LOOK_LESS: u32 = 15;

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

impl AutoBackup {
    pub fn build(file: Option<PathBuf>, tick: Duration, probe: Probe) -> AutoBackup {
        let mut stored = file
            .as_ref()
            .and_then(|f| {
                crate::settings_store::read_or_aside::<Stored>(
                    f,
                    &crate::settings_store::SAVES_AUTO,
                )
            })
            .unwrap_or_default();
        // A run the engine was closed in the middle of.
        for r in stored.runs.iter_mut().filter(|r| r.state == "running") {
            r.state = "interrupted".into();
            r.reason_code = Some("interrupted".into());
            if r.ended_at == 0 {
                r.ended_at = r.updated_at;
            }
        }
        AutoBackup {
            file,
            stored: Mutex::new(stored),
            saving: Mutex::default(),
            running: Mutex::default(),
            cancels: Mutex::default(),
            seen: Mutex::default(),
            open: Mutex::default(),
            look: LOOK,
            started: AtomicBool::new(false),
            tick,
            probe,
        }
    }

    pub fn from_data_dir(dir: Option<&Path>) -> AutoBackup {
        AutoBackup::build(
            dir.map(|d| d.join(FILE)),
            Duration::from_secs(30),
            Arc::new(|a| Box::pin(crate::queue::helper_answers(a))),
        )
    }

    #[cfg(test)]
    pub fn quick(file: Option<PathBuf>) -> AutoBackup {
        AutoBackup {
            look: Duration::from_millis(50),
            ..AutoBackup::build(
                file,
                Duration::from_millis(50),
                Arc::new(|_| Box::pin(async { true })),
            )
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Stored> {
        self.stored.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    fn save(&self) {
        if let Err(e) = self.try_save() {
            ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
        }
    }

    fn try_save(&self) -> std::io::Result<()> {
        let Some(f) = &self.file else { return Ok(()) };
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = serde_json::to_vec(&*self.lock()).unwrap_or_default();
        crate::settings_store::write(f, &crate::settings_store::SAVES_AUTO, &bytes)
    }

    /// No pass of these PS4s starts while what it answers is held; none when one runs now.
    pub(crate) fn hold(&self, addrs: &[&str]) -> Option<Held<'_>> {
        let keys: Vec<String> = addrs.iter().map(|a| host_key(a)).collect();
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if keys.iter().any(|k| running.contains(k)) {
            return None;
        }
        running.extend(keys.iter().cloned());
        Some(Held { of: self, keys })
    }

    /// Whether the PS4 at `addr` is backed up, or was.
    pub(crate) fn knows(&self, addr: &str) -> bool {
        let key = host_key(addr);
        let s = self.lock();
        s.consoles.contains_key(&key) || s.settings.consoles.iter().any(|c| host_key(c) == key)
    }

    /// The PS4 at `from` is at `to` now: it is backed up there, from what is known of it. (Its
    /// backups stay where they are: they say which PS4 made them.)
    pub(crate) fn move_console(&self, from: &str, to: &str) -> std::io::Result<()> {
        let key = host_key(from);
        {
            let mut s = self.lock();
            for c in s.settings.consoles.iter_mut() {
                if host_key(c) == key {
                    *c = to.to_string();
                }
            }
            if let Some(state) = s.consoles.remove(&key) {
                s.consoles.insert(host_key(to), state);
            }
        }
        self.try_save()
    }

    /// Takes the settings of a restored file. What was backed up stays what this engine knows.
    pub fn restored(&self, file: &[u8]) {
        if let Ok(s) = serde_json::from_slice::<Stored>(file) {
            self.lock().settings = s.settings;
            self.save();
        }
    }

    /// The folder backups go to: the setting, else `<data dir>/save-backups`.
    pub fn dir(&self, data_dir: Option<&Path>) -> PathBuf {
        let s = self.settings();
        if s.dir.trim().is_empty() {
            data_dir
                .map(Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir)
                .join("save-backups")
        } else {
            PathBuf::from(s.dir.trim())
        }
    }

    /// Whether a pass runs now for this PS4.
    pub fn running_for(&self, addr: &str) -> bool {
        self.is_running(&host_key(addr))
    }

    /// Whether a pass runs now for any PS4.
    pub fn any_running(&self) -> bool {
        !self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    /// How this PS4's last pass went.
    pub fn last_pass(&self, addr: &str) -> Option<Pass> {
        self.lock()
            .consoles
            .get(&host_key(addr))
            .and_then(|c| c.last.clone())
    }

    fn is_running(&self, key: &str) -> bool {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(key)
    }

    /// Starts the scheduler (once).
    pub fn start(self: &Arc<Self>, st: AppState) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(me.tick).await;
                me.tick_once(&st).await;
            }
        });
    }

    /// One look: every PS4 whose pass is due gets one.
    async fn tick_once(self: &Arc<Self>, st: &AppState) {
        let s = self.settings();
        if !s.enabled {
            return;
        }
        let now = crate::logs::now_ms();
        let interval_ms = u64::from(clamp_interval(s.interval_minutes)) * 60_000;
        for addr in s.consoles {
            let key = host_key(&addr);
            if self.is_running(&key) {
                continue;
            }
            let last = self.lock().consoles.get(&key).cloned().unwrap_or_default();
            let failed = last.last.as_ref().is_some_and(|p| p.error.is_some());
            let wait = if failed {
                RETRY_MS.min(interval_ms)
            } else {
                interval_ms
            };
            // (A pass in the future: the clock was ahead then, and says nothing now.)
            let mut due = last.last_pass_ms > now || now - last.last_pass_ms >= wait;
            let mut trigger = "interval";
            if s.when_seen || s.when_closed {
                let up = (self.probe)(addr.clone()).await;
                let was = self
                    .seen
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key.clone(), up);
                // Back on the network: it was off (or not looked at since the engine started).
                if s.when_seen && up && was != Some(true) && !due {
                    due = true;
                    trigger = "auto";
                }
                if s.when_closed && !due && up && self.game_closed(st, &addr, &key).await {
                    due = true;
                    trigger = "closed";
                }
            }
            if due && !crate::falls_asleep::resting(&addr).await {
                self.spawn_pass_with(st.clone(), addr, trigger, None);
            }
        }
    }

    /// Whether a game closed on this PS4 since the last look (asked at most every [`LOOK`]), and
    /// nothing is open on it now: its saves are written, and can be copied.
    async fn game_closed(&self, st: &AppState, addr: &str, key: &str) -> bool {
        let lock = || self.open.lock().unwrap_or_else(|e| e.into_inner());
        // One that does not say (an older helper, or one that has not let this device in) is
        // asked seldom: each try is one more request at its door.
        let again = |o: &Open| match o.titles {
            Some(_) => self.look,
            None => self.look * LOOK_LESS,
        };
        if lock().get(key).is_some_and(|o| o.at.elapsed() < again(o)) {
            return false;
        }
        let Some(c) = &st.client else { return false };
        let titles = crate::console_tools::running_titles(st, c, addr).await.ok();
        let nothing_open = titles.is_some() && !game_open(c, addr).await;
        let mut all = lock();
        // What ran before an answer that did not come says nothing about what closed: the next
        // check by time takes it.
        let closed = all.get(key).is_some_and(|o| {
            let gone = match (&o.titles, &titles) {
                (Some(before), Some(now)) => !before.is_subset(now),
                _ => false,
            };
            o.closed || gone
        });
        all.insert(
            key.to_string(),
            Open {
                at: std::time::Instant::now(),
                titles,
                closed: closed && !nothing_open,
            },
        );
        closed && nothing_open
    }

    /// Runs a pass for one PS4 in the background. False when one runs there already.
    pub fn spawn_pass(self: &Arc<Self>, st: AppState, addr: String) -> bool {
        self.spawn_pass_with(st, addr, "manual", None)
    }

    /// [`Self::spawn_pass`], saying why (`manual`, `interval`, `auto`, `closed`, `continue`,
    /// `retry`) and, for a Retry, only for these units.
    pub fn spawn_pass_with(
        self: &Arc<Self>,
        st: AppState,
        addr: String,
        trigger: &str,
        only: Option<HashSet<String>>,
    ) -> bool {
        let key = host_key(&addr);
        if !self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone())
        {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), cancel.clone());
        let me = self.clone();
        let trigger = trigger.to_string();
        tokio::spawn(async move {
            let pass = me.pass(&st, &addr, &trigger, only.as_ref(), &cancel).await;
            if me.settings().notice {
                if let (Some(text), Some(c)) = (notice(&pass), &st.client) {
                    crate::messages::show(c, &addr, &text).await;
                }
            }
            if let Some(why) = me.newly_failed(&key, &trigger, &pass) {
                crate::events::notify("warn", "save_backup_failed", Some(&addr), &why);
                let why = failure(&pass).unwrap_or(why);
                st.alerts
                    .tell(crate::alerts::What::BackupFailed, &addr, "", &why);
            } else if let Some(count) = backed_up(&pass) {
                st.alerts
                    .tell(crate::alerts::What::BackupDone, &addr, "", &count);
            }
            {
                let mut stored = me.lock();
                let c = stored.consoles.entry(key.clone()).or_default();
                c.last_pass_ms = pass.at_ms;
                c.last = Some(pass);
            }
            me.save();
            me.cancels
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
            me.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
        });
        true
    }

    /// What to say of a pass that failed and was not started by hand: only of the first in a row.
    /// A PS4 that is off, or went off meanwhile, says nothing about its backups, neither way.
    fn newly_failed(&self, key: &str, trigger: &str, p: &Pass) -> Option<String> {
        let away = |why: Option<&str>| why.is_some_and(crate::transfers::went_away);
        if away(p.reason.as_deref()) || p.waiting.iter().any(|w| away(w["why"].as_str())) {
            return None;
        }
        let why = failure(p);
        let mut stored = self.lock();
        let c = stored.consoles.entry(key.to_string()).or_default();
        let Some(why) = why else {
            c.failing = false;
            return None;
        };
        if c.failing || matches!(trigger, "manual" | "continue" | "retry") {
            return None;
        }
        c.failing = true;
        Some(format!("the automatic save backup failed: {why}"))
    }

    /// One pass: what changed is backed up, old versions past `keep` go. `only`: just these
    /// units (`<title id>`, `<user>/<title id>`, `folder:<path>`), for a Retry.
    async fn pass(
        &self,
        st: &AppState,
        addr: &str,
        trigger: &str,
        only: Option<&HashSet<String>>,
        cancel: &AtomicBool,
    ) -> Pass {
        let key = host_key(addr);
        let mut out = Pass::default();
        let run_id = self.run_start(&key, trigger);
        let Some(c) = st.client.clone() else {
            out.at_ms = crate::logs::now_ms();
            out.error = Some("the engine has no data folder, so it cannot reach the helper".into());
            out.reason = Some("internal".into());
            self.run_end(&run_id, "stopped", Some(("internal", out.error.clone())));
            return out;
        };
        let titles = match list_saves(&c, addr).await {
            Ok(t) => t,
            Err(e) => {
                let f = ps4upload_ava1::classify(&e);
                out.at_ms = crate::logs::now_ms();
                out.error = Some(f.message.clone());
                out.reason = Some(f.reason.to_string());
                self.run_update(&run_id, |r| {
                    r.unreached.insert(key.clone(), f.message.clone());
                });
                self.run_end(&run_id, "stopped", Some(("console_gone", Some(f.message))));
                return out;
            }
        };
        let mut runs = what_runs(&c, addr, saves::COPY_WAITS).await;
        // Which PS4 answers at this address now.
        let ps4 = c.session(addr).await.ok().map(|s| ps4_id(&s.peer_key()));
        if let Some(id) = &ps4 {
            self.lock().consoles.entry(key.clone()).or_default().ps4_id = Some(id.clone());
        }
        let ps4 = ps4.as_deref();
        // Asked for each game: a restore can begin while the games before it are copied.
        let being_restored = |tid: &str| {
            titles_being_written(&st.transfers.list(), addr).contains(tid)
                || crate::save_pairs::titles_under_way(st.data_dir.as_deref(), addr)
                    .iter()
                    .any(|t| t == tid)
        };
        let dir = self.dir(st.data_dir.as_deref());
        let settings = self.settings();
        let keep = settings.keep.clamp(1, 50);
        let server = settings.server.clone();
        let drive = Some(settings.console_drive.clone()).filter(|d| saves_extra::drive_ok(d));
        let by_user = settings.layout == LAYOUT_BY_USER;
        let names = if by_user {
            user_names(&c, addr).await
        } else {
            HashMap::new()
        };
        let games: HashMap<String, String> = if by_user && settings.game_names {
            crate::games::installed(st, &c, addr)
                .await
                .map(|g| g.into_iter().map(|g| (g.title_id, g.name)).collect())
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        let known = self
            .lock()
            .consoles
            .get(&key)
            .map(|c| c.titles.clone())
            .unwrap_or_default();
        // What is backed up as one: a game's saves (by game), or one user's saves of a game (by
        // user).
        let mut units: BTreeMap<String, Unit> = BTreeMap::new();
        for Listed { t, files, unread } in titles {
            let unit = if by_user {
                format!("{}/{}", t.user, t.title_id)
            } else {
                t.title_id.clone()
            };
            let u = units.entry(unit.clone()).or_insert_with(|| Unit {
                tid: t.title_id.clone(),
                user: by_user.then(|| t.user.clone()),
                title_dir: if by_user {
                    // A name the PS4 did not give this time (a list that failed) moves nothing:
                    // everything would be copied once more, beside the versions there are.
                    let (user, game) = (names.get(&t.user), games.get(&t.title_id));
                    let before = |part| folder_before(&known, &dir, &t, part);
                    dir.join(
                        user.is_none()
                            .then(|| before(0))
                            .flatten()
                            .unwrap_or_else(|| user_folder(&t.user, user)),
                    )
                    .join(
                        (settings.game_names && game.is_none())
                            .then(|| before(1))
                            .flatten()
                            .unwrap_or_else(|| title_folder(&t.title_id, game)),
                    )
                } else {
                    dir.join(&t.title_id)
                },
                saves_of: Vec::new(),
                files: Vec::new(),
                size: 0,
                unread: None,
            });
            u.unread = u.unread.take().or(unread);
            u.files
                .extend(files.into_iter().map(|f| format!("{}/{f}", t.user)));
            u.size += t.size;
            u.saves_of.push(t);
        }
        let mut titles = known;
        // The units that need a backup are the run's rows, with the folders.
        let mut todo = Vec::new();
        for (name, mut u) in units {
            if only.is_some_and(|o| !o.contains(&name)) {
                continue;
            }
            u.files.sort();
            let fp = fingerprint(&u.files);
            if u.unread.is_none()
                && titles
                    .get(&name)
                    .is_some_and(|t| t.holds(&fp, &u.title_dir))
            {
                out.unchanged += 1;
                // The copies elsewhere still go where they are missing.
                todo.push((name, u, fp, false));
            } else {
                todo.push((name, u, fp, true));
            }
        }
        self.run_update(&run_id, |r| {
            for (name, u, _, changed) in &todo {
                if !changed {
                    continue;
                }
                r.items.push(saves_extra::RunItem {
                    id: format!("{key}|{name}"),
                    host: key.clone(),
                    kind: "ps4".into(),
                    title_id: u.tid.clone(),
                    user_id: u
                        .user
                        .as_deref()
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .unwrap_or(0),
                    path: name.clone(),
                    size: u.size,
                    step: step::WAITING.into(),
                    ..Default::default()
                });
            }
            for f in &settings.folders {
                let name = format!("folder:{f}");
                if only.is_some_and(|o| !o.contains(&name)) {
                    continue;
                }
                r.items.push(saves_extra::RunItem {
                    id: format!("{key}|{name}"),
                    host: key.clone(),
                    kind: "folder".into(),
                    path: f.clone(),
                    step: step::WAITING.into(),
                    ..Default::default()
                });
            }
        });
        let mut copy = saves_extra::ConsoleCopy::default();
        // A copy to the drive failed in this pass: older versions are not tried as well.
        let mut drive_down = false;
        let mut stopped = false;
        for (name, u, fp, changed) in todo {
            if cancel.load(Ordering::Relaxed) {
                stopped = true;
                break;
            }
            let tid = u.tid.clone();
            let row = format!("{key}|{name}");
            // Asked again for each: a pass of many games takes a while.
            if changed {
                runs = runs.again(&c, addr).await;
            }
            let title_dir = u.title_dir.clone();
            let mut done = None;
            let mut made: Option<PathBuf> = None;
            if !changed {
                // Unchanged: nothing to copy here.
            } else if being_restored(&tid) {
                // A restore is half-way: one save's key is there and its image still on the way.
                // A copy taken now would be of a save that never was, and would push out a
                // version that was. The next pass takes it.
                ps4upload_core::clog!(
                    Info,
                    "saves",
                    "automatic backup of {addr}: {tid} waits, its saves are being restored"
                );
                self.item_step(
                    &run_id,
                    &row,
                    step::SKIPPED,
                    Some("its saves are being restored"),
                );
            } else if let Some((why, step, words)) = runs.in_the_way() {
                out.waiting.push(json!({ "title_id": tid, "why": why }));
                self.item_step(&run_id, &row, step, Some(words));
            } else if let Some(msg) = &u.unread {
                out.waiting
                    .push(json!({ "title_id": tid, "why": "unreadable", "error": msg }));
                self.item_step(&run_id, &row, step::FAILED, Some(msg));
                continue;
            } else {
                self.item_step(&run_id, &row, step::READING, None);
                let before = autos(&title_dir, &key, ps4).into_iter().next();
                let stamp = saves::chrono_like_stamp();
                let folder = match &u.user {
                    Some(user) => title_dir.join(format!("{stamp}-{user}{AUTO_SUFFIX}")),
                    None => title_dir.join(format!("{stamp}{AUTO_SUFFIX}")),
                };
                let result =
                    saves::backup_titles(&c, addr, &tid, &u.saves_of, &folder, &stamp).await;
                let (files, bytes) = match result {
                    Ok(v) => v,
                    Err((_, reason, msg)) => {
                        if crate::transfers::went_away(reason) {
                            runs = Runs::Unsaid;
                        }
                        out.waiting
                            .push(json!({ "title_id": tid, "why": reason, "error": msg }));
                        self.item_step(&run_id, &row, step::FAILED, Some(&msg));
                        continue;
                    }
                };
                // A game opened meanwhile may have been writing them: such a copy is not kept,
                // the next pass takes them.
                runs = what_runs(&c, addr, saves::COPY_WAITS).await;
                if let Some((why, step, words)) = runs.in_the_way() {
                    let _ = std::fs::remove_dir_all(&folder);
                    out.waiting.push(json!({ "title_id": tid, "why": why }));
                    self.item_step(&run_id, &row, step, Some(words));
                    continue;
                }
                // Nor is one of a save that a restore began to write meanwhile.
                if being_restored(&tid) {
                    let _ = std::fs::remove_dir_all(&folder);
                    let words = "its saves are being restored";
                    self.item_step(&run_id, &row, step::SKIPPED, Some(words));
                    continue;
                }
                if let Some(id) = ps4 {
                    mark_ps4(&folder, id);
                }
                // The same saves as the version before: that one stays and this copy goes, so
                // copies of one save never push out older ones.
                let same = match before.map(|v| PathBuf::from(v.folder)) {
                    Some(old) => {
                        let new = folder.clone();
                        tokio::task::spawn_blocking(move || {
                            (same_saves(&old, &new).unwrap_or(false)
                                && std::fs::remove_dir_all(&new).is_ok())
                            .then_some(old)
                        })
                        .await
                        .ok()
                        .flatten()
                    }
                    None => None,
                };
                let kept = match same {
                    Some(old) => {
                        out.unchanged += 1;
                        old
                    }
                    None => {
                        done = Some(json!({
                            "title_id": tid,
                            "folder": folder.display().to_string(),
                            "files": files,
                            "bytes": bytes,
                        }));
                        crate::save_moments::note_then(
                            st,
                            addr,
                            &tid,
                            &u.saves_of,
                            &folder,
                            || prune(&title_dir, &key, ps4, keep, Some(&folder)),
                        )
                        .await;
                        made = Some(folder.clone());
                        folder
                    }
                };
                self.item_dest(&run_id, &row, "local", step::VERIFIED, None, Some(&kept));
                self.item_step(&run_id, &row, step::VERIFIED, None);
                let t = titles.entry(name.clone()).or_default();
                t.fp = fp;
                t.folder = kept.display().to_string();
            }
            // The copy on the PS4 drive: each new version, then the newest `keep` kept there. One
            // that did not get there before (the drive was out, or full) goes now.
            let missed = titles
                .get(&name)
                .map(|t| PathBuf::from(&t.folder))
                .filter(|f| made.is_none() && runs == Runs::Nothing && !drive_down && f.is_dir());
            if let (Some(drive), Some(folder)) = (&drive, made.as_ref().or(missed.as_ref())) {
                self.item_dest(&run_id, &row, "drive", step::COPYING, None, None);
                match saves_extra::copy_to_drive(&c, addr, drive, &dir, folder).await {
                    Ok(n) => {
                        self.item_dest(&run_id, &row, "drive", step::VERIFIED, None, None);
                        if n > 0 {
                            copy.copied += 1;
                            let mine =
                                |console: &str, id: Option<&str>| is_of(console, id, &key, ps4);
                            saves_extra::prune_drive(&c, addr, drive, &dir, folder, keep, mine)
                                .await;
                        }
                    }
                    Err(e) => {
                        drive_down = true;
                        copy.failed += 1;
                        copy.note.get_or_insert(e.clone());
                        self.item_dest(&run_id, &row, "drive", step::FAILED, Some(&e), None);
                    }
                }
            } else if drive.is_some() && changed {
                copy.skipped += 1;
            }
            // The copy on the server never fails the local backup: a version that did not get
            // there is sent again by the next pass.
            let sent = match (&server, titles.get_mut(&name)) {
                (Some(target), Some(t)) => {
                    send_missing(target, &key, ps4, &tid, &title_dir, t).await
                }
                _ => None,
            };
            if changed {
                match &sent {
                    Some(s) if s["ok"] == json!(false) => {
                        let e = s["error"].as_str().unwrap_or("not sent");
                        self.item_dest(&run_id, &row, "share", step::FAILED, Some(e), None);
                    }
                    Some(_) => self.item_dest(&run_id, &row, "share", step::VERIFIED, None, None),
                    None if server.is_some() => {
                        self.item_dest(&run_id, &row, "share", step::SKIPPED, None, None)
                    }
                    None => {}
                }
            }
            match (done, sent) {
                (Some(mut done), sent) => {
                    if let Some(sent) = sent {
                        done["server"] = sent;
                    }
                    out.backed_up.push(done);
                }
                (None, Some(sent)) if sent["ok"] == json!(false) => out
                    .waiting
                    .push(json!({ "title_id": tid, "why": "server", "error": sent["error"] })),
                _ => {}
            }
        }
        // The console folders, zipped when something in them changed.
        if !stopped {
            let label = saves_extra::console_label(ps4, addr);
            for f in &settings.folders {
                let name = format!("folder:{f}");
                if only.is_some_and(|o| !o.contains(&name)) {
                    continue;
                }
                if cancel.load(Ordering::Relaxed) {
                    stopped = true;
                    break;
                }
                let row = format!("{key}|{name}");
                runs = runs.again(&c, addr).await;
                if let Some((_, step, words)) = runs.in_the_way() {
                    self.item_step(&run_id, &row, step, Some(words));
                    continue;
                }
                self.folder_backup(
                    &c,
                    addr,
                    &key,
                    &label,
                    &dir,
                    f,
                    keep,
                    drive.as_deref(),
                    &run_id,
                    &row,
                    &mut copy,
                )
                .await;
            }
        }
        if drive.is_some() {
            copy.at = crate::logs::now_ms();
            self.lock().console_copy = copy;
        }
        self.lock().consoles.entry(key).or_default().titles = titles;
        out.at_ms = crate::logs::now_ms();
        if stopped {
            self.run_end(&run_id, "cancelled", Some(("cancelled", None)));
        } else {
            self.run_end(&run_id, "done", None);
        }
        ps4upload_core::clog!(
            Info,
            "saves",
            "automatic backup of {addr}: {} backed up, {} unchanged, {} waiting",
            out.backed_up.len(),
            out.unchanged,
            out.waiting.len()
        );
        out
    }

    /// One console folder: zipped into the backup folder when it changed, then copied to the PS4
    /// drive.
    #[allow(clippy::too_many_arguments)]
    async fn folder_backup(
        &self,
        c: &Client,
        addr: &str,
        key: &str,
        label: &str,
        dir: &Path,
        path: &str,
        keep: u32,
        drive: Option<&str>,
        run_id: &str,
        row: &str,
        copy: &mut saves_extra::ConsoleCopy,
    ) {
        self.item_step(run_id, row, step::READING, None);
        let files = match saves_extra::console_files(c, addr, path).await {
            Ok(f) => f,
            Err(e) => {
                self.item_step(run_id, row, step::FAILED, Some(&e));
                return;
            }
        };
        // Nothing in it any more (the app that filled it was removed): a zip of nothing would be
        // the newest version, and push out the last one that holds something.
        if files.is_empty() {
            let why = "the folder is empty on the PS4";
            self.item_step(run_id, row, step::SKIPPED, Some(why));
            return;
        }
        let size: u64 = files.iter().map(|f| f.1).sum();
        self.run_update(run_id, |r| {
            if let Some(it) = r.item(row) {
                it.size = size;
            }
        });
        let at = dir
            .join(saves_extra::FOLDERS)
            .join(label)
            .join(saves_extra::folder_key(path));
        let fp = saves_extra::folder_fingerprint(&files);
        let newest = saves_extra::folder_backups(&at)
            .into_iter()
            .find(|b| b.tag.is_none());
        let same = self
            .lock()
            .consoles
            .get(key)
            .and_then(|c| c.folders.get(path).cloned())
            .is_some_and(|f| f == fp)
            && newest.is_some();
        let zip = if same {
            self.item_dest(run_id, row, "local", step::SKIPPED, None, None);
            newest.map(|b| at.join(b.file))
        } else {
            let stamp = saves_extra::zip_stamp(&saves::chrono_like_stamp());
            let zip = at.join(format!("{stamp}.zip"));
            match saves_extra::zip_folder(c, addr, path, &files, &zip).await {
                Ok(_) => {
                    saves_extra::prune_folder_backups(&at, keep, &zip);
                    self.lock()
                        .consoles
                        .entry(key.to_string())
                        .or_default()
                        .folders
                        .insert(path.to_string(), fp);
                    self.item_dest(run_id, row, "local", step::VERIFIED, None, Some(&zip));
                    Some(zip)
                }
                Err(e) => {
                    self.item_dest(run_id, row, "local", step::FAILED, Some(&e), None);
                    self.item_step(run_id, row, step::FAILED, Some(&e));
                    return;
                }
            }
        };
        if let (Some(drive), Some(zip)) = (drive, &zip) {
            let there = format!(
                "{drive}/{}/{}/{label}/{}",
                saves_extra::DRIVE_DIR,
                saves_extra::FOLDERS,
                saves_extra::folder_key(path)
            );
            self.item_dest(run_id, row, "drive", step::COPYING, None, None);
            match saves_extra::zip_to_drive(c, addr, &there, zip, keep).await {
                Ok(new) => {
                    copy.copied += u32::from(new);
                    self.item_dest(run_id, row, "drive", step::VERIFIED, None, None);
                }
                Err(e) => {
                    copy.failed += 1;
                    copy.note.get_or_insert(e.clone());
                    self.item_dest(run_id, row, "drive", step::FAILED, Some(&e), None);
                }
            }
        }
        self.item_step(run_id, row, step::VERIFIED, None);
    }

    // ── The record of the runs ──

    /// Starts a run's record; returns its id.
    fn run_start(&self, host: &str, trigger: &str) -> String {
        let now = crate::logs::now_ms();
        let id = format!("{host}-{now}");
        let mut s = self.lock();
        s.runs.push(saves_extra::Run {
            id: id.clone(),
            host: host.to_string(),
            which: "local".into(),
            trigger: trigger.to_string(),
            started_at: now,
            updated_at: now,
            state: "running".into(),
            ..Default::default()
        });
        let extra = s.runs.len().saturating_sub(saves_extra::RUNS_KEPT);
        s.runs.drain(..extra);
        id
    }

    fn run_update(&self, id: &str, f: impl FnOnce(&mut saves_extra::Run)) {
        let mut s = self.lock();
        if let Some(r) = s.runs.iter_mut().find(|r| r.id == id) {
            f(r);
            r.updated_at = crate::logs::now_ms();
        }
    }

    fn run_end(&self, id: &str, state: &str, why: Option<(&str, Option<String>)>) {
        self.run_update(id, |r| {
            r.state = state.to_string();
            r.ended_at = crate::logs::now_ms();
            if let Some((code, reason)) = why {
                r.reason_code = Some(code.to_string());
                r.reason = reason;
            }
        });
    }

    fn item_step(&self, run: &str, row: &str, to: &str, error: Option<&str>) {
        self.run_update(run, |r| {
            if let Some(it) = r.item(row) {
                it.step = to.to_string();
                it.error = error.map(String::from);
                if to == step::READING {
                    it.tries += 1;
                }
            }
        });
    }

    fn item_dest(
        &self,
        run: &str,
        row: &str,
        place: &str,
        to: &str,
        error: Option<&str>,
        file: Option<&Path>,
    ) {
        self.run_update(run, |r| {
            if let Some(it) = r.item(row) {
                let d = it.dests.entry(place.to_string()).or_default();
                d.step = to.to_string();
                d.error = error.map(String::from);
                if let Some(f) = file {
                    d.file = Some(f.display().to_string());
                }
                if to == step::COPYING {
                    d.tries += 1;
                }
            }
        });
    }

    /// The last run (any PS4's).
    pub fn last_run(&self) -> Option<saves_extra::Run> {
        self.lock().runs.last().cloned()
    }

    /// `{run, summary, history, now}`.
    pub fn runs_json(&self) -> Value {
        let runs = self.lock().runs.clone();
        let last = runs.last();
        json!({
            "run": last,
            "summary": last.map(saves_extra::Run::summary),
            "history": runs.iter().rev().map(saves_extra::Run::summary).collect::<Vec<_>>(),
            "now": crate::logs::now_ms(),
        })
    }

    /// `{host, summary, now}` of a run that runs, else of the last one (nulls before the first).
    pub fn last_run_json(&self) -> Value {
        let last = {
            let s = self.lock();
            let running = s.runs.iter().rev().find(|r| r.state == "running");
            running.or(s.runs.last()).cloned()
        };
        json!({
            "host": last.as_ref().map(|r| r.host.clone()),
            "summary": last.as_ref().map(saves_extra::Run::summary),
            "now": crate::logs::now_ms(),
        })
    }

    /// Asks every running pass to stop after the game it is on. Whether one was running.
    pub fn cancel_all(&self) -> bool {
        let cancels = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        for c in cancels.values() {
            c.store(true, Ordering::Relaxed);
        }
        !cancels.is_empty()
    }

    /// The name a PS4's folder backups are kept under: its id, as its last pass saw it, or its
    /// address.
    pub async fn label_of(&self, st: &AppState, addr: &str) -> String {
        let known = self
            .lock()
            .consoles
            .get(&host_key(addr))
            .and_then(|c| c.ps4_id.clone());
        let id = match known {
            Some(id) => Some(id),
            None => match &st.client {
                Some(c) => c.session(addr).await.ok().map(|s| ps4_id(&s.peer_key())),
                None => None,
            },
        };
        saves_extra::console_label(id.as_deref(), addr)
    }
}

/// What one backup copies as a whole.
struct Unit {
    tid: String,
    /// By user: whose saves.
    user: Option<String>,
    title_dir: PathBuf,
    saves_of: Vec<TitleSaves>,
    files: Vec<String>,
    size: u64,
    /// Why a part of it can't be read: then there is no backup of it, and the run says so.
    unread: Option<String>,
}

/// The users' names on the PS4, by their folder (`10000001`).
async fn user_names(c: &Client, addr: &str) -> HashMap<String, String> {
    let asked = crate::folder_zip::waiting(saves::COPY_WAITS, || {
        c.call(
            addr,
            ps4upload_ava1::gen::METHOD_USER_LIST,
            b"{}",
            Duration::from_secs(15),
        )
    });
    let Ok((body, _)) = asked.await else {
        return HashMap::new();
    };
    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
    v["users"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let id = u["user_id"].as_u64()?;
            let name = u["name"].as_str()?.trim();
            (!name.is_empty()).then(|| (format!("{id:08x}"), name.to_string()))
        })
        .collect()
}

/// By user: the name of the folder in `dir` that holds this user's backups (`part` 0), or of the one
/// in it that holds this game's (1), as this PS4's last backups went; the last one's first.
fn folder_before(
    known: &BTreeMap<String, TitleState>,
    dir: &Path,
    t: &TitleSaves,
    part: usize,
) -> Option<String> {
    let of_user = format!("{}/", t.user);
    let last = known
        .iter()
        .filter(|(unit, _)| unit.starts_with(&of_user))
        .filter(|(unit, _)| part == 0 || unit[of_user.len()..] == *t.title_id)
        .filter_map(|(_, s)| {
            let rel = Path::new(&s.folder).strip_prefix(dir).ok()?;
            let parts: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
            let [user, game, version] = parts.as_slice() else {
                return None;
            };
            let its = [user, game][part];
            Some((version.to_string(), its.to_string()))
        })
        .max()?;
    Some(last.1)
}

/// Characters a folder name can't hold, made plain; at most 60 characters.
fn plain_part(s: &str) -> String {
    let out: String = s
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(60)
        .collect();
    out.trim().trim_end_matches('.').trim().to_string()
}

/// A user's folder, by user: `<name>_<user>` (`Alex_10000001`), or `User_<user>`.
pub fn user_folder(user: &str, name: Option<&String>) -> String {
    let name = name.map(|n| plain_part(n)).filter(|n| !n.is_empty());
    format!("{}_{user}", name.as_deref().unwrap_or("User"))
}

/// A game's folder, by user: `CUSA12345`, or `CUSA12345 - <name>` with the game's name.
pub fn title_folder(tid: &str, name: Option<&String>) -> String {
    match name.map(|n| plain_part(n)).filter(|n| !n.is_empty()) {
        Some(n) => format!("{tid} - {n}"),
        None => tid.to_string(),
    }
}

/// The title id a game's folder is for: `CUSA12345` or `CUSA12345 - Name`.
pub fn title_of_folder(name: &str) -> Option<&str> {
    let tid = name.get(..9)?;
    (crate::games::title_id_ok(tid) && (name.len() == 9 || name[9..].starts_with(" - ")))
        .then_some(tid)
}

/// Whether a folder in the backup folder is a user's, by user: `<name>_<8 hex>`.
pub fn is_user_folder(name: &str) -> bool {
    name.rsplit_once('_')
        .is_some_and(|(n, u)| !n.is_empty() && saves::is_user_dir(u))
}

/// The games whose saves an upload that has not ended writes on this PS4 (a restore: each save's
/// two files go one after the other).
fn titles_being_written(transfers: &[crate::transfers::View], addr: &str) -> HashSet<String> {
    use crate::transfers::State as T;
    let host = host_key(addr);
    transfers
        .iter()
        .filter(|t| matches!(t.state, T::Queued | T::Running | T::Paused))
        .filter(|t| host_key(&t.addr) == host)
        .filter_map(|t| {
            let mut parts = t.dest.strip_prefix(saves::HOME)?.split('/').skip(1);
            let (user, savedata, tid) = (parts.next()?, parts.next()?, parts.next()?);
            (saves::is_user_dir(user) && savedata == "savedata").then(|| tid.to_string())
        })
        .collect()
}

/// Why a pass failed, or the first of what it could not back up. None: nothing failed (saves that
/// wait for a game to close did not).
pub(crate) fn failure(p: &Pass) -> Option<String> {
    if p.error.is_some() || p.reason.is_some() {
        return p.error.clone().or_else(|| p.reason.clone());
    }
    let w = p.waiting.iter().find(|w| w["why"] != "game_open")?;
    let text = |k: &str| w[k].as_str().filter(|t| !t.is_empty());
    let why = text("error").or(text("why")).unwrap_or("unknown");
    Some(match text("title_id") {
        Some(t) => format!("{t}: {why}"),
        None => why.to_string(),
    })
}

/// How many games a pass that went well backed up, of how many that needed it ("2/3": one waits
/// for its game to close). None: nothing new, or something failed.
fn backed_up(p: &Pass) -> Option<String> {
    let n = p.backed_up.len();
    (n > 0 && failure(p).is_none()).then(|| format!("{n}/{}", n + p.waiting.len()))
}

/// What the PS4 shows when a check ends. None when there is nothing to say there: the PS4 could not
/// be asked, or a game is open and its saves wait.
pub fn notice(p: &Pass) -> Option<String> {
    let games = |n: usize| {
        if n == 1 {
            "1 game".to_string()
        } else {
            format!("{n} games")
        }
    };
    if p.reason.is_some() || p.error.is_some() {
        return Some("PS4Upload: the save backup failed".into());
    }
    let failed = p.waiting.iter().filter(|w| w["why"] != "game_open").count();
    let waiting = p.waiting.len() - failed;
    Some(match (p.backed_up.len(), failed, waiting) {
        (0, 0, 0) => "PS4Upload: save backup checked, no new changes".into(),
        (n, 0, 0) => format!("PS4Upload: saves of {} backed up", games(n)),
        (0, 0, _) => return None,
        (n, 0, w) => format!(
            "PS4Upload: saves of {} backed up, {} waiting until the game is closed",
            games(n),
            games(w)
        ),
        (0, f, _) => format!("PS4Upload: the save backup of {} failed", games(f)),
        (n, f, _) => format!(
            "PS4Upload: saves of {} backed up, {} failed",
            games(n),
            games(f)
        ),
    })
}

pub fn clamp_interval(m: u32) -> u32 {
    m.clamp(*INTERVAL_MINUTES.start(), *INTERVAL_MINUTES.end())
}

/// Sends the automatic versions in `title_dir` that are not on the server yet, newest first.
/// None when all are there.
async fn send_missing(
    target: &crate::saves_server::ServerTarget,
    console_key: &str,
    ps4: Option<&str>,
    title_id: &str,
    title_dir: &Path,
    t: &mut TitleState,
) -> Option<Value> {
    if t.server.as_ref() != Some(target) {
        t.server = Some(target.clone());
        t.sent.clear();
    }
    let name = |f: &str| {
        Path::new(f)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let folders: Vec<String> = autos(title_dir, console_key, ps4)
        .into_iter()
        .map(|v| v.folder)
        .collect();
    t.sent.retain(|s| folders.iter().any(|f| name(f) == *s));
    let (mut any, mut files, mut bytes) = (false, 0, 0);
    for f in &folders {
        if t.sent.contains(&name(f)) {
            continue;
        }
        any = true;
        match crate::saves_server::send(target, console_key, title_id, Path::new(f)).await {
            Ok((n, b)) => {
                t.sent.push(name(f));
                files += n;
                bytes += b;
            }
            Err(e) => return Some(json!({ "ok": false, "error": e })),
        }
    }
    any.then(|| json!({ "ok": true, "files": files, "bytes": bytes }))
}

/// Whether two backup folders hold the same saves, byte for byte.
fn same_saves(a: &Path, b: &Path) -> std::io::Result<bool> {
    let list = |dir: &Path| -> std::io::Result<Vec<(PathBuf, u64)>> {
        let mut out = Vec::new();
        for u in std::fs::read_dir(dir)? {
            let u = u?;
            if !u.file_type()?.is_dir() || !saves::is_user_dir(&u.file_name().to_string_lossy()) {
                continue;
            }
            for f in saves::restorable_files(&u.path()) {
                let name = f.file_name().unwrap_or_default().to_os_string();
                out.push((Path::new(&u.file_name()).join(name), f.metadata()?.len()));
            }
        }
        out.sort();
        Ok(out)
    };
    let files = list(a)?;
    if files.is_empty() || files != list(b)? {
        return Ok(false);
    }
    for (f, _) in files {
        if !same_file(&a.join(&f), &b.join(&f))? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    loop {
        x.clear();
        y.clear();
        (&mut a).take(1 << 20).read_to_end(&mut x)?;
        (&mut b).take(1 << 20).read_to_end(&mut y)?;
        if x != y {
            return Ok(false);
        }
        if x.is_empty() {
            return Ok(true);
        }
    }
}

/// FNV-1a over the sorted file lines: the same saves give the same text on every engine.
pub fn fingerprint(lines: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for l in lines {
        for b in l.bytes().chain(std::iter::once(b'\n')) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// One user's saves of a game as a run finds them.
struct Listed {
    t: TitleSaves,
    /// Its files as `name:size:mtime` lines.
    files: Vec<String>,
    /// Why its folder can't be read, when it can't: `t` has no saves then.
    unread: Option<String>,
}

/// Every user's saves on the PS4. What the PS4 can name but not look at (a failing drive) counts as
/// what its name says: a file fails when it is read, and a game's folder that can't be read is listed
/// as such, so that the other games are still backed up.
async fn list_saves(c: &Client, addr: &str) -> Result<Vec<Listed>, ava1::Ava1Error> {
    use ps4upload_ava1::gen::{ENTRY_DIR, ENTRY_FILE, ENTRY_UNKNOWN};
    use saves::list_entries as ls;
    let mut out = Vec::new();
    for user in ls(c, addr, saves::HOME).await? {
        if !matches!(user.kind, ENTRY_DIR | ENTRY_UNKNOWN) || !saves::is_user_dir(&user.name) {
            continue;
        }
        let root = format!("{}/{}/savedata", saves::HOME, user.name);
        let titles = match ls(c, addr, &root).await {
            Ok(t) => t,
            Err(e) if crate::is_missing(&e) => continue,
            Err(e) => return Err(e),
        };
        for t in titles {
            if !matches!(t.kind, ENTRY_DIR | ENTRY_UNKNOWN) || !crate::games::title_id_ok(&t.name) {
                continue;
            }
            let at = format!("{root}/{}", t.name);
            let (files, unread) = match ls(c, addr, &at).await {
                Ok(f) => (f, None),
                Err(e) if crate::is_missing(&e) => continue,
                Err(e @ ava1::Ava1Error::Refused { .. }) => {
                    let why = ps4upload_ava1::classify(&e).message;
                    (Vec::new(), Some(format!("{at}: {why}")))
                }
                Err(e) => return Err(e),
            };
            let files: Vec<_> = files
                .into_iter()
                .filter(|f| matches!(f.kind, ENTRY_FILE | ENTRY_UNKNOWN))
                .collect();
            let grouped = saves::saves_in(&files);
            if grouped.is_empty() && unread.is_none() {
                continue;
            }
            let lines = files
                .iter()
                .map(|f| format!("{}:{}:{}", f.name, f.size, f.mtime.unwrap_or(0)))
                .collect();
            out.push(Listed {
                t: TitleSaves {
                    size: grouped.iter().map(|s| s.size).sum(),
                    mtime: saves::newest(&grouped),
                    user: user.name.clone(),
                    title_id: t.name.clone(),
                    saves: grouped,
                },
                files: lines,
                unread,
            });
        }
    }
    Ok(out)
}

/// What a PS4 says of what runs on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runs {
    /// Nothing, or its helper can't say (the manual backup doesn't ask either).
    Nothing,
    /// A game or app is open.
    Game,
    /// It did not answer this time, or could not say.
    Unsaid,
}

impl Runs {
    /// The helper's `running`: `null` when the PS4 did not say, which is no "nothing runs".
    fn said(v: &Value) -> Self {
        match v.get("running").and_then(Value::as_bool) {
            Some(true) => Self::Game,
            Some(false) => Self::Nothing,
            None => Self::Unsaid,
        }
    }

    /// Why saves wait, if they do: the pass's reason, the row's step and its words.
    fn in_the_way(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::Nothing => None,
            Self::Game => Some(("game_open", step::SKIPPED, "a game is open")),
            Self::Unsaid => Some(("unreachable", step::FAILED, "the PS4 did not answer")),
        }
    }

    /// Asked again for the next thing of a pass, which takes a while. A game that is open ends the
    /// pass; a PS4 that did not answer is not waited for a second time.
    async fn again(self, c: &Client, addr: &str) -> Self {
        match self {
            Self::Nothing => what_runs(c, addr, saves::COPY_WAITS).await,
            Self::Game => self,
            Self::Unsaid => what_runs(c, addr, Duration::ZERO).await,
        }
    }
}

/// What runs on the PS4; one that does not answer is asked for up to `wait_for`.
async fn what_runs(c: &Client, addr: &str, wait_for: Duration) -> Runs {
    let asked = crate::folder_zip::waiting(wait_for, || {
        c.call(
            addr,
            ps4upload_ava1::gen::METHOD_APP_LIFECYCLE,
            br#"{"op":"running"}"#,
            ps4upload_ava1::CALL_TIMEOUT,
        )
    });
    match asked.await {
        Ok((r, _)) => Runs::said(&serde_json::from_slice::<Value>(&r).unwrap_or_default()),
        Err(e) if ps4upload_ava1::classify(&e).reason == ps4upload_ava1::client::UNSUPPORTED => {
            Runs::Nothing
        }
        Err(_) => Runs::Unsaid,
    }
}

/// Whether something is, or may be, open on the PS4: also when it did not answer.
pub(crate) async fn game_open(c: &Client, addr: &str) -> bool {
    what_runs(c, addr, Duration::ZERO).await != Runs::Nothing
}

/// What a backup folder holds, from its `backup.json` and its files.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Version {
    pub title_id: String,
    pub folder: String,
    /// `20261208-093000` (UTC).
    pub created: String,
    /// Made by the automatic backups (it counts towards `keep`).
    pub auto: bool,
    /// The copy made before a restore.
    pub before_restore: bool,
    /// The name someone gave it (it then stays until someone removes it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The PS4 it came from, as the backup says.
    pub console: String,
    /// Which PS4 that was, whatever its address (from its helper's own key), when the backup
    /// says: two PS4s can have had one address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_id: Option<String>,
    pub users: Vec<String>,
    pub files: u32,
    pub bytes: u64,
}

/// The backups of one game (or every game) in `dir`, newest first: in its game folders, and in
/// its users' folders (by user).
pub fn versions(dir: &Path, title: Option<&str>) -> Vec<Version> {
    let mut out = Vec::new();
    let mut titles: Vec<(PathBuf, String)> = Vec::new();
    let top: Vec<(PathBuf, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.path(), e.file_name().to_string_lossy().into_owned()))
        .collect();
    match title {
        Some(t) => titles.push((dir.join(t), t.to_string())),
        None => titles.extend(
            top.iter()
                .filter(|(_, n)| crate::games::title_id_ok(n))
                .map(|(p, n)| (p.clone(), n.clone())),
        ),
    }
    for (udir, _) in top.iter().filter(|(_, n)| is_user_folder(n)) {
        for e in std::fs::read_dir(udir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(tid) = title_of_folder(&name) {
                if title.is_none_or(|t| t == tid) && e.path().is_dir() {
                    titles.push((e.path(), tid.to_string()));
                }
            }
        }
    }
    for (tdir, tid) in titles {
        versions_of(&tdir, &tid, &mut out);
    }
    out.sort_by(|a, b| b.created.cmp(&a.created).then(b.folder.cmp(&a.folder)));
    out
}

/// The backups in one game's folder.
fn versions_of(tdir: &Path, tid: &str, out: &mut Vec<Version>) {
    let tid = tid.to_string();
    {
        for e in std::fs::read_dir(tdir).into_iter().flatten().flatten() {
            let folder = e.path();
            let manifest = folder.join("backup.json");
            let Ok(text) = std::fs::read(&manifest) else {
                continue;
            };
            let m: Value = serde_json::from_slice(&text).unwrap_or_default();
            let name = e.file_name().to_string_lossy().to_string();
            let (mut users, mut files, mut bytes) = (Vec::new(), 0u32, 0u64);
            for u in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let un = u.file_name().to_string_lossy().to_string();
                if !u.path().is_dir() || !saves::is_user_dir(&un) {
                    continue;
                }
                for f in saves::restorable_files(&u.path()) {
                    files += 1;
                    bytes += f.metadata().map(|m| m.len()).unwrap_or(0);
                }
                users.push(un);
            }
            users.sort();
            out.push(Version {
                title_id: tid.clone(),
                folder: folder.display().to_string(),
                created: m
                    .get("created")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| name.chars().take(15).collect()),
                auto: name.ends_with(AUTO_SUFFIX),
                before_restore: name.ends_with("-before-restore"),
                name: m.get("name").and_then(Value::as_str).map(String::from),
                console: m
                    .get("console")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                console_id: m
                    .get("console_id")
                    .and_then(Value::as_str)
                    .map(String::from),
                users,
                files,
                bytes,
            });
        }
    }
}

/// [`versions`] of several backup folders as one list, newest first.
pub fn versions_in(dirs: &[PathBuf], title: Option<&str>) -> Vec<Version> {
    let mut out: Vec<Version> = Vec::new();
    for d in dirs {
        for v in versions(d, title) {
            if !out.iter().any(|o| o.folder == v.folder) {
                out.push(v);
            }
        }
    }
    out.sort_by(|a, b| b.created.cmp(&a.created).then(b.folder.cmp(&a.folder)));
    out
}

/// Whether a backup that says it is of the PS4 at `console`, with the id `id`, is of this one: for a
/// backup that says which PS4 made it, the one with that id (`ps4`, [`ps4_id`]), whatever its
/// address was then; for any other, the one at that address.
fn is_of(console: &str, id: Option<&str>, console_key: &str, ps4: Option<&str>) -> bool {
    match (id, ps4) {
        (Some(theirs), Some(mine)) => theirs == mine,
        // One that does not say (an older engine made it) is taken as this PS4's, as before.
        _ => host_key(console) == console_key,
    }
}

/// The automatic backups this PS4 made in a game's folder ([`is_of`]), newest first; those from a
/// clock that was ahead last. Another PS4 that had the address before (a replaced one, two that
/// swapped) keeps its backups: they are the only copy of its saves, and they once counted towards
/// this one's `keep` and were removed for it.
fn autos(title_dir: &Path, console_key: &str, ps4: Option<&str>) -> Vec<Version> {
    let name = title_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let mut found = Vec::new();
    versions_of(title_dir, title_of_folder(name).unwrap_or(name), &mut found);
    found.sort_by_cached_key(|v| {
        let ahead = saves::from_ahead(&v.created);
        (ahead, Reverse((v.created.clone(), v.folder.clone())))
    });
    found
        .into_iter()
        .filter(|v| v.auto)
        .filter(|v| is_of(&v.console, v.console_id.as_deref(), console_key, ps4))
        .collect()
}

/// A PS4's own id for its backups: from its helper's key, which stays when its address changes.
pub(crate) fn ps4_id(key: &[u8; 32]) -> String {
    crate::payload_catalog::sha256_hex(key)[..16].to_string()
}

/// Which PS4 a backup is of, for a list: from what it says (`console`, its address then, and
/// `console_id`), `console_now`, where that PS4 last answered when that is another address, and
/// `console_name`, its name on the list of saved PS4s.
pub(crate) fn whose(st: &AppState, console: &str, id: Option<&str>) -> Value {
    let known: Vec<(String, Option<String>)> = st
        .saves_auto
        .lock()
        .consoles
        .iter()
        .map(|(k, c)| (k.clone(), c.ps4_id.clone()))
        .collect();
    let then = host_key(console);
    let now = id.and_then(|id| {
        known
            .iter()
            .find(|(_, i)| i.as_deref() == Some(id))
            .map(|(h, _)| h.clone())
    });
    // Another PS4 may have that address by now: its name is not this one's.
    let anothers = known
        .iter()
        .any(|(h, i)| *h == then && id.is_some() && i.is_some() && i.as_deref() != id);
    let at = now.clone().or_else(|| (!anothers).then(|| then.clone()));
    let name = at.and_then(|a| crate::shared_consoles::name_of(st.data_dir.as_deref()?, &a));
    let mut v = json!({});
    if let Some(now) = now.filter(|n| *n != then) {
        v["console_now"] = json!(now);
    }
    if let Some(name) = name {
        v["console_name"] = json!(name);
    }
    v
}

/// `row` with what [`whose`] says added.
pub(crate) fn with_whose(
    st: &AppState,
    row: &impl Serialize,
    console: &str,
    id: Option<&str>,
) -> Value {
    let mut v = serde_json::to_value(row).unwrap_or_default();
    if let (Some(v), Value::Object(more)) = (v.as_object_mut(), whose(st, console, id)) {
        v.extend(more);
    }
    v
}

/// Writes which PS4 made the backup in `folder` into its `backup.json`.
fn mark_ps4(folder: &Path, id: &str) {
    if let Err(e) = note_in(folder, "console_id", json!(id)) {
        ps4upload_core::clog!(
            Warn,
            "saves",
            "{}: which PS4 made it could not be written: {e}",
            folder.display()
        );
    }
}

/// Writes one field into a backup's `backup.json` (`null` takes it out).
fn note_in(folder: &Path, field: &str, value: Value) -> std::io::Result<()> {
    let file = folder.join("backup.json");
    let mut m: Value = serde_json::from_slice(&std::fs::read(&file)?)?;
    let Some(o) = m.as_object_mut() else {
        return Err(std::io::Error::other("backup.json is not readable"));
    };
    if value.is_null() {
        o.remove(field);
    } else {
        o.insert(field.into(), value);
    }
    crate::settings_store::write_atomic(&file, &serde_json::to_vec_pretty(&m)?)
}

/// Keeps the `keep` newest automatic backups this PS4 made in a game's folder. One that was given a
/// name does not count, and stays. `made`, the one just made, is always among those kept: backups
/// made while this computer's clock was ahead look newer than it.
pub fn prune(
    title_dir: &Path,
    console_key: &str,
    ps4: Option<&str>,
    keep: u32,
    made: Option<&Path>,
) {
    for old in autos(title_dir, console_key, ps4)
        .into_iter()
        .filter(|v| v.name.is_none() && Some(Path::new(&v.folder)) != made)
        .skip((keep as usize).saturating_sub(usize::from(made.is_some())))
    {
        if let Err(e) = std::fs::remove_dir_all(&old.folder) {
            ps4upload_core::clog!(Warn, "saves", "cannot remove {}: {e}", old.folder);
        }
        crate::save_moments::forget(Path::new(&old.folder));
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

fn state_json(st: &AppState) -> Value {
    let a = &st.saves_auto;
    let stored = a.lock().clone();
    let running = a.running.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let interval_ms = u64::from(clamp_interval(stored.settings.interval_minutes)) * 60_000;
    let consoles: Vec<Value> = stored
        .settings
        .consoles
        .iter()
        .map(|addr| {
            let key = host_key(addr);
            let c = stored.consoles.get(&key).cloned().unwrap_or_default();
            json!({
                "addr": addr,
                "running": running.contains(&key),
                "last_pass_ms": (c.last_pass_ms > 0).then_some(c.last_pass_ms),
                "next_pass_ms": (stored.settings.enabled && c.last_pass_ms > 0)
                    .then_some(c.last_pass_ms + interval_ms),
                "last": c.last,
                "games_known": c.titles.len(),
            })
        })
        .collect();
    json!({
        "settings": stored.settings,
        "dir": a.dir(st.data_dir.as_deref()).display().to_string(),
        "consoles": consoles,
        "console_copy": (stored.console_copy.at > 0).then_some(stored.console_copy),
    })
}

/// `GET /api/ps4/saves/auto` → `{settings:{enabled, dir, keep, interval_minutes, when_seen,
/// when_closed, notice, consoles}, dir, consoles:[{addr, running, last_pass_ms, next_pass_ms, last:{at_ms, backed_up,
/// unchanged, waiting, error?, reason?}, games_known}]}`: the automatic save backups and how the
/// last pass for each PS4 went.
pub async fn get_state(State(st): State<AppState>) -> Response {
    Json(state_json(&st)).into_response()
}

#[derive(Deserialize)]
pub struct SettingsBody {
    enabled: Option<bool>,
    dir: Option<String>,
    keep: Option<u32>,
    interval_minutes: Option<u32>,
    when_seen: Option<bool>,
    when_closed: Option<bool>,
    notice: Option<bool>,
    /// The whole list of PS4s to back up.
    consoles: Option<Vec<String>>,
    /// Or one PS4 to add, or to take off the list.
    add_console: Option<String>,
    remove_console: Option<String>,
    /// Also send each backup to a saved server: `{source, folder}`; `null` (or an empty
    /// `source`): to this computer only.
    #[serde(default, deserialize_with = "some_or_null")]
    server: Option<Option<crate::saves_server::ServerTarget>>,
    /// Also copy each backup to this PS4 drive; "" turns it off.
    console_drive: Option<String>,
    /// `by_game` or `by_user`.
    layout: Option<String>,
    game_names: Option<bool>,
    /// The whole list of console folders to back up with the saves.
    folders: Option<Vec<String>>,
}

/// A field given as `null` is `Some(None)` (turn it off), one left out `None` (leave it).
fn some_or_null<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// `POST /api/ps4/saves/auto {enabled?, dir?, keep?, interval_minutes?, when_seen?,
/// when_closed?, notice?, consoles?, add_console?, remove_console?, server?}` → the same as `GET`. Fields left out stay as they are. `keep` is
/// 1 to 50, `interval_minutes` 15 to 10080; a `dir` that can't be made: 400 `bad_request`.
pub async fn set_settings(State(st): State<AppState>, Json(b): Json<SettingsBody>) -> Response {
    let mut s = st.saves_auto.settings();
    if let Some(k) = b.keep {
        if !(1..=50).contains(&k) {
            return api_err(StatusCode::BAD_REQUEST, "bad_request", "keep is 1 to 50");
        }
        s.keep = k;
    }
    if let Some(m) = b.interval_minutes {
        if !INTERVAL_MINUTES.contains(&m) {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "interval_minutes is 15 to 10080 (a week)",
            );
        }
        s.interval_minutes = m;
    }
    if let Some(d) = b.dir {
        let d = d.trim().to_string();
        if !d.is_empty() {
            let p = PathBuf::from(&d);
            if !p.is_absolute() {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "dir must be an absolute folder on this computer",
                );
            }
            if let Err(e) = std::fs::create_dir_all(&p) {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    format!("the folder {d} cannot be used: {e}"),
                );
            }
        }
        s.dir = d;
    }
    if let Some(e) = b.enabled {
        s.enabled = e;
    }
    if let Some(w) = b.when_seen {
        s.when_seen = w;
    }
    if let Some(w) = b.when_closed {
        s.when_closed = w;
    }
    if let Some(n) = b.notice {
        s.notice = n;
    }
    if let Some(server) = b.server {
        let server = server.and_then(crate::saves_server::ServerTarget::checked);
        if let Some(t) = &server {
            let saved = crate::sources::pool::global()
                .ok()
                .and_then(|r| r.store.get(&t.source));
            let Some((conn, _)) = saved else {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    format!("no saved server {}", t.source),
                );
            };
            if let Some(service) = conn.protocol.cloud() {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "cloud_read_only",
                    crate::sources::cloud::read_only(service).to_string(),
                );
            }
        }
        s.server = server;
    }
    if let Some(d) = b.console_drive {
        let d = d.trim().trim_end_matches('/').to_string();
        if !d.is_empty() && !saves_extra::drive_ok(&d) {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "console_drive is /data, /mnt/usb0 to /mnt/usb7, /mnt/ext0 or /mnt/ext1",
            );
        }
        s.console_drive = d;
    }
    if let Some(l) = b.layout {
        if l != "by_game" && l != LAYOUT_BY_USER {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "layout is by_game or by_user",
            );
        }
        s.layout = l;
    }
    if let Some(g) = b.game_names {
        s.game_names = g;
    }
    if let Some(list) = b.folders {
        let mut folders: Vec<String> = Vec::new();
        for f in list {
            match saves_extra::folder_ok(&f) {
                Ok(p) => {
                    if !folders.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                        folders.push(p);
                    }
                }
                Err(e) => {
                    return api_err(StatusCode::BAD_REQUEST, "bad_request", format!("{f}: {e}"))
                }
            }
        }
        s.folders = folders;
    }
    let clean = |a: &str| crate::given_addr(Some(a.to_string()));
    if let Some(list) = b.consoles {
        s.consoles = list.iter().filter_map(|a| clean(a)).collect();
    }
    if let Some(a) = b.add_console.as_deref().and_then(clean) {
        if !s.consoles.iter().any(|c| host_key(c) == host_key(&a)) {
            s.consoles.push(a);
        }
    }
    if let Some(a) = b.remove_console.as_deref().and_then(clean) {
        s.consoles.retain(|c| host_key(c) != host_key(&a));
    }
    let mut seen = HashSet::new();
    s.consoles.retain(|c| seen.insert(host_key(c)));
    st.saves_auto.lock().settings = s;
    st.saves_auto.save();
    Json(state_json(&st)).into_response()
}

#[derive(Deserialize)]
pub struct RunBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/saves/auto/run {addr}` → 202 `{started:true}`: a pass for that PS4 now, whether
/// or not automatic backups are on (the folder and `keep` are the settings'). One already
/// running for that PS4: 409 `busy`. `GET /api/ps4/saves/auto` shows how it went.
pub async fn run_now(State(st): State<AppState>, Json(b): Json<RunBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    if st.client.is_none() {
        return crate::no_client();
    }
    let a = st.saves_auto.clone();
    if !a.spawn_pass(st.clone(), addr) {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "a backup of this PS4's saves is running already",
        );
    }
    (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
}

#[derive(Deserialize)]
pub struct VersionsQuery {
    title_id: Option<String>,
}

/// `GET /api/ps4/saves/backups?title_id=` → `{dir, backups:[{title_id, folder, created, auto,
/// before_restore, name?, console, console_id?, console_now?, console_name?, users, files, bytes,
/// moment?:{words?, saved_at, play_secs?, picture?, screenshot?}}],
/// cut_off:[{title_id, user, save, console, safety_backup, at_ms, why}]}` (`cut_off`: restores that
/// were cut off and could be neither finished nor undone, or not yet after an hour): the backups in the backup folder (automatic,
/// made by hand, and the copies made before a restore), newest first; with another folder chosen
/// for backups, those in the engine's own `save-backups` too. Nothing here touches a PS4.
pub async fn backups(State(st): State<AppState>, Query(q): Query<VersionsQuery>) -> Response {
    let title = q.title_id.filter(|t| !t.trim().is_empty());
    if let Some(t) = &title {
        if !crate::games::title_id_ok(t) {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "title_id is like CUSA12345",
            );
        }
    }
    let dir = st.saves_auto.dir(st.data_dir.as_deref());
    let dirs = backup_dirs(&st);
    let list = tokio::task::spawn_blocking(move || {
        versions_in(&dirs, title.as_deref())
            .into_iter()
            .map(|v| (crate::save_moments::tell(Path::new(&v.folder)), v))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let list: Vec<Value> = list
        .iter()
        .map(|(moment, v)| {
            let mut row = with_whose(&st, v, &v.console, v.console_id.as_deref());
            if let Some(m) = moment {
                row["moment"] = json!(m);
            }
            row
        })
        .collect();
    Json(json!({
        "dir": dir.display().to_string(),
        "backups": list,
        "cut_off": crate::save_pairs::cut_off(st.data_dir.as_deref()),
    }))
    .into_response()
}

/// The folders backups are in: the chosen one, and the engine's own.
pub(crate) fn backup_dirs(st: &AppState) -> Vec<PathBuf> {
    let dir = st.saves_auto.dir(st.data_dir.as_deref());
    // With another folder chosen for backups, the copy made before a restore (and a set read
    // from a USB drive or a friend) is still in the engine's own: listed too, or the copy that
    // undoes a restore could not be found in the app.
    let own = st.data_dir.as_ref().map(|d| d.join("save-backups"));
    let mut dirs = vec![dir.clone()];
    dirs.extend(own.filter(|o| *o != dir));
    dirs
}

/// A name for a backup has at most this many characters.
const NAME_MAX: usize = 60;

#[derive(Deserialize)]
pub struct NameBody {
    /// The backup's `folder`, as `GET /api/ps4/saves/backups` gives it.
    folder: Option<String>,
    /// Its name; empty or left out: none.
    name: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteBody {
    /// The backup's `folder`, as `GET /api/ps4/saves/backups` gives it.
    folder: Option<String>,
}

/// The backup whose folder is `folder`, when it is one of the list: nothing else on this
/// computer is ever touched.
async fn listed(st: &AppState, folder: Option<String>) -> Result<Version, Box<Response>> {
    let folder = folder.unwrap_or_default();
    let title = Path::new(&folder)
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .and_then(title_of_folder)
        .map(String::from);
    let dirs = backup_dirs(st);
    let found = match title {
        Some(t) => tokio::task::spawn_blocking(move || {
            versions_in(&dirs, Some(&t))
                .into_iter()
                .find(|v| v.folder == folder)
        })
        .await
        .ok()
        .flatten(),
        None => None,
    };
    found.ok_or_else(|| {
        Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that is not one of the save backups here",
        ))
    })
}

/// `POST /api/ps4/saves/backups/name {folder, name?}` → `{ok, folder, name}`: gives a save backup
/// a name, or takes it away (`name` empty). An automatic backup with a name is not removed when
/// newer ones come. 404 `not_found`: not one of the backups.
pub async fn name_backup(State(st): State<AppState>, Json(b): Json<NameBody>) -> Response {
    let v = match listed(&st, b.folder).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let name: String = b
        .name
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name: String = name.trim().chars().take(NAME_MAX).collect();
    let value = if name.is_empty() {
        Value::Null
    } else {
        json!(name.trim_end())
    };
    if let Err(e) = note_in(Path::new(&v.folder), "name", value.clone()) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", v.folder),
        );
    }
    Json(json!({ "ok": true, "folder": v.folder, "name": value })).into_response()
}

/// `POST /api/ps4/saves/backups/delete {folder}` → `{ok, folder}`: removes one save backup from
/// this computer (nothing on the PS4, and not its copy on a server). 404 `not_found`: not one of
/// the backups; 409 `busy`: it is being put back.
pub async fn delete_backup(State(st): State<AppState>, Json(b): Json<DeleteBody>) -> Response {
    use crate::transfers::State as T;
    let v = match listed(&st, b.folder).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let folder = PathBuf::from(&v.folder);
    let used = st.transfers.list().iter().any(|t| {
        matches!(t.state, T::Queued | T::Running | T::Paused)
            && Path::new(&t.src).starts_with(&folder)
    });
    if used {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "this backup is being put back: wait until it is done",
        );
    }
    let remove = move || {
        std::fs::remove_dir_all(&folder)?;
        crate::save_moments::forget(&folder);
        Ok::<_, std::io::Error>(())
    };
    match tokio::task::spawn_blocking(remove).await {
        Ok(Ok(())) => {
            ps4upload_core::clog!(Info, "saves", "backup {} removed", v.folder);
            Json(json!({ "ok": true, "folder": v.folder })).into_response()
        }
        Ok(Err(e)) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", v.folder),
        ),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_backup(dir: &Path, tid: &str, name: &str, console: &str, created: &str) {
        let f = dir.join(tid).join(name);
        std::fs::create_dir_all(f.join("10c8cf6e")).unwrap();
        std::fs::write(f.join("10c8cf6e/sdimg_SAVE0"), b"image").unwrap();
        std::fs::write(f.join("10c8cf6e/SAVE0.bin"), b"key").unwrap();
        std::fs::write(
            f.join("backup.json"),
            json!({"title_id": tid, "console": console, "created": created}).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn the_same_saves_have_the_same_fingerprint() {
        let a = fingerprint(&["u/sdimg_A:10:5".into(), "u/A.bin:96:5".into()]);
        assert_eq!(
            a,
            fingerprint(&["u/sdimg_A:10:5".into(), "u/A.bin:96:5".into()])
        );
        assert_ne!(
            a,
            fingerprint(&["u/sdimg_A:11:5".into(), "u/A.bin:96:5".into()])
        );
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn the_run_in_short_is_the_one_that_runs() {
        let a = AutoBackup::default();
        assert_eq!(a.last_run_json()["summary"], Value::Null);
        let one = a.run_start("192.0.2.10", "auto");
        let two = a.run_start("192.0.2.11", "auto");
        a.run_end(&two, "done", None);
        let v = a.last_run_json();
        assert_eq!(v["host"], "192.0.2.10");
        assert_eq!(v["summary"]["state"], "running");
        a.run_end(&one, "done", None);
        let v = a.last_run_json();
        assert_eq!(v["host"], "192.0.2.11");
        assert_eq!(v["summary"]["state"], "done");
        assert!(v.get("run").is_none() && v.get("history").is_none());
    }

    #[test]
    fn another_ps4_that_had_the_address_keeps_its_backups() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-sv3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tdir = dir.join("CUSA00001");
        // The PS4 that was at this address, then the one that is there now; one from an older
        // engine that does not say.
        for (name, id) in [
            ("20261201-000000-auto", Some("old")),
            ("20261202-000000-auto", Some("old")),
            ("20261203-000000-auto", None),
            ("20261204-000000-auto", Some("new")),
            ("20261205-000000-auto", Some("new")),
        ] {
            write_backup(&dir, "CUSA00001", name, "192.0.2.10", &name[..15]);
            if let Some(id) = id {
                mark_ps4(&tdir.join(name), id);
            }
        }
        prune(&tdir, "192.0.2.10", Some("new"), 1, None);
        let mut left: Vec<String> = std::fs::read_dir(&tdir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy()[..8].to_string())
            .collect();
        left.sort();
        // Its own newest stays, its own older ones go (the one that does not say as before);
        // the other PS4's are not this one's to remove.
        assert_eq!(left, ["20261201", "20261202", "20261205"]);
        // Its backup still restores: only a field was added.
        let m = saves::backup_title(&tdir.join("20261205-000000-auto"));
        assert_eq!(m.as_deref(), Some("CUSA00001"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backups made while the computer's clock was ahead look newer than every one made after it
    /// was set right: the one just made stays all the same.
    #[test]
    fn the_backup_just_made_is_never_pruned() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-svclock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tdir = dir.join("CUSA00001");
        for d in ["20991201", "20991202", "20261221"] {
            let stamp = format!("{d}-000000");
            let name = format!("{stamp}-auto");
            write_backup(&dir, "CUSA00001", &name, "192.0.2.10", &stamp);
        }
        let made = tdir.join("20261221-000000-auto");
        let left = || {
            let all = versions(&dir, None);
            all.into_iter().map(|v| v.created).collect::<Vec<_>>()
        };
        prune(&tdir, "192.0.2.10", None, 2, Some(&made));
        assert_eq!(left(), ["20991202-000000", "20261221-000000"]);
        // The ones from before that keep their place go after the ones from the wrong clock.
        write_backup(
            &dir,
            "CUSA00001",
            "20261220-000000-auto",
            "192.0.2.10",
            "20261220-000000",
        );
        prune(&tdir, "192.0.2.10", None, 2, Some(&made));
        assert_eq!(left(), ["20261221-000000", "20261220-000000"]);
        prune(&tdir, "192.0.2.10", None, 1, Some(&made));
        assert_eq!(left(), ["20261221-000000"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A last pass in the future is from a clock that was wrong: the next one does not wait for it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_last_pass_in_the_future_does_not_hold_the_next_one_back() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let st = crate::tests::state(Some(node.client.clone()));
        let a = Arc::new(AutoBackup::quick(None));
        let last = crate::logs::now_ms() + 400 * 86_400_000;
        {
            let mut s = a.lock();
            s.settings = Settings {
                enabled: true,
                when_seen: false,
                when_closed: false,
                consoles: vec!["127.0.0.1".into()],
                ..Settings::default()
            };
            s.consoles
                .entry("127.0.0.1".into())
                .or_default()
                .last_pass_ms = last;
        }
        a.tick_once(&st).await;
        for _ in 0..200 {
            if a.lock().consoles["127.0.0.1"].last_pass_ms != last {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no pass");
    }

    /// Only a helper that cannot say what runs counts as "nothing": one that did not answer this
    /// time makes the saves wait.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_ps4_that_does_not_say_whether_a_game_runs_makes_saves_wait() {
        use ps4upload_ava1::gen;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let open = |refusal: Option<u16>| {
            if let Some(code) = refusal {
                node.refuse(gen::METHOD_APP_LIFECYCLE, 1, code);
            }
            game_open(&node.client, "127.0.0.1")
        };
        assert!(!open(None).await);
        assert!(!open(Some(gen::ERR_UNKNOWN_METHOD)).await);
        assert!(open(Some(gen::ERR_BUSY)).await);
        // A moment of silence is waited out; a longer one is no open game.
        let (c, a) = (&node.client, "127.0.0.1");
        node.refuse(gen::METHOD_APP_LIFECYCLE, 2, gen::ERR_BUSY);
        assert_eq!(Runs::Nothing.again(c, a).await, Runs::Nothing);
        node.refuse(gen::METHOD_APP_LIFECYCLE, 2, gen::ERR_BUSY);
        let silent = Runs::Unsaid.again(c, a).await;
        assert_eq!(silent.in_the_way().unwrap().0, "unreachable");
        assert_eq!(silent.again(c, a).await, Runs::Unsaid);
        assert_eq!(silent.again(c, a).await, Runs::Nothing);
        node.set_game(Some("CUSA00001"));
        assert!(open(None).await);
        assert_eq!(what_runs(c, a, Duration::ZERO).await, Runs::Game);
    }

    /// A helper whose read of "which game is in front" failed answers `null`: the saves wait.
    #[test]
    fn a_running_answer_of_null_is_not_no_game() {
        assert_eq!(Runs::said(&json!({"running": true})), Runs::Game);
        assert_eq!(Runs::said(&json!({"running": false})), Runs::Nothing);
        assert_eq!(
            Runs::said(&json!({"running": null, "app_id": 0})),
            Runs::Unsaid
        );
        assert_eq!(Runs::said(&json!({})), Runs::Unsaid);
    }

    /// A backup that fails is said once, not with each pass, until one went well again; a PS4 that
    /// is off, a game that is open and what the person started are no news.
    #[test]
    fn a_failed_backup_is_said_once_in_a_row() {
        let a = AutoBackup::quick(None);
        let broken = |reason: &str| Pass {
            error: Some("the folder can't be written".into()),
            reason: Some(reason.into()),
            ..Pass::default()
        };
        let waits = |w: Value| Pass {
            waiting: vec![w],
            ..Pass::default()
        };
        let full = waits(json!({"title_id": "CUSA00001", "why": "no_space", "error": "disk full"}));
        let open = waits(json!({"title_id": "CUSA00001", "why": "game_open"}));
        let off = broken(ps4upload_ava1::client::UNREACHABLE);
        let left = waits(json!({"title_id": "CUSA00001", "why": "unreachable"}));
        for (trigger, pass, said) in [
            ("manual", broken("internal"), None),
            ("interval", off.clone(), None),
            ("interval", broken("internal"), Some("can't be written")),
            ("closed", full.clone(), None),
            ("interval", off, None),
            ("interval", left, None),
            ("auto", broken("internal"), None),
            ("manual", open, None),
            ("interval", full, Some("CUSA00001: disk full")),
            ("interval", Pass::default(), None),
        ] {
            let got = a.newly_failed("192.0.2.10", trigger, &pass);
            assert_eq!(got.is_some(), said.is_some(), "{trigger} {pass:?}: {got:?}");
            assert!(said.is_none_or(|s| got.unwrap().contains(s)));
        }
    }

    /// Saves the PS4 answers about and does not give are a failed backup, not a PS4 that was off.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_is_refused_is_said() {
        use ps4upload_ava1::gen;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let save = "/user/home/10c8cf6e/savedata/CUSA00001";
        node.put(&format!("{save}/sdimg_A"), vec![1; 50]);
        node.put(&format!("{save}/A.bin"), vec![2; 50]);
        let st = crate::tests::state(Some(node.client.clone()));
        let a = AutoBackup::quick(None);
        a.lock().settings.dir = node.scratch().join("b").display().to_string();
        node.refuse(gen::METHOD_FS_READ, 1, gen::ERR_IO);
        let never = AtomicBool::new(false);
        let pass = a.pass(&st, "127.0.0.1", "interval", None, &never).await;
        assert_eq!(pass.waiting[0]["why"], "refused", "{pass:?}");
        let said = a.newly_failed("127.0.0.1", "interval", &pass);
        assert!(said.is_some_and(|s| s.contains("sdimg_A")), "{pass:?}");
    }

    /// By user: a list of names that does not come moves no folder, and copies nothing again.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_name_that_is_not_said_moves_no_folder() {
        use ps4upload_ava1::gen;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let save = "/user/home/10000001/savedata/CUSA00001";
        node.put(&format!("{save}/sdimg_A"), vec![1; 50]);
        node.put(&format!("{save}/A.bin"), vec![2; 50]);
        let st = crate::tests::state(Some(node.client.clone()));
        let a = AutoBackup::quick(None);
        let dir = node.scratch().join("b");
        {
            let s = &mut a.lock().settings;
            s.dir = dir.display().to_string();
            s.layout = LAYOUT_BY_USER.into();
        }
        let never = AtomicBool::new(false);
        let pass = || a.pass(&st, "127.0.0.1", "interval", None, &never);
        assert_eq!(pass().await.backed_up.len(), 1);
        let folders = || -> Vec<String> {
            let all = std::fs::read_dir(&dir).unwrap().flatten();
            all.map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(folders(), ["User1_10000001"]);
        // The game's folder too: here it has a name the PS4 did not give this time either.
        a.lock().settings.game_names = true;
        let named = dir.join("User1_10000001/CUSA00001 - Game");
        std::fs::rename(dir.join("User1_10000001/CUSA00001"), &named).unwrap();
        for s in a
            .lock()
            .consoles
            .get_mut("127.0.0.1")
            .unwrap()
            .titles
            .values_mut()
        {
            let version = Path::new(&s.folder).file_name().unwrap().to_owned();
            s.folder = named.join(version).display().to_string();
        }

        node.refuse(gen::METHOD_USER_LIST, 1, gen::ERR_IO);
        let p = pass().await;
        assert_eq!((p.backed_up.len(), p.unchanged), (0, 1), "{p:?}");
        assert_eq!(folders(), ["User1_10000001"]);
        // And what changed goes where the versions before it are. (Named by the second.)
        tokio::time::sleep(Duration::from_millis(1100)).await;
        node.put(&format!("{save}/sdimg_A"), vec![3; 60]);
        node.refuse(gen::METHOD_USER_LIST, 1, gen::ERR_IO);
        assert_eq!(pass().await.backed_up.len(), 1);
        assert_eq!(folders(), ["User1_10000001"]);
        assert_eq!(std::fs::read_dir(&named).unwrap().count(), 2);
    }

    /// Restores that begin while a pass runs: of the game it is on, and of one it comes to later.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_restore_that_begins_during_a_pass_is_seen() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        for (tid, size) in [
            ("CUSA00001", 16 << 20),
            ("CUSA00002", 50),
            ("CUSA00003", 50),
        ] {
            let save = format!("/user/home/10c8cf6e/savedata/{tid}");
            node.put(&format!("{save}/sdimg_A"), vec![1; size]);
            node.put(&format!("{save}/A.bin"), vec![2; 50]);
        }
        let mut st = crate::tests::state(Some(node.client.clone()));
        st.data_dir = Some(node.scratch().join("engine"));
        let a = AutoBackup::quick(None);
        let dir = node.scratch().join("b");
        a.lock().settings.dir = dir.display().to_string();
        let restores = async {
            while !dir.join("CUSA00001").is_dir() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            for tid in ["CUSA00001", "CUSA00002"] {
                let half = json!({ "new": "x", "old": "y" });
                let pair = json!({
                    "id": tid, "addr": "127.0.0.1", "title_id": tid, "user": "10c8cf6e",
                    "save": "A", "dest": format!("/user/home/10c8cf6e/savedata/{tid}"),
                    "image": half, "key": half, "safety": "z",
                });
                let pair = serde_json::from_value(pair).unwrap();
                crate::save_pairs::put(st.data_dir.as_deref(), &pair).unwrap();
            }
        };
        let never = AtomicBool::new(false);
        let pass = a.pass(&st, "127.0.0.1", "interval", None, &never);
        let (pass, ()) = tokio::join!(pass, restores);
        let done: Vec<_> = pass.backed_up.iter().map(|b| &b["title_id"]).collect();
        assert_eq!(done, ["CUSA00003"], "{pass:?}");
        assert_eq!(versions(&dir, None).len(), 1);
    }

    #[test]
    fn a_damaged_settings_file_is_kept_aside() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-svbad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        for bad in ["{cut", r#"{"settings": 7}"#] {
            std::fs::write(&file, bad).unwrap();
            let a = AutoBackup::build(
                Some(file.clone()),
                Duration::ZERO,
                Arc::new(|_| Box::pin(async { true })),
            );
            a.save();
            let aside = dir.join(format!("{FILE}.bad"));
            assert!(aside.is_file(), "{bad}");
            std::fs::remove_file(aside).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_whose_saves_are_being_restored_is_known() {
        use crate::transfers::State as T;
        let view = |addr: &str, dest: &str, state| crate::transfers::View {
            id: "t1".into(),
            addr: addr.into(),
            src: "x".into(),
            dest: dest.into(),
            state,
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            speed_bps: 0,
            bytes_sent: 0,
            written_bps: 0,
            bottleneck: None,
            error: None,
            reason: None,
            placed: None,
            paused_by: None,
            send_now: false,
            stalled: false,
            stalled_s: 0,
            job_id: String::new(),
            archive: None,
            from_addr: None,
            changed_count: 0,
            changed_files: Vec::new(),
            damaged_blocks: 0,
            files_restarted: 0,
        };
        let list = [
            view(
                "10.0.0.2:9130",
                "/user/home/10000001/savedata/CUSA00001",
                T::Queued,
            ),
            view(
                "10.0.0.2",
                "/user/home/10000001/savedata/CUSA00002",
                T::Done,
            ),
            view(
                "10.0.0.3",
                "/user/home/10000001/savedata/CUSA00003",
                T::Running,
            ),
            view("10.0.0.2", "/data/pkg", T::Running),
        ];
        let got = titles_being_written(&list, "10.0.0.2");
        assert_eq!(got.into_iter().collect::<Vec<_>>(), ["CUSA00001"]);
    }

    #[test]
    fn the_copy_made_before_a_restore_is_listed_with_another_folder_chosen() {
        let base = crate::test_tmp::temp_path(format!("ps4u-sv2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (chosen, own) = (base.join("chosen"), base.join("data/save-backups"));
        write_backup(
            &chosen,
            "CUSA00001",
            "20261201-000000-auto",
            "a",
            "20261201-000000",
        );
        write_backup(
            &own,
            "CUSA00001",
            "20261202-000000-before-restore",
            "a",
            "20261202-000000",
        );
        let all = versions_in(&[chosen.clone(), own, chosen], Some("CUSA00001"));
        let kinds: Vec<(bool, bool)> = all.iter().map(|v| (v.auto, v.before_restore)).collect();
        assert_eq!(kinds, [(false, true), (true, false)]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn versions_are_listed_newest_first_and_only_automatic_ones_are_pruned() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-sv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_backup(
            &dir,
            "CUSA00001",
            "20261201-000000-auto",
            "192.0.2.10",
            "20261201-000000",
        );
        write_backup(
            &dir,
            "CUSA00001",
            "20261202-000000-auto",
            "192.0.2.10",
            "20261202-000000",
        );
        write_backup(
            &dir,
            "CUSA00001",
            "20261203-000000-auto",
            "192.0.2.10",
            "20261203-000000",
        );
        write_backup(
            &dir,
            "CUSA00001",
            "20261203-100000-auto",
            "192.0.2.11",
            "20261203-100000",
        );
        write_backup(
            &dir,
            "CUSA00001",
            "20261130-000000",
            "192.0.2.10",
            "20261130-000000",
        );
        write_backup(
            &dir,
            "CUSA00001",
            "20261204-000000-before-restore",
            "192.0.2.10",
            "20261204-000000",
        );
        write_backup(
            &dir,
            "CUSA00002",
            "20261205-000000-auto",
            "192.0.2.10",
            "20261205-000000",
        );
        let all = versions(&dir, None);
        assert_eq!(all.len(), 7);
        assert_eq!(all[0].title_id, "CUSA00002");
        let one = versions(&dir, Some("CUSA00001"));
        assert_eq!(one.len(), 6);
        assert_eq!(one[0].created, "20261204-000000");
        assert!(one[0].before_restore && !one[0].auto);
        assert_eq!((one[1].files, one[1].bytes), (2, 8));
        assert_eq!(one[1].users, ["10c8cf6e"]);

        prune(&dir.join("CUSA00001"), "192.0.2.10", None, 1, None);
        let left: Vec<String> = versions(&dir, Some("CUSA00001"))
            .into_iter()
            .map(|v| v.created)
            .collect();
        // The newest automatic one of this PS4, the other PS4's, the one made by hand and the one
        // made before a restore stay.
        assert_eq!(
            left,
            [
                "20261204-000000",
                "20261203-100000",
                "20261203-000000",
                "20261130-000000"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_with_a_name_is_not_pruned() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-named-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["20261201", "20261202", "20261203"] {
            let stamp = format!("{d}-000000");
            write_backup(
                &dir,
                "CUSA00001",
                &format!("{stamp}-auto"),
                "192.0.2.10",
                &stamp,
            );
        }
        let title = dir.join("CUSA00001");
        note_in(
            &title.join("20261201-000000-auto"),
            "name",
            json!("Before the boss"),
        )
        .unwrap();
        prune(&title, "192.0.2.10", None, 1, None);
        let left = || -> Vec<(String, Option<String>)> {
            versions(&dir, None)
                .into_iter()
                .map(|v| (v.created, v.name))
                .collect()
        };
        let named = (
            "20261201-000000".to_string(),
            Some("Before the boss".to_string()),
        );
        assert_eq!(left(), [("20261203-000000".into(), None), named.clone()]);
        // Its name taken away, it is one of the automatic ones again.
        note_in(&title.join("20261201-000000-auto"), "name", Value::Null).unwrap();
        prune(&title, "192.0.2.10", None, 1, None);
        assert_eq!(left().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_is_told_with_its_count_and_only_when_something_was_copied() {
        let pass = |done: usize, waiting: Value| Pass {
            backed_up: vec![json!({}); done],
            waiting: waiting.as_array().cloned().unwrap_or_default(),
            ..Pass::default()
        };
        assert_eq!(backed_up(&pass(0, json!([]))), None);
        assert_eq!(backed_up(&pass(2, json!([]))).as_deref(), Some("2/2"));
        let open = json!([{"title_id": "CUSA00001", "why": "game_open"}]);
        assert_eq!(backed_up(&pass(2, open)).as_deref(), Some("2/3"));
        let bad = json!([{"title_id": "CUSA00001", "why": "disk_full"}]);
        assert_eq!(backed_up(&pass(2, bad)), None);
    }

    #[test]
    fn the_notice_says_how_the_check_went() {
        let mut p = Pass::default();
        assert!(notice(&p).unwrap().contains("no new changes"));
        p.waiting = vec![json!({"title_id": "CUSA00001", "why": "game_open"})];
        assert_eq!(notice(&p), None, "a game is open: nothing to say over it");
        p.backed_up = vec![json!({}), json!({})];
        assert!(notice(&p)
            .unwrap()
            .contains("saves of 2 games backed up, 1 game waiting"));
        p.waiting = vec![json!({"title_id": "CUSA00001", "why": "unreachable"})];
        assert!(notice(&p)
            .unwrap()
            .contains("2 games backed up, 1 game failed"));
        p.backed_up.clear();
        assert!(notice(&p).unwrap().contains("backup of 1 game failed"));
        let p = Pass {
            error: Some("x".into()),
            ..Pass::default()
        };
        assert!(notice(&p).unwrap().contains("failed"));
    }

    #[test]
    fn settings_read_back_with_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Settings::default());
        assert!(s.when_seen && s.when_closed);
        assert_eq!((s.keep, s.interval_minutes), (5, 60));
        assert_eq!(clamp_interval(1), 15);
        // A file an older engine wrote (it kept only fingerprints) keeps its settings.
        let old: Stored = serde_json::from_str(
            r#"{"settings":{"keep":9},"consoles":{"x":{"last_pass_ms":7,"fingerprints":{"CUSA00001":"ab"}}}}"#,
        )
        .unwrap();
        assert_eq!((old.settings.keep, old.consoles["x"].last_pass_ms), (9, 7));
        assert!(old.consoles["x"].titles.is_empty());
        assert_eq!(clamp_interval(99_999), 10_080);
    }
}
