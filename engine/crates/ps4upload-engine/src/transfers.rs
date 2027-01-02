//! The transfer queue: uploads from this computer to a PS4.
//!
//! Each console runs its transfers one at a time; different consoles run side by side. The next
//! one to start is the earliest "send now" that waits, else the first one added that waits. A
//! transfer is one AVA1 upload job (`ps4upload_ava1::upload`) whose job id it keeps: a retry or a
//! resume sends the same job again, so the PS4 answers with what it already holds and only the
//! rest is sent.
//!
//! - **Pause** stops a running transfer the way a cancel does (what landed stays) and keeps it
//!   `paused` in its place; a waiting one is skipped until resumed. **Resume** puts it back in
//!   line.
//! - **Send now** runs a waiting transfer next. The one running is paused for it (`paused_by`
//!   `send_now`) and resumes by itself once every transfer sent now has ended. A transfer the
//!   person paused is never resumed for them.
//! - **Speed limit**: bytes per second for each upload, read when an upload starts or resumes
//!   (`<data dir>/transfer-settings.json` keeps it).
//! - **Stalled**: a running transfer whose bytes have not moved for [`STALL_AFTER`] says so
//!   (`stalled`, `stalled_s`); it keeps trying.
//!
//! An archive transfer (`add_archive`) extracts a `.zip`, `.7z`, `.rar` or tar on this computer while
//! its files stream into the PS4 folder (`ps4upload_ava1::upload_archive`); it queues, pauses,
//! resumes and cancels like any other.
//!
//! A transfer that failed because its PS4 stopped answering is tried again by itself once the
//! helper answers there ([`Transfers::tend`]), up to [`COMES_BACK`] times without progress.
//!
//! What has not ended is kept in `<data dir>/transfers.json`: after a restart of the engine it
//! is back, paused, and a resume goes on from what the PS4 holds. (The engine's queue keeps its
//! own; an archive's typed password is not kept, a saved one is looked up again.)
//!
//! A copy (`add_copy`) reads its files from another PS4 instead of this computer
//! (`console_copy` module); its console is the one copied to.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::send::Progress;
use ps4upload_ava1::archive::{Format, OpenOptions};
use ps4upload_ava1::copy::copy_between;
use ps4upload_ava1::upload::join_remote;
use ps4upload_ava1::{upload, upload_archive, Client, Tuning};
use serde::{Deserialize, Serialize};

use crate::console_copy::CopyFrom;

/// How often a running transfer's counters and speed are refreshed.
const TICK: Duration = Duration::from_millis(500);
/// No bytes moved for this long: the transfer is marked stalled.
pub const STALL_AFTER: Duration = Duration::from_secs(60);
/// The settings file in the data folder.
pub const SETTINGS_FILE: &str = "transfer-settings.json";
/// The file in the data folder that keeps what has not ended.
pub const KEPT_FILE: &str = "transfers.json";
/// How often a transfer whose PS4 went away is tried again by itself, with nothing new landing.
const COMES_BACK: u8 = 3;
/// Transfers that ended are kept up to this many, the one that ended first going first: an engine that runs
/// for months (a server, the Docker image) otherwise kept every upload it ever made, and went
/// through all of them for each look at the list.
pub const MAX_ENDED: usize = 500;

/// Why a transfer that waits for another ([`Transfers::add_after`]) failed without being sent:
/// that other one failed.
pub const OTHER_HALF: &str = "other_half";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl State {
    fn ended(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
    }
}

/// Who paused a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PausedBy {
    /// Someone asked: only someone resumes it.
    User,
    /// A transfer sent now took its turn: it resumes by itself afterwards.
    SendNow,
}

/// One transfer as `GET /api/transfers` shows it.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: String,
    pub addr: String,
    pub src: String,
    pub dest: String,
    pub state: State,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub speed_bps: u64,
    /// Bytes the PS4 has received (`bytes_done` is what it has written to its drive).
    pub bytes_sent: u64,
    /// How fast the PS4 writes what it received, bytes/s, while running.
    pub written_bps: u64,
    /// What holds a running upload back, as the transfer measures it: `network`, `source`
    /// (reading it on this computer), `disk` (the PS4's drive), `workers` (the PS4 still
    /// creating files) or `memory` (the PS4's receive window is full). None until it knows.
    pub bottleneck: Option<&'static str>,
    pub error: Option<String>,
    /// Why it failed, as a token (`helper_not_running`, `not_paired`, `no_room`, ...).
    pub reason: Option<&'static str>,
    /// Where it is on the PS4 once done.
    pub placed: Option<String>,
    /// Why it is paused (`user` or `send_now`), while it is.
    pub paused_by: Option<PausedBy>,
    /// Sent now: it runs ahead of the others that wait.
    pub send_now: bool,
    /// Running, and no bytes moved for a while.
    pub stalled: bool,
    /// Seconds without progress, while stalled.
    pub stalled_s: u64,
    /// The upload job's id (32 hex digits): giving it to a new transfer resumes this one.
    pub job_id: String,
    /// For an archive extracted on the way: its format (`zip`, `7z`, `rar`); `src` is the
    /// archive and `dest` the folder its files land in.
    pub archive: Option<&'static str>,
    /// For a copy from another PS4: that PS4's address (`src` is a path on it).
    pub from_addr: Option<String>,
    /// How many of its files were written to while they were being sent: what the PS4 has of
    /// them may mix old and new content. The transfer still ends as done.
    pub changed_count: u64,
    /// The first [`CHANGED_NAMES`] of them, by their path below `src` (a file's own name).
    pub changed_files: Vec<String>,
    /// 1 MiB blocks that arrived damaged and were sent again, over all its runs.
    pub damaged_blocks: u64,
    /// Files that arrived other than they were read and were sent again from their start.
    pub files_restarted: u64,
}

/// How many changed files a transfer names; all of them are counted.
const CHANGED_NAMES: usize = 20;

struct Item {
    view: View,
    client: Arc<Client>,
    job_id: [u8; 16],
    cancel: Arc<AtomicBool>,
    /// Bumped by each run: a task of an earlier run never writes over a newer one.
    run: u64,
    /// When it was sent now (an ordering stamp), if it was.
    send_now_at: Option<u64>,
    /// A pause asked of the running upload: it ends paused instead of cancelled.
    pausing: Option<PausedBy>,
    /// An archive's `.rar` password (kept in memory for a retry; never logged or shown) and
    /// exclusions.
    opts: OpenOptions,
    /// The archive's format, for an archive.
    format: Option<Format>,
    /// For a copy: the PS4 it is read from.
    copy: Option<CopyFrom>,
    /// The transfer that must be done before this one starts (a save's key waits for its
    /// image): this one waits while that one has not ended well, and is cancelled with it.
    needs: Option<String>,
    /// Looks at the PS4 before each run ([`Transfers::add_guarded`]).
    guard: Option<Guard>,
    /// Ended for good ([`Transfers::void`]): a retry is refused.
    void: bool,
    /// An item of the engine's queue runs it: the queue keeps it over a restart and tries it
    /// again.
    queued: bool,
    /// Failed because its PS4 went away: it goes on by itself when the PS4 is back.
    comes_back: bool,
    /// How often it went on by itself, and what the PS4 held the last time.
    came_back: (u8, u64),
    /// Every file that changed while it was sent, over all its runs: the next run starts from it
    /// and drops the ones it reads again.
    changed: BTreeSet<String>,
    /// When it ended, while it is over.
    ended: Option<Instant>,
}

impl Item {
    /// A transfer that waits.
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: String,
        client: Arc<Client>,
        addr: String,
        src: String,
        dest: String,
        job_id: [u8; 16],
        format: Option<Format>,
        opts: OpenOptions,
        copy: Option<CopyFrom>,
        needs: Option<String>,
    ) -> Item {
        Item {
            view: View {
                id,
                addr,
                src,
                dest,
                state: State::Queued,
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
                job_id: ava1::hex::encode(&job_id),
                archive: format.map(Format::as_str),
                from_addr: copy.as_ref().map(|c| c.addr.clone()),
                changed_count: 0,
                changed_files: Vec::new(),
                damaged_blocks: 0,
                files_restarted: 0,
            },
            client,
            job_id,
            cancel: Arc::new(AtomicBool::new(false)),
            run: 1,
            send_now_at: None,
            pausing: None,
            opts,
            format,
            copy,
            needs,
            guard: None,
            void: false,
            queued: false,
            comes_back: false,
            came_back: (0, 0),
            changed: BTreeSet::new(),
            ended: None,
        }
    }

    /// Keeps when it ended. Asked again later, the first answer stays.
    fn note_end(&mut self) {
        match self.view.state.ended() {
            true => self.ended = self.ended.or_else(|| Some(Instant::now())),
            false => self.ended = None,
        }
    }

    /// Keeps which files changed while they were sent, for the view and the next run.
    fn set_changed(&mut self, files: BTreeSet<String>) {
        self.view.changed_count = files.len() as u64;
        self.view.changed_files = files.iter().take(CHANGED_NAMES).cloned().collect();
        self.changed = files;
    }
}

/// What is kept of a transfer over a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    id: String,
    addr: String,
    src: String,
    dest: String,
    job_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive: Option<Format>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excludes: Vec<String>,
    /// A copy: the PS4 it is read from, and whether it may replace what is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<(String, bool)>,
    /// A copy whose checks before the first byte passed: what it put on the PS4 is its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cleared: bool,
    /// What it was sending, and whether that is in place there ([`CopyFrom`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sent: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    placed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    needs: Option<String>,
    /// It failed, and why in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed: Option<String>,
    /// Why it failed, as a token (`View::reason`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// `[bytes done, bytes, files done, files]` when it was last written.
    #[serde(default)]
    figures: [u64; 4],
    /// The files that changed while they were sent.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    changed: BTreeSet<String>,
}

#[derive(Debug, Default, PartialEq)]
struct KeptFile {
    /// The last id given.
    next: u64,
    transfers: Vec<Kept>,
}

/// The file itself: its entries are read one by one, so that one this version does not know costs
/// none of the others.
#[derive(Default, Serialize, Deserialize)]
struct KeptEntries {
    next: u64,
    transfers: Vec<serde_json::Value>,
}

/// Whether a PS4's helper answers.
pub type Probe = crate::queue::Probe;

/// A last look at the PS4, right before each run of a transfer sends anything: an error ends the
/// run with nothing written.
pub type Guard = Arc<
    dyn Fn() -> futures_util::future::BoxFuture<'static, Result<(), ps4upload_ava1::UploadError>>
        + Send
        + Sync,
>;

/// What a press on a transfer found.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Ok,
    NotFound,
    /// Not in a state where it applies (a retry of a running transfer, a pause of a finished
    /// one).
    NotNow(State),
}

/// The settings every upload uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// MB/s (1 MB = 1,048,576 bytes) for each upload; none or 0: no limit.
    #[serde(default)]
    pub bandwidth_cap_mbps: Option<f64>,
    /// A PS4 in rest mode is woken when an upload waits for it (`wake_waiting`): for a PS4 with no
    /// choice of its own (the one value for all of them, before each had one).
    #[serde(default = "yes")]
    pub wake_for_uploads: bool,
    /// The same for one PS4, by its address without a port ([`Settings::wakes`]).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub wake_by_ps4: std::collections::BTreeMap<String, bool>,
    /// An upload that failed because its PS4 stopped answering goes on by itself once the helper
    /// answers again (a few times, while something new lands each time). Off: only Retry.
    #[serde(default = "yes")]
    pub auto_resume: bool,
    /// The PS4 reads each large file back from its drive and checks it before it counts as
    /// written (when its helper can: `CAP_READBACK`).
    #[serde(default = "yes")]
    pub verify_writes: bool,
    /// What is added starts when its turn comes. Off: uploads, copies and the engine queue's
    /// items are added paused, and nothing runs until they are resumed (Start queue).
    #[serde(default = "yes")]
    pub start_on_add: bool,
}

/// How a PS4 is named in [`Settings::wake_by_ps4`].
pub fn ps4_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            bandwidth_cap_mbps: None,
            wake_for_uploads: true,
            wake_by_ps4: Default::default(),
            auto_resume: true,
            verify_writes: true,
            start_on_add: true,
        }
    }
}

impl Settings {
    /// Whether the PS4 at `addr` is woken for a waiting upload.
    pub fn wakes(&self, addr: &str) -> bool {
        self.wake_by_ps4
            .get(&ps4_key(addr))
            .copied()
            .unwrap_or(self.wake_for_uploads)
    }

    /// Bytes per second, when there is a limit.
    pub fn cap_bps(&self) -> Option<u64> {
        self.bandwidth_cap_mbps
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| ((n * 1024.0 * 1024.0) as u64).max(1))
    }
}

#[derive(Default)]
pub struct Transfers {
    items: Mutex<Vec<Item>>,
    /// Consoles with a transfer running now.
    running: Mutex<HashSet<String>>,
    next: AtomicU64,
    send_now_seq: AtomicU64,
    /// Knobs for every upload (tests pace them).
    pub tuning: Tuning,
    settings: Mutex<Settings>,
    settings_file: Option<PathBuf>,
    kept_file: Option<PathBuf>,
    /// The archive passwords a person saved, for a `.rar` that comes without one.
    passwords: std::sync::OnceLock<Arc<crate::archive_passwords::Saved>>,
    /// What the file says now, without the figures.
    kept: Mutex<KeptFile>,
    /// What the file held that this version cannot read: written back as it was, for the one that
    /// can.
    not_read: Vec<serde_json::Value>,
    /// [`Self::tend`] runs.
    tended: AtomicBool,
    /// How long without progress before a transfer counts as stalled (tests shorten it).
    pub stall_after: Option<Duration>,
}

impl Transfers {
    pub fn new(tuning: Tuning) -> Transfers {
        Transfers {
            tuning,
            ..Transfers::default()
        }
    }

    /// The saved archive passwords. Only the first call counts.
    pub(crate) fn use_passwords(&self, saved: &Arc<crate::archive_passwords::Saved>) {
        let _ = self.passwords.set(Arc::clone(saved));
    }

    /// Keeps the settings in `file` (read now, written on each change).
    pub fn with_settings_file(mut self, file: PathBuf) -> Transfers {
        if let Ok(text) =
            crate::settings_store::read(&file, &crate::settings_store::TRANSFER_SETTINGS)
        {
            if let Ok(s) = serde_json::from_slice::<Settings>(&text) {
                *self.settings.get_mut().unwrap_or_else(|e| e.into_inner()) = s;
            }
        }
        self.settings_file = Some(file);
        self
    }

    /// Keeps what has not ended in `file`, and takes back what an earlier engine left there.
    pub fn with_kept_file(mut self, file: PathBuf, client: &Arc<Client>) -> Transfers {
        // One that cannot be read is kept aside, not written over: what was unfinished can still
        // be looked up.
        let left: KeptEntries =
            crate::settings_store::read_kept_or_aside(&file).unwrap_or_default();
        self.next = AtomicU64::new(left.next);
        let items = self.items.get_mut().unwrap_or_else(|e| e.into_inner());
        for entry in left.transfers {
            let read = Kept::deserialize(&entry)
                .ok()
                .and_then(|k| parse_job_id(&k.job_id).map(|job_id| (k, job_id)));
            let Some((k, job_id)) = read else {
                ps4upload_core::clog!(
                    Warn,
                    "transfer",
                    "an unfinished one this version cannot read is left in {}",
                    file.display()
                );
                self.not_read.push(entry);
                continue;
            };
            let copy = k
                .from
                .map(|(addr, over)| CopyFrom::kept(addr, over, k.cleared, k.sent, k.placed));
            let opts = OpenOptions {
                excludes: k.excludes,
                ..OpenOptions::default()
            };
            let mut i = Item::new(
                k.id,
                client.clone(),
                k.addr,
                k.src,
                k.dest,
                job_id,
                k.archive,
                opts,
                copy,
                k.needs,
            );
            let [bytes_done, bytes_total, files_done, files_total] = k.figures;
            (i.view.bytes_done, i.view.bytes_total) = (bytes_done, bytes_total);
            (i.view.files_done, i.view.files_total) = (files_done, files_total);
            i.set_changed(k.changed);
            match k.failed {
                Some(why) => {
                    i.view.state = State::Failed;
                    i.view.error = Some(why);
                    // Every other reason is one of the code's own words. These few are read once,
                    // when the engine starts, and stay for as long as it runs.
                    i.view.reason = k.reason.map(|r| &*r.leak());
                }
                None => {
                    i.view.state = State::Paused;
                    i.view.paused_by = Some(PausedBy::User);
                }
            }
            items.push(i);
        }
        if !items.is_empty() {
            ps4upload_core::clog!(
                Info,
                "transfer",
                "{} unfinished from before the engine started again",
                items.len()
            );
        }
        self.kept_file = Some(file);
        self
    }

    /// What a restart keeps: everything that has not ended well, the queue's own apart.
    fn to_keep(&self) -> KeptFile {
        let items = self.items();
        let done = |id: &str| {
            items
                .iter()
                .any(|i| i.view.id == id && i.view.state == State::Done)
        };
        let transfers = items
            .iter()
            .filter(|i| {
                !i.queued
                    && !i.void
                    // Its look at the PS4 before each run is a piece of this run of the engine: sent
                    // without it, it would go over what was put there since.
                    && i.guard.is_none()
                    && !into_saves(&i.view.dest)
                    && !matches!(i.view.state, State::Done | State::Cancelled)
            })
            .map(|i| Kept {
                id: i.view.id.clone(),
                addr: i.view.addr.clone(),
                src: i.view.src.clone(),
                dest: i.view.dest.clone(),
                job_id: i.view.job_id.clone(),
                archive: i.format,
                excludes: i.opts.excludes.clone(),
                from: i.copy.as_ref().map(|c| (c.addr.clone(), c.overwrite)),
                cleared: i.copy.as_ref().is_some_and(CopyFrom::is_cleared),
                sent: i.copy.as_ref().and_then(CopyFrom::sent),
                placed: i.copy.as_ref().is_some_and(CopyFrom::is_placed),
                needs: i.needs.clone().filter(|n| !done(n)),
                failed: (i.view.state == State::Failed)
                    .then(|| i.view.error.clone().unwrap_or_default()),
                reason: (i.view.state == State::Failed)
                    .then(|| i.view.reason.map(String::from))
                    .flatten(),
                figures: [
                    i.view.bytes_done,
                    i.view.bytes_total,
                    i.view.files_done,
                    i.view.files_total,
                ],
                changed: i.changed.clone(),
            })
            .collect();
        KeptFile {
            next: self.next.load(Ordering::Relaxed),
            transfers,
        }
    }

    /// Writes the kept file when what it keeps changed. Blocking.
    pub fn save_kept(&self) {
        let Some(file) = &self.kept_file else { return };
        // Held from before the list is read: of two saves at once, the older list is not the
        // one written last.
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let now = self.to_keep();
        let entries = now.transfers.iter().map(|k| serde_json::json!(k));
        let bytes = serde_json::to_vec(&KeptEntries {
            next: now.next,
            transfers: entries.chain(self.not_read.iter().cloned()).collect(),
        })
        .unwrap_or_default();
        // Figures alone are no reason to write.
        let mut plain = now;
        plain.transfers.iter_mut().for_each(|k| k.figures = [0; 4]);
        if *kept == plain {
            return;
        }
        match crate::settings_store::write_atomic(file, &bytes) {
            Ok(()) => *kept = plain,
            Err(e) => {
                ps4upload_core::clog!(Warn, "transfer", "cannot save {}: {e}", file.display())
            }
        }
    }

    /// Looks after the transfers from now on: what has not ended is kept on the disk, and one
    /// whose PS4 went away goes on when `probe` says the helper answers there again.
    /// False when it looks after them already.
    pub fn tend(self: &Arc<Self>, probe: Probe) -> bool {
        if self.tended.swap(true, Ordering::SeqCst) {
            return false;
        }
        let me = self.clone();
        tokio::spawn(async move {
            let mut looked = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let m = me.clone();
                let _ = tokio::task::spawn_blocking(move || m.save_kept()).await;
                if looked.elapsed() >= Duration::from_secs(10) {
                    me.bring_back(&probe).await;
                    looked = Instant::now();
                }
            }
        });
        true
    }

    /// Runs again what failed because its PS4 went away, where the PS4 is back (for a copy between
    /// two, both: a try while the one it is read from is still off would be used up for nothing).
    pub async fn bring_back(self: &Arc<Self>, probe: &Probe) {
        let away: Vec<(String, Vec<String>, Arc<Client>)> = {
            let items = self.items();
            items
                .iter()
                .enumerate()
                // Someone sent it again themselves meanwhile: that one counts.
                .filter(|(at, i)| {
                    i.comes_back
                        && i.view.state == State::Failed
                        && !items[at + 1..].iter().any(|o| {
                            (&o.view.addr, &o.view.src, &o.view.dest)
                                == (&i.view.addr, &i.view.src, &i.view.dest)
                        })
                })
                .map(|(_, i)| {
                    let ps4s = [Some(i.view.addr.clone()), i.view.from_addr.clone()];
                    let ps4s = ps4s.into_iter().flatten().collect();
                    (i.view.id.clone(), ps4s, i.client.clone())
                })
                .collect()
        };
        let mut answers: HashMap<String, bool> = HashMap::new();
        for (id, ps4s, client) in away {
            let mut up = true;
            for addr in ps4s {
                up = match answers.get(&addr) {
                    Some(up) => *up,
                    None => {
                        let up = probe(addr.clone()).await;
                        answers.insert(addr.clone(), up);
                        up
                    }
                };
                if !up {
                    break;
                }
            }
            if up {
                if let Some(i) = self.items().iter_mut().find(|i| i.view.id == id) {
                    i.came_back.0 += 1;
                }
                ps4upload_core::clog!(Info, "transfer", "{id}: the PS4 is back, going on");
                self.retry(client, &id);
            }
        }
    }

    /// The engine's queue runs this transfer.
    pub fn runs_for_the_queue(&self, id: &str) {
        if let Some(i) = self.items().iter_mut().find(|i| i.view.id == id) {
            i.queued = true;
            i.comes_back = false;
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// New settings: the next upload to start (or resume) uses them.
    pub fn set_settings(&self, s: Settings) -> std::io::Result<()> {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
        if let Some(file) = &self.settings_file {
            crate::settings_store::write(
                file,
                &crate::settings_store::TRANSFER_SETTINGS,
                &serde_json::to_vec(&s).unwrap_or_default(),
            )?;
        }
        ps4upload_core::clog!(
            Info,
            "transfer",
            "speed limit: {}",
            s.cap_bps()
                .map_or("none".to_string(), |b| format!("{b} bytes/s"))
        );
        Ok(())
    }

    fn tuning_now(&self) -> Tuning {
        let mut t = self.tuning.clone();
        let s = self.settings();
        if let Some(cap) = s.cap_bps() {
            t.bandwidth_cap = Some(cap);
        }
        t.readback = t.readback && s.verify_writes;
        t
    }

    fn items(&self) -> std::sync::MutexGuard<'_, Vec<Item>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self) -> Vec<View> {
        self.items().iter().map(|i| i.view.clone()).collect()
    }

    pub fn get(&self, id: &str) -> Option<View> {
        self.items()
            .iter()
            .find(|i| i.view.id == id)
            .map(|i| i.view.clone())
    }

    /// Whether a transfer waits or runs for this console, or is copied from it (the engine's
    /// queue waits for it).
    pub fn busy_on(&self, addr: &str) -> bool {
        let host = ps4upload_ava1::client::host_of(addr);
        self.items().iter().any(|i| {
            matches!(i.view.state, State::Queued | State::Running)
                && (ps4upload_ava1::client::host_of(&i.view.addr) == host
                    || i.view
                        .from_addr
                        .as_deref()
                        .is_some_and(|a| ps4upload_ava1::client::host_of(a) == host))
        })
    }

    /// The failed transfers that go on by themselves when their PS4 is back.
    pub fn come_back_ids(&self) -> HashSet<String> {
        self.items()
            .iter()
            .filter(|i| i.comes_back && i.view.state == State::Failed)
            .map(|i| i.view.id.clone())
            .collect()
    }

    /// The transfers the engine's queue runs: it speaks of them (alert_watch.rs).
    pub fn queued_ids(&self) -> HashSet<String> {
        self.items()
            .iter()
            .filter(|i| i.queued)
            .map(|i| i.view.id.clone())
            .collect()
    }

    /// The PS4s an upload waits for: one that runs and has not moved for a while, and one that
    /// goes on by itself when its PS4 is back.
    pub fn waits_for(&self) -> Vec<String> {
        self.items()
            .iter()
            .filter(|i| match i.view.state {
                State::Running => i.view.stalled && i.pausing.is_none(),
                State::Failed => i.comes_back,
                _ => false,
            })
            .map(|i| ps4upload_ava1::client::host_of(&i.view.addr))
            .collect()
    }

    /// A transfer that is not over reads `src`, something in it, or a folder it is in.
    pub fn reads(&self, src: &str) -> bool {
        let src = std::path::Path::new(src);
        self.items().iter().any(|i| {
            let theirs = std::path::Path::new(&i.view.src);
            !i.view.state.ended() && (theirs.starts_with(src) || src.starts_with(theirs))
        })
    }

    /// Whether any transfer runs.
    pub fn any_running(&self) -> bool {
        self.items().iter().any(|i| i.view.state == State::Running)
    }

    /// Whether the transfer that runs on this console has not moved for a while: its PS4 does not
    /// answer, so a helper sent there now is what it waits for, not what would cut it off.
    pub fn stuck_on(&self, addr: &str) -> bool {
        let host = ps4upload_ava1::client::host_of(addr);
        self.items().iter().any(|i| {
            i.view.state == State::Running
                && i.view.stalled
                && ps4upload_ava1::client::host_of(&i.view.addr) == host
        })
    }

    /// Adds a transfer and starts it when the console is free. `src` must exist.
    pub fn add(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
    ) -> std::io::Result<String> {
        self.add_job(client, addr, src, dest, None, false)
    }

    /// [`Self::add`] with the upload job's id: the same id as an earlier transfer of the same
    /// files resumes it (what the PS4 already holds is not sent again). `held`: it is added
    /// paused, and waits for a resume.
    pub fn add_job(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        job_id: Option<[u8; 16]>,
        held: bool,
    ) -> std::io::Result<String> {
        self.push(
            client,
            addr,
            src,
            dest,
            job_id,
            None,
            OpenOptions::default(),
            None,
            None,
            held,
            None,
        )
    }

    /// [`Self::add`] for one of a save's files: `guard` has its say before each run, Retry too.
    /// With `needs` it starts only once that transfer is done, waits while that one failed or is
    /// paused (a retry of it lets this one go), and is cancelled when that one is cancelled or
    /// forgotten.
    pub fn add_guarded(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        needs: Option<&str>,
        guard: Guard,
    ) -> std::io::Result<String> {
        let opts = OpenOptions::default();
        let needs = needs.map(str::to_string);
        self.push(
            client,
            addr,
            src,
            dest,
            None,
            None,
            opts,
            None,
            needs,
            false,
            Some(guard),
        )
    }

    /// Lists a transfer that never ran, as failed for good with `error` as its words.
    pub fn add_failed(
        &self,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        error: String,
    ) {
        let id = format!("t{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let src = src.to_string_lossy().into_owned();
        let opts = OpenOptions::default();
        let mut item = Item::new(
            id.clone(),
            client,
            addr,
            src,
            dest,
            [0; 16],
            None,
            opts,
            None,
            None,
        );
        item.view.state = State::Failed;
        self.items().push(item);
        self.void(&id, error);
    }

    /// Ends a transfer that did not finish as failed for good, with `error` as its words: a
    /// retry is refused from then on. False when it is not there, runs or is done.
    pub fn void(&self, id: &str, error: String) -> bool {
        let mut items = self.items();
        let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
            return false;
        };
        if matches!(i.view.state, State::Running | State::Done) {
            return false;
        }
        i.void = true;
        i.view.state = State::Failed;
        i.view.error = Some(error);
        i.view.reason = Some("undone");
        i.view.paused_by = None;
        i.view.send_now = false;
        i.send_now_at = None;
        true
    }

    /// Ends a copy another device took over (`remote_sends`): failed with `taken_over`, never
    /// going on by itself or by Retry. False while it still runs, or when it is not there.
    pub fn taken_over(&self, id: &str, by: &str) -> bool {
        let mut items = self.items();
        let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
            return false;
        };
        if i.view.state == State::Running {
            return false;
        }
        i.void = true;
        i.comes_back = false;
        i.view.state = State::Failed;
        i.view.error = Some(format!("{by} took this copy over"));
        i.view.reason = Some(crate::remote_sends::TAKEN_OVER);
        i.view.paused_by = None;
        i.view.send_now = false;
        i.send_now_at = None;
        true
    }

    /// Adds an archive transfer: `archive` is extracted on the way into the PS4 folder `dest`.
    /// `job_id` resumes an earlier one, as for [`Self::add_job`].
    #[allow(clippy::too_many_arguments)]
    pub fn add_archive(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        archive: PathBuf,
        format: Format,
        opts: OpenOptions,
        dest: String,
        job_id: Option<[u8; 16]>,
        held: bool,
    ) -> std::io::Result<String> {
        self.push(
            client,
            addr,
            archive,
            dest,
            job_id,
            Some(format),
            opts,
            None,
            None,
            held,
            None,
        )
    }

    /// Adds a copy: `src` on the PS4 `from` goes into the folder `dest` of the PS4 `addr`.
    /// `job_id` takes up an earlier copy of the same files (one another device started).
    #[allow(clippy::too_many_arguments)]
    pub fn add_copy(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        from: CopyFrom,
        job_id: Option<[u8; 16]>,
        held: bool,
    ) -> std::io::Result<String> {
        let opts = OpenOptions::default();
        self.push(
            client,
            addr,
            src,
            dest,
            job_id,
            None,
            opts,
            Some(from),
            None,
            held,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        job_id: Option<[u8; 16]>,
        format: Option<Format>,
        opts: OpenOptions,
        copy: Option<CopyFrom>,
        needs: Option<String>,
        held: bool,
        guard: Option<Guard>,
    ) -> std::io::Result<String> {
        let job_id: [u8; 16] = match job_id {
            Some(j) => {
                // This one resumes it: what is left of the earlier one goes.
                let host = ps4upload_ava1::client::host_of(&addr);
                self.items().retain(|i| {
                    i.job_id != j
                        || i.void
                        || !matches!(i.view.state, State::Paused | State::Failed)
                        || ps4upload_ava1::client::host_of(&i.view.addr) != host
                });
                j
            }
            None => ava1::keys::random_bytes()?,
        };
        let id = format!("t{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let src = src.to_string_lossy().into_owned();
        let mut item = Item::new(
            id.clone(),
            client,
            addr.clone(),
            src,
            dest,
            job_id,
            format,
            opts,
            copy,
            needs,
        );
        item.guard = guard;
        if held {
            item.view.state = State::Paused;
            item.view.paused_by = Some(PausedBy::User);
        }
        self.items().push(item);
        ps4upload_core::clog!(
            Info,
            "transfer",
            "{id} {}",
            if held { "added paused" } else { "queued" }
        );
        self.forget_old();
        self.pump(&addr);
        Ok(id)
    }

    /// Drops the ended transfers past [`MAX_ENDED`], those that ended first. By their end, not
    /// their start: an upload of hours went as soon as it was over, before the queue that waited
    /// for it had looked. One that waits, runs or is paused always stays.
    fn forget_old(&self) {
        let mut items = self.items();
        items.iter_mut().for_each(Item::note_end);
        let mut ends: Vec<(Instant, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(at, i)| Some((i.ended?, at)))
            .collect();
        let over = ends.len().saturating_sub(MAX_ENDED);
        if over > 0 {
            ends.sort_unstable();
            let gone: HashSet<usize> = ends[..over].iter().map(|(_, at)| *at).collect();
            let mut at = 0..;
            items.retain(|_| at.next().is_none_or(|at| !gone.contains(&at)));
        }
    }

    /// Takes a failed transfer off the list: what it read is going, so it cannot be tried again.
    pub(crate) fn drop_failed(&self, id: &str) {
        self.items()
            .retain(|i| i.view.id != id || i.view.state != State::Failed);
    }

    /// Stops a queued, paused or running transfer (a finished one is left as it is).
    pub fn cancel(self: &Arc<Self>, id: &str) -> Change {
        let addr = {
            let mut items = self.items();
            let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            i.cancel.store(true, Ordering::Relaxed);
            i.pausing = None;
            i.comes_back = false;
            if matches!(i.view.state, State::Queued | State::Paused) {
                i.view.state = State::Cancelled;
                i.view.paused_by = None;
                i.view.speed_bps = 0;
                i.send_now_at = None;
                i.view.send_now = false;
            }
            i.view.addr.clone()
        };
        self.settle_send_now(&addr);
        self.pump(&addr);
        Change::Ok
    }

    /// Runs a failed or cancelled transfer again as the same job: it resumes.
    pub fn retry(self: &Arc<Self>, client: Arc<Client>, id: &str) -> Change {
        let addr = {
            let mut items = self.items();
            let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            if i.void || !matches!(i.view.state, State::Failed | State::Cancelled) {
                return Change::NotNow(i.view.state);
            }
            i.client = client;
            i.view.state = State::Queued;
            i.view.error = None;
            i.view.reason = None;
            i.view.speed_bps = 0;
            i.view.addr.clone()
        };
        self.pump(&addr);
        Change::Ok
    }

    /// A waiting transfer is skipped until resumed; a running one stops, keeps what landed and
    /// says `paused` once it has stopped.
    pub fn pause(self: &Arc<Self>, id: &str) -> Change {
        self.pause_as(id, PausedBy::User)
    }

    fn pause_as(self: &Arc<Self>, id: &str, why: PausedBy) -> Change {
        let addr = {
            let mut items = self.items();
            let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            match i.view.state {
                State::Queued => {
                    i.view.state = State::Paused;
                    i.view.paused_by = Some(why);
                    // A transfer paused by the person no longer goes ahead of the others.
                    if why == PausedBy::User {
                        i.send_now_at = None;
                        i.view.send_now = false;
                    }
                }
                State::Paused => {
                    // The person's pause is the one that counts.
                    if why == PausedBy::User {
                        i.view.paused_by = Some(PausedBy::User);
                    }
                }
                // Stopping already, because the person cancelled or paused it: an upload sent now
                // does not turn that into a pause that ends by itself.
                State::Running
                    if i.pausing == Some(PausedBy::User)
                        || (i.pausing.is_none() && i.cancel.load(Ordering::Relaxed)) => {}
                State::Running => {
                    i.pausing = Some(why);
                    i.cancel.store(true, Ordering::Relaxed);
                    if why == PausedBy::User {
                        i.send_now_at = None;
                        i.view.send_now = false;
                    }
                }
                s => return Change::NotNow(s),
            }
            i.view.addr.clone()
        };
        if why == PausedBy::User {
            self.settle_send_now(&addr);
            // What that put back in line starts when nothing runs there.
            self.pump(&addr);
        }
        Change::Ok
    }

    /// A paused transfer waits for its turn again (its place is where it was).
    pub fn resume(self: &Arc<Self>, id: &str) -> Change {
        let addr = {
            let mut items = self.items();
            let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            match i.view.state {
                State::Paused => {
                    i.view.state = State::Queued;
                    i.view.paused_by = None;
                }
                State::Queued => {}
                s => return Change::NotNow(s),
            }
            i.view.addr.clone()
        };
        self.pump(&addr);
        Change::Ok
    }

    /// Runs a waiting or paused transfer next: the one running now (unless it was sent now too)
    /// pauses for it and goes on by itself afterwards.
    pub fn send_now(self: &Arc<Self>, id: &str) -> Change {
        let (addr, to_pause) = {
            let mut items = self.items();
            let Some(at) = items.iter().position(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            let state = items[at].view.state;
            if !matches!(state, State::Queued | State::Paused | State::Running) {
                return Change::NotNow(state);
            }
            if state == State::Running {
                // Already going: nothing to jump.
                return Change::Ok;
            }
            let stamp = self.send_now_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let i = &mut items[at];
            i.send_now_at = Some(stamp);
            i.view.send_now = true;
            i.view.state = State::Queued;
            i.view.paused_by = None;
            let addr = i.view.addr.clone();
            let host = ps4upload_ava1::client::host_of(&addr);
            let to_pause = items
                .iter()
                .find(|o| {
                    o.view.state == State::Running
                        && o.send_now_at.is_none()
                        && ps4upload_ava1::client::host_of(&o.view.addr) == host
                })
                .map(|o| o.view.id.clone());
            (addr, to_pause)
        };
        match to_pause {
            Some(running) => {
                // Its end starts the one sent now.
                let _ = self.pause_as(&running, PausedBy::SendNow);
            }
            None => self.pump(&addr),
        }
        Change::Ok
    }

    /// No transfer sent now waits or runs on this console: the ones paused for them go back in
    /// line.
    fn settle_send_now(self: &Arc<Self>, addr: &str) {
        let host = ps4upload_ava1::client::host_of(addr);
        let mut items = self.items();
        let on = |i: &Item| ps4upload_ava1::client::host_of(&i.view.addr) == host;
        if items.iter().any(|i| {
            on(i)
                && i.send_now_at.is_some()
                && matches!(i.view.state, State::Queued | State::Running)
        }) {
            return;
        }
        for i in items.iter_mut().filter(|i| on(i)) {
            if i.view.state == State::Paused && i.view.paused_by == Some(PausedBy::SendNow) {
                i.view.state = State::Queued;
                i.view.paused_by = None;
            }
        }
    }

    fn update(&self, id: &str, run: u64, f: impl FnOnce(&mut View)) {
        if let Some(i) = self
            .items()
            .iter_mut()
            .find(|i| i.view.id == id && i.run == run)
        {
            f(&mut i.view);
            i.note_end();
        }
    }

    /// Starts the console's next transfer, when none runs there.
    fn pump(self: &Arc<Self>, addr: &str) {
        let host = ps4upload_ava1::client::host_of(addr);
        let start = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains(&host) {
                return;
            }
            let mut items = self.items();
            // What each transfer that another waits for has come to.
            let waited: HashMap<String, Option<State>> = items
                .iter()
                .filter_map(|i| i.needs.clone())
                .map(|n| {
                    let state = items.iter().find(|i| i.view.id == n).map(|i| i.view.state);
                    (n, state)
                })
                .collect();
            // A file follows the one it belongs with: cancelled or failed with it, and waiting
            // again once that one is tried again. It never goes on its own.
            for i in items.iter_mut() {
                let Some(other) = i.needs.as_ref().and_then(|n| waited.get(n)) else {
                    continue;
                };
                let waits_for_it =
                    i.view.state == State::Failed && i.view.reason == Some(OTHER_HALF) && !i.void;
                let gone = matches!(other, None | Some(State::Cancelled));
                let failed = *other == Some(State::Failed);
                if gone && (matches!(i.view.state, State::Queued | State::Paused) || waits_for_it) {
                    i.view.state = State::Cancelled;
                    i.view.error = None;
                    i.view.reason = None;
                    i.view.paused_by = None;
                    i.view.send_now = false;
                    i.send_now_at = None;
                } else if failed && i.view.state == State::Queued {
                    i.view.state = State::Failed;
                    i.view.reason = Some(OTHER_HALF);
                    i.view.error = Some(
                        "the file this one belongs with did not arrive, so this one was not \
                         sent: retry that one"
                            .into(),
                    );
                    i.view.send_now = false;
                    i.send_now_at = None;
                } else if waits_for_it && !gone && !failed {
                    i.view.state = State::Queued;
                    i.view.error = None;
                    i.view.reason = None;
                }
            }
            let on = |i: &Item| {
                i.view.state == State::Queued
                    && ps4upload_ava1::client::host_of(&i.view.addr) == host
                    && i.needs
                        .as_ref()
                        .is_none_or(|n| waited.get(n) == Some(&Some(State::Done)))
            };
            let next = items
                .iter()
                .enumerate()
                .filter(|(_, i)| on(i) && i.send_now_at.is_some())
                .min_by_key(|(_, i)| i.send_now_at)
                .map(|(at, _)| at)
                .or_else(|| items.iter().position(on));
            let Some(at) = next else { return };
            running.insert(host.clone());
            let i = &mut items[at];
            i.cancel = Arc::new(AtomicBool::new(false));
            i.pausing = None;
            i.run += 1;
            i.view.state = State::Running;
            i.ended = None;
            i.view.error = None;
            i.view.reason = None;
            i.view.stalled = false;
            i.view.stalled_s = 0;
            (
                i.view.id.clone(),
                i.client.clone(),
                i.view.addr.clone(),
                PathBuf::from(&i.view.src),
                i.view.dest.clone(),
                i.job_id,
                i.cancel.clone(),
                i.run,
                i.view.archive.is_some().then(|| i.opts.clone()),
                i.copy.clone(),
                i.guard.clone(),
            )
        };
        let me = self.clone();
        tokio::spawn(async move {
            let (id, client, addr, src, dest, job_id, cancel, run, archive, copy, guard) = start;
            me.run_one(
                &id, &client, &addr, &src, &dest, job_id, cancel, run, archive, copy, guard,
            )
            .await;
            me.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&host);
            me.settle_send_now(&addr);
            me.pump(&addr);
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_one(
        &self,
        id: &str,
        client: &Arc<Client>,
        addr: &str,
        src: &std::path::Path,
        dest: &str,
        job_id: [u8; 16],
        cancel: Arc<AtomicBool>,
        run: u64,
        // Some for an archive: its password and exclusions.
        archive: Option<OpenOptions>,
        // Some for a copy from another PS4.
        copy: Option<CopyFrom>,
        guard: Option<Guard>,
    ) {
        let from = src.to_string_lossy();
        ps4upload_core::clog!(
            Info,
            "transfer",
            "{id} started: {} -> {dest}{}",
            // (A link can hold a key: never written down whole.)
            if crate::link::is_link(&from) {
                crate::link::shown(&from)
            } else {
                from.to_string()
            },
            if archive.is_some() {
                " (extracting)"
            } else {
                ""
            }
        );
        let progress = Arc::new(Progress::default());
        // What an earlier run noticed: the sender drops the files this one reads again.
        if let Some(i) = self.items().iter().find(|i| i.view.id == id) {
            *progress.changed_files.lock().unwrap() = i.changed.clone();
            let had = [
                (&progress.damaged_blocks, i.view.damaged_blocks),
                (&progress.files_restarted, i.view.files_restarted),
            ];
            had.iter().for_each(|(n, v)| n.store(*v, Ordering::Relaxed));
        }
        let mut tuning = self.tuning_now();
        if into_saves(dest) {
            tuning.away_limit = Some(SAVE_AWAY);
        }
        let stall_after = self.stall_after.unwrap_or(STALL_AFTER);
        let fut = async {
            for ps4 in copy.iter().map(|c| c.addr.as_str()).chain([addr]) {
                crate::just_there::wait_unless(client, ps4, &cancel).await;
            }
            if let Some(guard) = &guard {
                guard().await?;
            }
            match (archive, &copy) {
                (None, Some(from)) => {
                    let path = src.to_string_lossy();
                    let name = path.rsplit('/').next().unwrap_or_default();
                    let target = join_remote(dest, name);
                    copy_between(
                        client.clone(),
                        &from.addr,
                        &path,
                        client,
                        addr,
                        job_id,
                        dest,
                        progress.clone(),
                        cancel.clone(),
                        &tuning,
                        |c| async move {
                            crate::console_copy::clear(client, addr, &target, from, &c).await
                        },
                    )
                    .await
                }
                (Some(mut opts), _) => {
                    // One of an earlier engine has none: a typed one is not kept, a saved one is
                    // looked up again.
                    if let Some(saved) = self.passwords.get() {
                        opts.password = saved.password_for(src, opts.password, &cancel).await;
                    }
                    upload_archive(
                        client,
                        addr,
                        job_id,
                        src,
                        opts,
                        dest,
                        progress.clone(),
                        cancel.clone(),
                        &tuning,
                    )
                    .await
                }
                (None, None) if from_a_link(src) => {
                    crate::link::send(
                        client,
                        addr,
                        job_id,
                        &src.to_string_lossy(),
                        dest,
                        progress.clone(),
                        cancel.clone(),
                        &tuning,
                    )
                    .await
                }
                (None, None) if from_a_source(src) => {
                    crate::sources::stream::send(
                        client,
                        addr,
                        job_id,
                        &src.to_string_lossy(),
                        dest,
                        progress.clone(),
                        cancel.clone(),
                        &tuning,
                    )
                    .await
                }
                (None, None) => {
                    upload(
                        client,
                        addr,
                        job_id,
                        src,
                        dest,
                        progress.clone(),
                        cancel.clone(),
                        &tuning,
                    )
                    .await
                }
            }
        };
        tokio::pin!(fut);
        let mut tick = tokio::time::interval(TICK.min(stall_after));
        let (mut last_at, mut last_sent) = (Instant::now(), 0u64);
        let mut last_written = progress.bytes_durable.load(Ordering::Relaxed);
        let (mut moved_at, mut moved_mark) = (Instant::now(), 0u64);
        let result = loop {
            tokio::select! {
                r = &mut fut => break r,
                _ = tick.tick() => {
                    let sent = progress.bytes_sent.load(Ordering::Relaxed);
                    let mark = sent + progress.bytes_durable.load(Ordering::Relaxed);
                    if mark != moved_mark {
                        (moved_at, moved_mark) = (Instant::now(), mark);
                    }
                    let still = moved_at.elapsed();
                    let dt = last_at.elapsed().as_secs_f64();
                    let speed = if dt > 0.0 { (sent.saturating_sub(last_sent) as f64 / dt) as u64 } else { 0 };
                    let written = progress.bytes_durable.load(Ordering::Relaxed);
                    let written_bps = if dt > 0.0 { (written.saturating_sub(last_written) as f64 / dt) as u64 } else { 0 };
                    (last_at, last_sent, last_written) = (Instant::now(), sent, written);
                    self.update(id, run, |v| {
                        fill(v, &progress);
                        v.speed_bps = speed;
                        v.written_bps = written_bps;
                        v.bottleneck = bottleneck_name(progress.bottleneck.load(Ordering::Relaxed));
                        v.stalled = still >= stall_after;
                        v.stalled_s = if v.stalled { still.as_secs() } else { 0 };
                    });
                }
            }
        };
        let changed = progress.changed_files.lock().unwrap().clone();
        let auto_resume = self.settings().auto_resume;
        let (result, pausing) = {
            // One lock for all of it: a Cancel or a Pause comes before this end or after it.
            let mut items = self.items();
            // Its last try can end with an error of its own after someone stopped it. It is
            // stopped all the same: as failed it would go on by itself later.
            let result = result.map_err(|e| {
                if cancel.load(Ordering::Relaxed) && e.reason != "cancelled" {
                    ps4upload_core::clog!(
                        Info,
                        "transfer",
                        "{id} was stopped; its last try: {} ({})",
                        e.message,
                        e.reason
                    );
                    ps4upload_ava1::UploadError {
                        reason: "cancelled",
                        ..e
                    }
                } else {
                    e
                }
            });
            let mut pausing = None;
            if let Some(i) = items.iter_mut().find(|i| i.view.id == id && i.run == run) {
                i.set_changed(changed.clone());
                pausing = i.pausing.take();
                show_end(&mut i.view, &progress, &result, pausing);
                let gone = matches!(&result, Err(e) if went_away(e.reason));
                let had = i.view.bytes_done;
                if had > i.came_back.1 {
                    i.came_back = (0, had);
                }
                // One that never sent a byte is for the person (the helper was not running).
                i.comes_back = gone
                    && auto_resume
                    && !i.queued
                    && !into_saves(&i.view.dest)
                    && had > 0
                    && i.came_back.0 < COMES_BACK;
                i.note_end();
                // A transfer sent now that ended no longer goes ahead.
                if i.view.state.ended() {
                    i.send_now_at = None;
                }
            }
            (result, pausing)
        };
        let (blocks, files) = (
            progress.damaged_blocks.load(Ordering::Relaxed),
            progress.files_restarted.load(Ordering::Relaxed),
        );
        if blocks + files > 0 {
            ps4upload_core::clog!(
                Warn,
                "transfer",
                "{id}: {blocks} block(s) of 1 MiB arrived damaged and were sent again, {files} \
                 file(s) were sent again from their start: check the network and this computer's \
                 memory"
            );
        }
        if result.is_ok() && !changed.is_empty() {
            let some: Vec<&str> = changed.iter().take(5).map(String::as_str).collect();
            ps4upload_core::clog!(
                Warn,
                "transfer",
                "{id}: {} file(s) were written to while they were being sent, so the PS4 may have \
                 a mix of old and new: {}",
                changed.len(),
                some.join(", ")
            );
        }
        match result {
            Ok(up) => ps4upload_core::clog!(
                Info,
                "transfer",
                "{id} done: {} files, {} bytes ({} sent this run, read back: {})",
                up.files,
                up.bytes,
                up.sent,
                up.readback
            ),
            Err(e) if e.reason == "cancelled" && pausing.is_some() => {
                ps4upload_core::clog!(Info, "transfer", "{id} paused")
            }
            Err(e) => {
                ps4upload_core::clog!(Warn, "transfer", "{id} ended: {} ({})", e.message, e.reason)
            }
        }
    }
}

/// Writes how a run ended into its view.
fn show_end(
    v: &mut View,
    progress: &Progress,
    result: &Result<ps4upload_ava1::Uploaded, ps4upload_ava1::UploadError>,
    pausing: Option<PausedBy>,
) {
    fill(v, progress);
    v.speed_bps = 0;
    v.written_bps = 0;
    v.bottleneck = None;
    v.stalled = false;
    v.stalled_s = 0;
    match result {
        Ok(up) => {
            v.state = State::Done;
            v.bytes_done = up.bytes;
            v.bytes_total = up.bytes;
            v.files_done = u64::from(up.files);
            v.files_total = u64::from(up.files);
            v.placed = Some(up.dest.clone());
            v.send_now = false;
        }
        Err(e) if e.reason == "cancelled" => match pausing {
            Some(why) => {
                v.state = State::Paused;
                v.paused_by = Some(why);
            }
            None => {
                v.state = State::Cancelled;
                v.send_now = false;
            }
        },
        Err(e) => {
            v.state = State::Failed;
            v.error = Some(e.message.clone());
            v.reason = Some(e.reason);
            v.send_now = false;
        }
    }
}

/// Whether `dest` is among the PS4's saved games. What goes there goes now or not at all: it was
/// asked for with no game running, and hours later the person may have played on. It never waits
/// long for its PS4, goes on by itself or comes back after a restart; only Retry sends it again,
/// and each time the PS4 is looked at first (save_pairs.rs).
fn into_saves(dest: &str) -> bool {
    dest.starts_with(crate::saves::HOME) && dest.contains("/savedata")
}

/// How long a save waits for a PS4 that stopped answering.
const SAVE_AWAY: Duration = Duration::from_secs(15);

/// Whether `src` is on a saved network source: it goes to the PS4 as it is read from there.
fn from_a_source(src: &std::path::Path) -> bool {
    src.to_str().is_some_and(crate::sources::path::is_remote)
}

/// Whether `src` is an http(s) link: this computer downloads it as it goes to the PS4.
fn from_a_link(src: &std::path::Path) -> bool {
    src.to_str().is_some_and(crate::link::is_link)
}

/// Whether an upload ended because its PS4 stopped answering.
pub fn went_away(reason: &str) -> bool {
    use ps4upload_ava1::client as c;
    matches!(reason, c::UNREACHABLE | c::HELPER_NOT_RUNNING)
}

/// Parses a job id given as 32 hex digits.
pub fn parse_job_id(text: &str) -> Option<[u8; 16]> {
    let t = text.trim();
    if t.len() != 32 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 16];
    for (k, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&t[k * 2..k * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The counters a running upload reports: what the PS4 holds durably (never more than the job).
fn fill(v: &mut View, p: &Progress) {
    v.damaged_blocks = p.damaged_blocks.load(Ordering::Relaxed);
    v.files_restarted = p.files_restarted.load(Ordering::Relaxed);
    let total = p.bytes_total.load(Ordering::Relaxed);
    if total > 0 || p.files_total.load(Ordering::Relaxed) > 0 {
        v.bytes_total = total;
        v.files_total = p.files_total.load(Ordering::Relaxed);
        v.bytes_done = p.bytes_durable.load(Ordering::Relaxed).min(total);
        v.bytes_sent = p
            .bytes_sent
            .load(Ordering::Relaxed)
            .min(total)
            .max(v.bytes_done);
        v.files_done = p.files_durable.load(Ordering::Relaxed).min(v.files_total);
    }
}

/// The word for a transfer's bottleneck (`ava1::gen::BN_*`), as `View::bottleneck` says it.
pub fn bottleneck_name(b: u8) -> Option<&'static str> {
    use ava1::gen;
    match b {
        gen::BN_NETWORK => Some("network"),
        gen::BN_SOURCE => Some("source"),
        gen::BN_DISK => Some("disk"),
        gen::BN_WORKERS => Some("workers"),
        gen::BN_CREDIT => Some("memory"),
        _ => None,
    }
}

/// A view with nothing in it, for other modules' tests.
#[cfg(test)]
pub(crate) fn blank_view() -> View {
    let client = Arc::new(
        Client::open(&crate::test_tmp::temp_path(format!(
            "ps4u-blank-view-{}",
            std::process::id()
        )))
        .unwrap(),
    );
    Item::new(
        "t0".into(),
        client,
        String::new(),
        String::new(),
        String::new(),
        [0; 16],
        None,
        OpenOptions::default(),
        None,
        None,
    )
    .view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_limit_is_in_mebibytes() {
        let s = |n: Option<f64>| Settings {
            bandwidth_cap_mbps: n,
            ..Settings::default()
        };
        assert_eq!(s(None).cap_bps(), None);
        assert_eq!(s(Some(0.0)).cap_bps(), None);
        assert_eq!(s(Some(-3.0)).cap_bps(), None);
        assert_eq!(s(Some(f64::NAN)).cap_bps(), None);
        assert_eq!(s(Some(1.0)).cap_bps(), Some(1 << 20));
        assert_eq!(s(Some(2.5)).cap_bps(), Some(5 << 19));
    }

    /// AVA1's hook for what is sent is the whole process's: one test at a time has it.
    static HOOK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Waits for `f`. A slow disk under other tests may take its time (ci, 14.0.3); half a minute in
    /// which nothing moved, or three in all, is a failure.
    async fn until(t: &Transfers, id: &str, f: impl Fn(&View) -> bool) -> View {
        let begun = Instant::now();
        let (mut moved_at, mut last) = (begun, (0, 0));
        loop {
            let v = t.get(id);
            if let Some(v) = v.clone().filter(&f) {
                return v;
            }
            let now = v.as_ref().map_or((0, 0), |v| (v.bytes_sent, v.bytes_done));
            if now != last {
                (moved_at, last) = (Instant::now(), now);
            }
            assert!(
                moved_at.elapsed() < Duration::from_secs(30)
                    && begun.elapsed() < Duration::from_secs(180),
                "{id} never got there: {v:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A file something still writes to arrives as a mix. That is said, and it is not forgotten by
    /// a pause or a restart; one that is read again from its start is clean.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_changes_while_it_is_sent_is_named() {
        use std::io::{Seek, SeekFrom, Write};
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        // More than the sender reads ahead (96 MiB): its end is still unread at its first block.
        // (A sparse file: next to nothing is written to the disk for it.)
        let src = node.local_file("big.bin", b"HOLDHERE");
        let big = std::fs::OpenOptions::new().write(true).open(&src).unwrap();
        big.set_len(160 << 20).unwrap();
        drop(big);
        // The sender waits at that file's first block until the test has done its part, however
        // slow the disk or the PS4's side is.
        let _hook = HOOK.lock().await;
        let gate = Arc::new((AtomicBool::new(false), AtomicBool::new(false)));
        let (held, open) = (
            || gate.0.load(Ordering::SeqCst),
            || gate.1.store(true, Ordering::SeqCst),
        );
        let at_gate = gate.clone();
        ava1::damage::test::set(Some(Box::new(move |_, off, data| {
            if off == 0 && data.starts_with(b"HOLDHERE") {
                at_gate.0.store(true, Ordering::SeqCst);
                while !at_gate.1.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        })));
        let calm = node.local_file("calm.bin", &vec![2u8; 2 << 20]);
        let kept = node.scratch().join("transfers.json");
        let engine = || {
            let quick = Tuning {
                backoff: Some(Duration::from_millis(20)),
                ..Tuning::default()
            };
            Arc::new(Transfers::new(quick).with_kept_file(kept.clone(), &node.client))
        };
        let add = |t: &Arc<Transfers>, src: &PathBuf| {
            let (to, dest) = (node.console(), "/data".into());
            t.add(node.client.clone(), to, src.clone(), dest).unwrap()
        };
        let first = engine();
        let id = add(&first, &src);
        until(&first, &id, |_| held()).await;
        // Same size, other content, while it is being read.
        let mut f = std::fs::OpenOptions::new().write(true).open(&src).unwrap();
        f.seek(SeekFrom::End(-4096)).unwrap();
        f.write_all(&[9u8; 4096]).unwrap();
        drop(f);
        open();
        let v = until(&first, &id, |v| v.state.ended()).await;
        assert_eq!(v.state, State::Done, "{v:?}");
        assert_eq!(
            (v.changed_count, &v.changed_files[..]),
            (1, &["big.bin".to_string()][..])
        );

        let id = add(&first, &calm);
        let v = until(&first, &id, |v| v.state.ended()).await;
        assert_eq!((v.state, v.changed_count), (State::Done, 0), "{v:?}");

        // Over a restart: it stays named with the unfinished transfer.
        gate.0.store(false, Ordering::SeqCst);
        gate.1.store(false, Ordering::SeqCst);
        let id = add(&first, &src);
        until(&first, &id, |_| held()).await;
        assert_eq!(first.pause(&id), Change::Ok);
        open();
        until(&first, &id, |v| v.state == State::Paused).await;
        for i in first.items().iter_mut().filter(|i| i.view.id == id) {
            i.set_changed(["big.bin".to_string()].into());
        }
        first.save_kept();
        let second = engine();
        let back = second.get(&id).unwrap();
        assert_eq!(
            (back.changed_count, back.changed_files),
            (1, vec!["big.bin".to_string()])
        );
        // Not yet whole on the PS4 and unchanged since: the run that ends it finds it clean.
        assert_eq!(second.resume(&id), Change::Ok);
        let v = until(&second, &id, |v| v.state.ended()).await;
        assert_eq!((v.state, v.changed_count), (State::Done, 0), "{v:?}");
        ava1::damage::test::set(None);
    }

    /// Data damaged on the way: the block goes again alone and the transfer says so; one that is
    /// damaged every time ends it with a reason of its own.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_damaged_block_is_sent_again_and_counted() {
        const BAD: usize = (5 << 20) + 9;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let mut body = vec![3u8; 12 << 20];
        // Only this test's file is touched (the fault is the whole process's).
        body[BAD..BAD + 8].copy_from_slice(b"DAMAGEME");
        let src = node.local_file("big.bin", &body);
        let left = Arc::new(std::sync::atomic::AtomicU32::new(2));
        let times = left.clone();
        let _hook = HOOK.lock().await;
        ava1::damage::test::set(Some(Box::new(move |_, off, data| {
            let Some(at) = (BAD as u64).checked_sub(off).map(|n| n as usize) else {
                return;
            };
            if data.get(at..at + 8) == Some(b"DAMAGEME") && times.load(Ordering::SeqCst) > 0 {
                times.fetch_sub(1, Ordering::SeqCst);
                data[at] ^= 0x10;
            }
        })));
        let t = Arc::new(Transfers::new(Tuning::default()));
        let add = || {
            let (to, dest) = (node.console(), "/data".into());
            t.add(node.client.clone(), to, src.clone(), dest).unwrap()
        };
        let id = add();
        let v = until(&t, &id, |v| v.state.ended()).await;
        let counts = (v.state, v.damaged_blocks, v.files_restarted);
        assert_eq!(counts, (State::Done, 2, 0), "{v:?}");
        assert!(node.file("/data/big.bin") == Some(body.clone()));

        left.store(u32::MAX, Ordering::SeqCst);
        let id = add();
        let v = until(&t, &id, |v| v.state.ended()).await;
        ava1::damage::test::set(None);
        let why = (v.state, v.reason);
        assert_eq!(why, (State::Failed, Some("damaged")), "{v:?}");
        assert!(v.error.unwrap().contains("big.bin"));
        // The person looked at the network: the same transfer goes on and ends well.
        assert_eq!(t.retry(node.client.clone(), &id), Change::Ok);
        let v = until(&t, &id, |v| v.state.ended()).await;
        assert_eq!(v.state, State::Done, "{v:?}");
        // The last one is counted by whichever side gives up.
        assert!(
            v.damaged_blocks >= 7,
            "what was damaged before still counts"
        );
        assert!(node.file("/data/big.bin") == Some(body));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_upload_is_back_after_the_engine_starts_again() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let body: Vec<u8> = (0..12usize << 20).map(|i| (i * 7 % 251) as u8).collect();
        let big = node.local_file("big.bin", &body);
        let small = node.local_file("small.bin", b"small");
        let file = node.scratch().join("transfers.json");
        // The first one sends slowly: it has to be stopped before it is through, on a busy computer too.
        let engine = |cap: u64| {
            let pace = Tuning {
                bandwidth_cap: Some(cap),
                backoff: Some(Duration::from_millis(20)),
                ..Tuning::default()
            };
            Arc::new(Transfers::new(pace).with_kept_file(file.clone(), &node.client))
        };
        let first = engine(1 << 20);
        let add = |t: &Arc<Transfers>, src: &PathBuf| {
            t.add(
                node.client.clone(),
                node.console(),
                src.clone(),
                "/data".into(),
            )
            .unwrap()
        };
        let id = add(&first, &big);
        let waits = add(&first, &small);
        let ended = add(&first, &small);
        first.cancel(&ended);
        let v = until(&first, &id, |v| v.bytes_done >= 1 << 20).await;
        first.save_kept();
        // The engine ends here, with the upload running.
        first.cancel(&waits);
        first.cancel(&id);
        until(&first, &id, |v| v.state == State::Cancelled).await;

        let second = engine(64 << 20);
        let ids: Vec<String> = second.list().into_iter().map(|v| v.id).collect();
        assert_eq!(ids, [id.clone(), waits.clone()], "what ended stays away");
        let back = second.get(&id).unwrap();
        assert_eq!(
            (back.state, back.paused_by, &back.job_id),
            (State::Paused, Some(PausedBy::User), &v.job_id)
        );
        assert!(back.bytes_done >= 1 << 20, "{back:?}");
        assert_eq!(second.resume(&id), Change::Ok);
        until(&second, &id, |v| v.state == State::Done).await;
        assert_eq!(node.file("/data/big.bin"), Some(body));
        // A new one does not take an old one's name.
        assert!(!ids.contains(&add(&second, &small)));
        second.cancel(&waits);
        // The queue keeps its own.
        second.save_kept();
        let kept = std::fs::read_to_string(&file).unwrap();
        assert!(!kept.contains("big.bin"), "{kept}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_on_a_server_goes_straight_to_the_ps4() {
        use crate::sources::{api, pool::testing::install_global};
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        // More than one read's worth, and names a path would have to encode.
        let big: Vec<u8> = (0..9usize << 20).map(|i| (i * 11 % 253) as u8).collect();
        let server = install_global(&[
            ("/stream/My Game/eboot.bin", big.as_slice()),
            ("/stream/My Game/sub/50% done.txt", b"half"),
            ("/stream/My Game/empty.bin", b""),
        ]);
        let source = serde_json::from_value(serde_json::json!({
            "source": {"name": "NAS", "protocol": "smb", "host": "10.0.0.5", "share": "g"},
            "password": "x"
        }));
        let answer = api::add_connection(&server, source.unwrap()).await;
        let body = axum::body::to_bytes(answer.into_body(), 1 << 20)
            .await
            .unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let nas = saved["id"].as_str().unwrap();
        let t = Arc::new(Transfers::default());
        let send = |what: &str| {
            let src = PathBuf::from(format!("remote://{nas}/stream/{what}"));
            t.add(node.client.clone(), node.console(), src, "/data/up".into())
                .unwrap()
        };
        let id = send("My Game");
        let v = until(&t, &id, |v| v.state.ended()).await;
        assert_eq!((v.state, v.error), (State::Done, None));
        assert_eq!((v.files_total, v.bytes_total), (3, big.len() as u64 + 4));
        assert_eq!(node.file("/data/up/My Game/eboot.bin"), Some(big.clone()));
        assert_eq!(
            node.file("/data/up/My Game/sub/50% done.txt").as_deref(),
            Some(&b"half"[..])
        );
        // One file, and one that is not there.
        let id = send("My Game/eboot.bin");
        let v = until(&t, &id, |v| v.state.ended()).await;
        assert_eq!(v.placed.as_deref(), Some("/data/up/eboot.bin"));
        assert_eq!(node.file("/data/up/eboot.bin"), Some(big));
        let id = send("gone.bin");
        let v = until(&t, &id, |v| v.state.ended()).await;
        assert_eq!((v.state, v.reason), (State::Failed, Some("source_server")));
        // Names the share made up: the game would not start with them.
        server_add("/stream/Bad/C69YSY~1.TXT");
        let id = send("Bad");
        let v = until(&t, &id, |v| v.state.ended()).await;
        assert_eq!(v.reason, Some("source_names_made_up"), "{:?}", v.error);

        fn server_add(p: &str) {
            install_global(&[(p, b"x")]);
        }
    }

    /// A look before the first byte that says it began, waits until it is let go, and answers
    /// `end`: it holds a transfer at the moment a test is about.
    fn held_until(
        go: &Arc<tokio::sync::Semaphore>,
        began: &Arc<AtomicBool>,
        end: Result<(), ps4upload_ava1::UploadError>,
    ) -> Guard {
        let (go, began) = (go.clone(), began.clone());
        Arc::new(move || {
            let (go, began, end) = (go.clone(), began.clone(), end.clone());
            Box::pin(async move {
                began.store(true, Ordering::SeqCst);
                drop(go.acquire().await.unwrap());
                end
            })
        })
    }

    /// Someone cancels or pauses the running upload, and before it has stopped another one is sent
    /// now: the first stays cancelled or paused, whatever its last try ended with.
    #[tokio::test(flavor = "multi_thread")]
    async fn send_now_does_not_undo_a_cancel_or_a_pause() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let (a, b) = (
            node.local_file("a.bin", b"first"),
            node.local_file("b.bin", b"second"),
        );
        let lost = || ps4upload_ava1::UploadError {
            reason: ps4upload_ava1::client::UNREACHABLE,
            message: "the PS4 stopped answering".into(),
            source: None,
        };
        for (cancel, end) in [
            (true, Ok(())),
            (false, Ok(())),
            (true, Err(lost())),
            (false, Err(lost())),
        ] {
            let t = Arc::new(Transfers::default());
            let (go, began) = (Arc::new(tokio::sync::Semaphore::new(0)), Arc::default());
            let guard = held_until(&go, &began, end.clone());
            let (c, to) = (node.client.clone(), node.console());
            let first = t
                .add_guarded(c, to, a.clone(), "/data".into(), None, guard)
                .unwrap();
            let (c, to) = (node.client.clone(), node.console());
            let second = t.add(c, to, b.clone(), "/data".into()).unwrap();
            until(&t, &first, |_| began.load(Ordering::SeqCst)).await;
            let want = if cancel {
                assert_eq!(t.cancel(&first), Change::Ok);
                (State::Cancelled, None)
            } else {
                assert_eq!(t.pause(&first), Change::Ok);
                (State::Paused, Some(PausedBy::User))
            };
            assert_eq!(t.send_now(&second), Change::Ok);
            go.add_permits(1);
            until(&t, &second, |v| v.state == State::Done).await;
            // A moment for what would put it back in line.
            tokio::time::sleep(Duration::from_millis(100)).await;
            let v = t.get(&first).unwrap();
            assert_eq!((v.state, v.paused_by), want, "{end:?}: {v:?}");
            assert!(t.come_back_ids().is_empty());
        }
        assert_eq!(node.file("/data/a.bin"), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_upload_goes_on_when_its_ps4_is_back() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let file = node.local_file("a.bin", b"hello");
        let t = Arc::new(Transfers::default());
        let id = t
            .add(node.client.clone(), node.console(), file, "/data".into())
            .unwrap();
        until(&t, &id, |v| v.state == State::Done).await;
        let fail = |comes_back| {
            let mut items = t.items();
            items[0].view.state = State::Failed;
            items[0].comes_back = comes_back;
        };
        let says = |up: bool| -> Probe { Arc::new(move |_| Box::pin(async move { up })) };
        fail(true);
        // Its file there is no leftover meanwhile.
        assert!(t.come_back_ids().contains(&id));
        assert_eq!(
            t.waits_for(),
            [ps4upload_ava1::client::host_of(&node.console())]
        );
        t.bring_back(&says(false)).await;
        assert_eq!(t.get(&id).unwrap().state, State::Failed);
        // A copy waits for the PS4 it is read from as well.
        t.items()[0].view.from_addr = Some("192.0.2.9".into());
        let only_here: Probe =
            Arc::new(|a: String| Box::pin(async move { !a.starts_with("192.0.2.9") }));
        t.bring_back(&only_here).await;
        assert_eq!(t.get(&id).unwrap().state, State::Failed);
        t.items()[0].view.from_addr = None;
        t.bring_back(&says(true)).await;
        until(&t, &id, |v| v.state == State::Done).await;
        // One that failed for another reason is the person's.
        fail(false);
        t.bring_back(&says(true)).await;
        assert_eq!(t.get(&id).unwrap().state, State::Failed);
    }

    /// A save put back is asked for with no game running: hours later, or after a restart, it
    /// must not go over what was played since.
    #[test]
    fn a_save_put_back_never_goes_on_by_itself() {
        let save = "/user/home/10000001/savedata/CUSA00001";
        assert!(into_saves(save));
        assert!(!into_saves("/data/pkg"));
        assert!(!into_saves("/user/home/10000001/avatar"));
        let t = Transfers::default();
        let dir = crate::test_tmp::temp_path(format!("ps4u-tsave-{}", std::process::id()));
        let client = Arc::new(Client::open(&dir).unwrap());
        for dest in [save, "/data/pkg"] {
            let mut i = Item::new(
                dest.into(),
                client.clone(),
                "10.0.0.2".into(),
                "/x".into(),
                dest.into(),
                [0; 16],
                None,
                OpenOptions::default(),
                None,
                None,
            );
            i.view.state = State::Failed;
            t.items().push(i);
        }
        let kept: Vec<_> = t.to_keep().transfers.into_iter().map(|k| k.dest).collect();
        assert_eq!(kept, ["/data/pkg"]);
    }

    /// A save copied to a USB drive goes there only while nothing is there yet. That look does not
    /// outlive the engine, so neither does the copy: resumed, it would go over a newer save.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_transfer_with_a_look_before_it_is_not_kept_over_a_restart() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let src = node.local_file("sdimg_A", b"a save");
        let t = Arc::new(Transfers::default());
        let guard: Guard = Arc::new(|| {
            Box::pin(async {
                Err(ps4upload_ava1::UploadError {
                    reason: "exists",
                    message: "a save is there".into(),
                    source: None,
                })
            })
        });
        let usb = "/mnt/usb0/PS4/SAVEDATA/1/CUSA00001".to_string();
        let (c, to) = (node.client.clone(), node.console());
        let id = t.add_guarded(c, to, src.clone(), usb.clone(), None, guard);
        until(&t, &id.unwrap(), |v| v.state == State::Failed).await;
        assert_eq!(t.to_keep().transfers, []);
        // Any other upload to that drive is kept as before.
        let (c, to) = (node.client.clone(), node.console());
        t.add_job(c, to, src, usb, None, true).unwrap();
        assert_eq!(t.to_keep().transfers.len(), 1);
    }

    /// One that failed says why after a restart too: the token, which the app has words for.
    #[tokio::test(flavor = "multi_thread")]
    async fn why_an_upload_failed_is_kept_over_a_restart() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let file = node.scratch().join("transfers.json");
        let engine = || Arc::new(Transfers::default().with_kept_file(file.clone(), &node.client));
        let first = engine();
        let (c, to) = (node.client.clone(), node.console());
        let gone = node.scratch().join("gone.bin");
        let id = first.add(c, to, gone, "/data".into()).unwrap();
        let v = until(&first, &id, |v| v.state.ended()).await;
        assert!(v.reason.is_some(), "{v:?}");
        first.save_kept();
        let back = engine().get(&id).unwrap();
        assert_eq!(
            (back.state, back.reason, back.error),
            (State::Failed, v.reason, v.error)
        );
    }

    /// An entry of a kind this version does not know (a newer one wrote it) costs none of the
    /// others, and is still there for the version that knows it.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unfinished_upload_this_version_cannot_read_stays_in_the_file() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let file = node.scratch().join("transfers.json");
        let job = "00112233445566778899aabbccddeeff";
        let entry = |id: &str| {
            serde_json::json!({ "id": id, "addr": "192.0.2.10", "src": "/pc/a.bin",
                                "dest": "/data", "job_id": job })
        };
        let mut newer = entry("t2");
        newer["archive"] = "a format of tomorrow".into();
        let mut odd = entry("t3");
        odd["job_id"] = "of another shape".into();
        let all = serde_json::json!({ "next": 3, "transfers": [entry("t1"), newer, odd] });
        std::fs::write(&file, all.to_string()).unwrap();
        let t = Transfers::default().with_kept_file(file.clone(), &node.client);
        let ids: Vec<String> = t.list().into_iter().map(|v| v.id).collect();
        assert_eq!(ids, ["t1"]);
        t.save_kept();
        let now: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(now["next"], 3);
        assert_eq!(now["transfers"][0]["id"], "t1");
        assert_eq!(now["transfers"][1], newer);
        assert_eq!(now["transfers"][2], odd);
        assert!(!node.scratch().join("transfers.json.bad").exists());
    }

    #[test]
    fn only_the_newest_ended_transfers_are_kept() {
        let t = Transfers::default();
        let dir = crate::test_tmp::temp_path(format!("ps4u-tkeep-{}", std::process::id()));
        let client = Arc::new(Client::open(&dir).unwrap());
        let item = |n: usize, state| {
            let mut i = Item::new(
                format!("t{n}"),
                client.clone(),
                "10.0.0.2".into(),
                String::new(),
                String::new(),
                [0; 16],
                None,
                OpenOptions::default(),
                None,
                None,
            );
            i.view.state = state;
            i
        };
        // A key (t2) that waits for its image (t1) follows it, and never goes alone.
        {
            let pair = Arc::new(Transfers::default());
            let set = |id: &str, state| {
                let mut items = pair.items();
                items
                    .iter_mut()
                    .find(|i| i.view.id == id)
                    .unwrap()
                    .view
                    .state = state;
            };
            let key = || pair.get("t2").unwrap();
            pair.items().push(item(1, State::Failed));
            let mut waits = item(2, State::Queued);
            waits.needs = Some("t1".into());
            pair.items().push(waits);
            pair.pump("10.0.0.2");
            assert_eq!(
                (key().state, key().reason),
                (State::Failed, Some(OTHER_HALF))
            );
            // The image is tried again (and paused): its key waits again.
            set("t1", State::Paused);
            pair.pump("10.0.0.2");
            assert_eq!((key().state, key().reason), (State::Queued, None));
            assert_eq!(key().error, None);
            set("t1", State::Cancelled);
            pair.pump("10.0.0.2");
            assert_eq!(key().state, State::Cancelled);
            // Ended for good: no retry.
            assert!(pair.void("t2", "undone".into()));
            assert_eq!(
                pair.retry(client.clone(), "t2"),
                Change::NotNow(State::Failed)
            );
            assert_eq!(key().error.as_deref(), Some("undone"));
        }
        {
            let mut items = t.items();
            items.push(item(0, State::Paused));
            items.push(item(1, State::Failed));
            for n in 2..MAX_ENDED + 3 {
                items.push(item(n, State::Done));
            }
            items.push(item(9999, State::Queued));
        }
        t.forget_old();
        let ids: Vec<String> = t.list().into_iter().map(|v| v.id).collect();
        // Two ended too many: the oldest two of them went; what waits stayed.
        assert_eq!(ids.len(), MAX_ENDED + 2);
        assert_eq!(&ids[..2], ["t0", "t3"]);
        assert_eq!(ids.last().unwrap(), "t9999");
        // A long upload ends after hundreds of others that started later.
        let long = Transfers::default();
        {
            let mut items = long.items();
            items.push(item(0, State::Running));
            for n in 1..MAX_ENDED + 3 {
                items.push(item(n, State::Done));
            }
        }
        long.forget_old();
        long.update("t0", 1, |v| v.state = State::Done);
        long.items().push(item(9999, State::Done));
        long.forget_old();
        let ids: Vec<String> = long.list().into_iter().map(|v| v.id).collect();
        assert_eq!(ids.len(), MAX_ENDED);
        assert_eq!(&ids[..2], ["t0", "t5"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_job_id_is_32_hex_digits() {
        let id = parse_job_id("00112233445566778899aabbccddeeff").unwrap();
        assert_eq!(id[0], 0);
        assert_eq!(id[15], 0xff);
        assert_eq!(ava1::hex::encode(&id), "00112233445566778899aabbccddeeff");
        assert!(parse_job_id("0011").is_none());
        assert!(parse_job_id("zz112233445566778899aabbccddeeff").is_none());
    }

    #[test]
    fn settings_are_kept_in_their_file() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-tset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(SETTINGS_FILE);
        let t = Transfers::default().with_settings_file(file.clone());
        assert_eq!(t.settings(), Settings::default());
        t.set_settings(Settings {
            bandwidth_cap_mbps: Some(5.0),
            ..Settings::default()
        })
        .unwrap();
        let again = Transfers::default().with_settings_file(file);
        assert_eq!(again.settings().bandwidth_cap_mbps, Some(5.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
