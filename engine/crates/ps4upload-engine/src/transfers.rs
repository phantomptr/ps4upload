//! The transfer queue: uploads from this computer to a PS4, kept in the engine (in memory).
//!
//! Each console runs its transfers one at a time, in the order they were added (a fair lock per
//! console); different consoles run side by side. A transfer is one AVA1 upload job
//! (`ps4upload_ava1::upload`) whose job id it keeps: a retry sends the same job again, so the PS4
//! answers with what it already holds and only the rest is sent (resume).
//!
//! An archive transfer (`add_archive`) extracts a `.zip`, `.7z` or `.rar` on this computer while
//! its files stream into the PS4 folder (`ps4upload_ava1::upload_archive`); it queues, resumes
//! and cancels like any other.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::send::Progress;
use ps4upload_ava1::archive::Format;
use ps4upload_ava1::{upload, upload_archive, Client, Tuning};
use serde::Serialize;

/// How often a running transfer's counters and speed are refreshed.
const TICK: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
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
    pub error: Option<String>,
    /// Why it failed, as a token (`helper_not_running`, `not_paired`, `no_room`, ...).
    pub reason: Option<&'static str>,
    /// Where it is on the PS4 once done.
    pub placed: Option<String>,
    /// For an archive extracted on the way: its format (`zip`, `7z`, `rar`); `src` is the
    /// archive and `dest` the folder its files land in.
    pub archive: Option<&'static str>,
}

struct Item {
    view: View,
    job_id: [u8; 16],
    cancel: Arc<AtomicBool>,
    /// Bumped by each run: a task of an earlier run never writes over a newer one.
    run: u64,
    /// A `.rar`'s password, kept in memory for a retry; never logged or shown.
    password: Option<String>,
}

/// What a cancel or retry found.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Ok,
    NotFound,
    /// Retry of a transfer that is queued, running or done.
    NotNow(State),
}

#[derive(Default)]
pub struct Transfers {
    items: Mutex<Vec<Item>>,
    consoles: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    next: AtomicU64,
    /// Knobs for every upload (tests pace them).
    pub tuning: Tuning,
}

impl Transfers {
    pub fn new(tuning: Tuning) -> Transfers {
        Transfers {
            tuning,
            ..Transfers::default()
        }
    }

    fn items(&self) -> std::sync::MutexGuard<'_, Vec<Item>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn console_lock(&self, addr: &str) -> Arc<tokio::sync::Mutex<()>> {
        let host = ps4upload_ava1::client::host_of(addr);
        self.consoles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(host)
            .or_default()
            .clone()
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

    /// Adds a transfer and starts it when the console is free. `src` must exist.
    pub fn add(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
    ) -> std::io::Result<String> {
        self.push(client, addr, src, dest, None, None)
    }

    /// Adds an archive transfer: `archive` is extracted on the way into the PS4 folder `dest`.
    pub fn add_archive(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        archive: PathBuf,
        format: Format,
        password: Option<String>,
        dest: String,
    ) -> std::io::Result<String> {
        self.push(client, addr, archive, dest, Some(format), password)
    }

    fn push(
        self: &Arc<Self>,
        client: Arc<Client>,
        addr: String,
        src: PathBuf,
        dest: String,
        format: Option<Format>,
        password: Option<String>,
    ) -> std::io::Result<String> {
        let job_id: [u8; 16] = ava1::keys::random_bytes()?;
        let id = format!("t{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.items().push(Item {
            view: View {
                id: id.clone(),
                addr,
                src: src.to_string_lossy().into_owned(),
                dest,
                state: State::Queued,
                bytes_done: 0,
                bytes_total: 0,
                files_done: 0,
                files_total: 0,
                speed_bps: 0,
                error: None,
                reason: None,
                placed: None,
                archive: format.map(Format::as_str),
            },
            job_id,
            cancel,
            run: 1,
            password,
        });
        self.spawn(client, &id);
        ps4upload_core::clog!(Info, "transfer", "{id} queued");
        Ok(id)
    }

    /// Stops a queued or running transfer (a finished one is left as it is).
    pub fn cancel(&self, id: &str) -> Change {
        let mut items = self.items();
        let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
            return Change::NotFound;
        };
        i.cancel.store(true, Ordering::Relaxed);
        if i.view.state == State::Queued {
            i.view.state = State::Cancelled;
            i.view.speed_bps = 0;
        }
        Change::Ok
    }

    /// Runs a failed or cancelled transfer again as the same job: it resumes.
    pub fn retry(self: &Arc<Self>, client: Arc<Client>, id: &str) -> Change {
        {
            let mut items = self.items();
            let Some(i) = items.iter_mut().find(|i| i.view.id == id) else {
                return Change::NotFound;
            };
            if !matches!(i.view.state, State::Failed | State::Cancelled) {
                return Change::NotNow(i.view.state);
            }
            i.cancel = Arc::new(AtomicBool::new(false));
            i.run += 1;
            i.view.state = State::Queued;
            i.view.error = None;
            i.view.reason = None;
            i.view.speed_bps = 0;
        }
        self.spawn(client, id);
        Change::Ok
    }

    fn update(&self, id: &str, run: u64, f: impl FnOnce(&mut View)) {
        if let Some(i) = self
            .items()
            .iter_mut()
            .find(|i| i.view.id == id && i.run == run)
        {
            f(&mut i.view);
        }
    }

    fn spawn(self: &Arc<Self>, client: Arc<Client>, id: &str) {
        let (addr, src, dest, job_id, cancel, run, archive, password) = {
            let items = self.items();
            let Some(i) = items.iter().find(|i| i.view.id == id) else {
                return;
            };
            (
                i.view.addr.clone(),
                PathBuf::from(&i.view.src),
                i.view.dest.clone(),
                i.job_id,
                i.cancel.clone(),
                i.run,
                i.view.archive.is_some(),
                i.password.clone(),
            )
        };
        let me = self.clone();
        let id = id.to_string();
        let lock = self.console_lock(&addr);
        tokio::spawn(async move {
            let _turn = lock.lock().await;
            if cancel.load(Ordering::Relaxed) {
                me.update(&id, run, |v| v.state = State::Cancelled);
                return;
            }
            me.update(&id, run, |v| v.state = State::Running);
            ps4upload_core::clog!(
                Info,
                "transfer",
                "{id} started: {} -> {dest}{}",
                src.display(),
                if archive { " (extracting)" } else { "" }
            );
            let progress = Arc::new(Progress::default());
            let fut = async {
                if archive {
                    upload_archive(
                        &client,
                        &addr,
                        job_id,
                        &src,
                        password,
                        &dest,
                        progress.clone(),
                        cancel.clone(),
                        &me.tuning,
                    )
                    .await
                } else {
                    upload(
                        &client,
                        &addr,
                        job_id,
                        &src,
                        &dest,
                        progress.clone(),
                        cancel.clone(),
                        &me.tuning,
                    )
                    .await
                }
            };
            tokio::pin!(fut);
            let mut tick = tokio::time::interval(TICK);
            let (mut last_at, mut last_sent) = (Instant::now(), 0u64);
            let result = loop {
                tokio::select! {
                    r = &mut fut => break r,
                    _ = tick.tick() => {
                        let sent = progress.bytes_sent.load(Ordering::Relaxed);
                        let dt = last_at.elapsed().as_secs_f64();
                        let speed = if dt > 0.0 { (sent.saturating_sub(last_sent) as f64 / dt) as u64 } else { 0 };
                        (last_at, last_sent) = (Instant::now(), sent);
                        me.update(&id, run, |v| {
                            fill(v, &progress);
                            v.speed_bps = speed;
                        });
                    }
                }
            };
            me.update(&id, run, |v| {
                fill(v, &progress);
                v.speed_bps = 0;
                match &result {
                    Ok(up) => {
                        v.state = State::Done;
                        v.bytes_done = up.bytes;
                        v.bytes_total = up.bytes;
                        v.files_done = u64::from(up.files);
                        v.files_total = u64::from(up.files);
                        v.placed = Some(up.dest.clone());
                    }
                    Err(e) if e.reason == "cancelled" => v.state = State::Cancelled,
                    Err(e) => {
                        v.state = State::Failed;
                        v.error = Some(e.message.clone());
                        v.reason = Some(e.reason);
                    }
                }
            });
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
                Err(e) => ps4upload_core::clog!(
                    Warn,
                    "transfer",
                    "{id} ended: {} ({})",
                    e.message,
                    e.reason
                ),
            }
        });
    }
}

/// The counters a running upload reports: what the PS4 holds durably (never more than the job).
fn fill(v: &mut View, p: &Progress) {
    let total = p.bytes_total.load(Ordering::Relaxed);
    if total > 0 || p.files_total.load(Ordering::Relaxed) > 0 {
        v.bytes_total = total;
        v.files_total = p.files_total.load(Ordering::Relaxed);
        v.bytes_done = p.bytes_durable.load(Ordering::Relaxed).min(total);
        v.files_done = p.files_durable.load(Ordering::Relaxed).min(v.files_total);
    }
}
