//! Uploads to the PS4 through AVA1's own upload jobs (the data plane), after ps5upload-ava1's
//! `upload.rs`, essentials only.
//!
//! - **One job per transfer**: a file is a `JF_SINGLE_FILE` job to `<dest>/<name>` (written as
//!   `<name>.ava-part` and renamed into place by the helper); a folder is one job whose root is
//!   `<dest>/<folder name>`.
//! - **Resume**: the job id is the transfer's own. Sending the same job again (a dropped session,
//!   or the user's retry) makes the helper answer with what its journal already holds durably,
//!   and only the rest is sent. The sender's outboards stay in `<ava dir>/send/<job>` until the
//!   job succeeds, so even a restarted engine does not re-read what it already hashed.
//! - **Read-back**: when the helper says it can (`CAP_READBACK`), large files are read back from
//!   the drive and checked before they count as written.
//! - A lost session is retried with a backoff while the job keeps making progress, and for
//!   [`AWAY_LIMIT`] without any (a router starting again, a PS4 whose helper is sent again); a
//!   refusal, a cancel or an unreadable source ends it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::manifest::{self, Manifest};
use ava1::send::{send_job, Progress, SendError, SendOptions, SpaceFigures, SpaceGate};
use ava1::seq::SeqSource;
use ava1::source::{LocalSource, Source};

use crate::archive::{fault_of, Format, OpenOptions};

use crate::client::{classify, Client};
use crate::gen;

/// Tries at a PS4 that never answered this upload before it gives up.
pub const MAX_LOST: u32 = 6;
/// How long an upload that was connected once waits for its PS4 to answer again, with nothing
/// landing on its drive meanwhile.
pub const AWAY_LIMIT: Duration = Duration::from_secs(600);
/// The most one try counts towards [`AWAY_LIMIT`]: a computer that slept for hours during it did
/// not wait for the PS4 that long.
const TRY_COUNTS: Duration = Duration::from_secs(30);
/// "Busy" answers to the session's or the job's open in a row before it gives up.
pub const MAX_BUSY: u32 = 8;

/// Why an upload ended without finishing.
#[derive(Debug, Clone)]
pub struct UploadError {
    /// A stable token: `cancelled`, `source`, `refused`, `no_room`, `busy`, `verify`, [`DAMAGED`], [`UNFINISHED_THERE`], or one of
    /// [`crate::client`]'s (`helper_not_running`, `not_paired`, `unreachable`, ...).
    pub reason: &'static str,
    pub message: String,
    /// The read error behind a `source` failure, for [`upload_archive`] to word.
    pub source: Option<Arc<std::io::Error>>,
}

impl PartialEq for UploadError {
    fn eq(&self, other: &Self) -> bool {
        self.reason == other.reason && self.message == other.message
    }
}

impl Eq for UploadError {}

impl std::fmt::Display for UploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub(crate) fn fail(reason: &'static str, message: impl Into<String>) -> UploadError {
    UploadError {
        reason,
        message: message.into(),
        source: None,
    }
}

/// The reason of an upload refused because two of its names are one on the drive it goes to.
pub const NAME_CLASH: &str = "name_clash";

/// A PS4 folder on a USB drive (`/mnt/usb0` ... ): exFAT or FAT32, where `a.txt` and `A.TXT`
/// are one file. The PS4's own storage tells them apart.
pub fn ignores_case(ps4_path: &str) -> bool {
    ps4_path
        .strip_prefix("/mnt/usb")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The first two paths of `paths` (path, is a folder) that differ only in capital letters and
/// are not both folders: one name where capitals do not count, so the second written replaces
/// the first. Two folders only merge, and their files are compared by their whole paths.
pub fn case_clash<'a>(
    paths: impl IntoIterator<Item = (&'a str, bool)>,
) -> Option<(String, String)> {
    let mut seen: std::collections::HashMap<String, (&str, bool)> = Default::default();
    for (path, is_dir) in paths {
        match seen.entry(path.to_lowercase()) {
            std::collections::hash_map::Entry::Occupied(o) => {
                let (other, other_dir) = *o.get();
                if other != path && !(is_dir && other_dir) {
                    return Some((other.to_string(), path.to_string()));
                }
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert((path, is_dir));
            }
        }
    }
    None
}

/// [`case_clash`] for an upload of `manifest` into the PS4 folder `root`, when that is on a
/// drive that ignores capitals.
pub fn name_clash(manifest: &Manifest, root: &str) -> Option<(String, String)> {
    if !ignores_case(root) {
        return None;
    }
    case_clash(
        manifest
            .entries
            .iter()
            .map(|e| (e.path.as_str(), e.kind == gen::ENTRY_DIR)),
    )
}

/// What a person is told about a clash.
pub fn name_clash_message(a: &str, b: &str) -> String {
    format!(
        "{a} and {b} differ only in capital letters, and a USB drive keeps just one of them: \
         nothing was sent. Rename one, or send to the PS4's own storage"
    )
}

/// What a finished upload did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploaded {
    /// Where it is on the PS4 (the file, or the folder).
    pub dest: String,
    pub files: u32,
    pub bytes: u64,
    /// Bytes this run sent (less than `bytes` after a resume).
    pub sent: u64,
    /// Whether the helper read the large files back from its drive.
    pub readback: bool,
}

/// Knobs for one upload (tests pace it).
#[derive(Debug, Clone)]
pub struct Tuning {
    /// Bytes/s for the whole job.
    pub bandwidth_cap: Option<u64>,
    /// The first wait after a lost session (doubles up to 4 s); default 250 ms.
    pub backoff: Option<Duration>,
    /// How long a PS4 that stopped answering is waited for; default [`AWAY_LIMIT`].
    pub away_limit: Option<Duration>,
    /// The PS4 ends an upload that brings it no data for some minutes. With a limit here it is sent
    /// again, from where it stopped, until nothing has landed for that long: for a source that may
    /// be silent for a while. Without one (the default) the upload ends there.
    pub quiet_limit: Option<Duration>,
    /// Ask the PS4 to read large files back before they count as written, when its helper can
    /// (`CAP_READBACK`). On unless turned off.
    pub readback: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            bandwidth_cap: None,
            backoff: None,
            away_limit: None,
            quiet_limit: None,
            readback: true,
        }
    }
}

/// The reason of an upload whose source said nothing for [`Tuning::quiet_limit`].
pub const QUIET: &str = "source_quiet";

/// The PS4 ends a try that brings it nothing within 15 minutes, at most. One that took longer went
/// through this computer's sleep.
const TRY_MAX: Duration = Duration::from_secs(20 * 60);

/// How long nothing has landed, after a try of `tried` that the PS4 ended for want of data. One in
/// which something did land starts the count again.
fn quiet_for(quiet: Duration, tried: Duration, landed: bool) -> Duration {
    if landed {
        Duration::ZERO
    } else if tried > TRY_MAX {
        quiet
    } else {
        quiet + tried
    }
}

/// `dir` + `/` + `name`, one slash between.
pub fn join_remote(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

/// Why an upload of names a network share made up was refused ([`names_made_up`]).
pub const NAMES_MADE_UP: &str = "source_names_made_up";

/// Whether `name` is one a Windows file share made up. Such a server shows a file whose real name
/// Windows cannot hold (a `:`, `?`, `*`, a dot or space at its end) under an 8.3 name with a hash
/// in it: `colon:name.txt` lists as `C69YSY~1.TXT`. The real name cannot be read back from it.
fn looks_made_up(name: &str) -> bool {
    let ok = |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_';
    let (base, ext) = name.split_once('.').unwrap_or((name, ""));
    let b = base.as_bytes();
    b.len() == 8
        && b[..6].iter().all(|&c| ok(c))
        && b[6] == b'~'
        && ok(b[7])
        && ext.len() <= 3
        && ext.bytes().all(ok)
        && !(name.contains('.') && ext.is_empty())
}

/// The reason of an upload that ended because the same data kept arriving damaged: this computer's
/// memory or the network, so trying again by itself changes nothing.
pub const DAMAGED: &str = "damaged";
/// The reason of an upload or a copy to a place where an unfinished upload still has its files:
/// asking again does not help, that one has to go on or be deleted first.
pub const UNFINISHED_THERE: &str = "unfinished_there";

/// Whether the PS4's "busy" says that (AVA1's first words for it, since 1.0.31).
pub fn is_unfinished_there(status: u16, message: &str) -> bool {
    status == gen::ERR_BUSY && message.contains("an unfinished upload still has files there")
}

/// What to say when some of `paths` (what `folder` holds) have names a network share made up;
/// None when none has. A share mounted by this computer looks like its own disk, so every folder
/// is asked. Sent like this, a game gets files under the wrong names and does not start.
pub fn names_made_up<'a>(paths: impl Iterator<Item = &'a str>, folder: &str) -> Option<String> {
    // A path's own name: each folder above it is a path of its own.
    let names = paths.map(|p| p.rsplit('/').next().unwrap_or(p));
    let mut made_up = names.filter(|n| looks_made_up(n));
    let first = made_up.next()?;
    Some(format!(
        "{} file name(s) in {folder} were made up by a network share (for example \"{first}\"): \
         their real names hold characters Windows file sharing cannot, such as : ? * or a dot at \
         the end. Sent like this the game would get wrong file names. Add the server over SFTP or \
         FTP, or copy the game to this computer another way first",
        made_up.count() + 1
    ))
}

/// What a local file or folder becomes: its manifest, the folder it is read from, the job root
/// on the PS4 and the job flags.
pub fn plan(src: &Path, dest_dir: &str) -> Result<(Manifest, PathBuf, String, u32), UploadError> {
    let meta = std::fs::metadata(src)
        .map_err(|e| fail("source", format!("cannot read {}: {e}", src.display())))?;
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| fail("source", format!("{} has no usable name", src.display())))?;
    let root = join_remote(dest_dir, name);
    if meta.is_dir() {
        let source = LocalSource::new(src.to_path_buf());
        let m = manifest::walk(&source, &|_: &str| false)
            .map_err(|e| fail("source", format!("cannot list {}: {e}", src.display())))?;
        let paths = m.entries.iter().map(|e| e.path.as_str());
        if let Some(why) = names_made_up(paths, &src.display().to_string()) {
            return Err(fail(NAMES_MADE_UP, why));
        }
        Ok((m, src.to_path_buf(), root, 0))
    } else {
        let parent = src
            .parent()
            .ok_or_else(|| fail("source", "the file has no folder"))?
            .to_path_buf();
        let source = LocalSource::new(parent.clone());
        let m = manifest::single(&source, name)
            .map_err(|e| fail("source", format!("cannot read {}: {e}", src.display())))?;
        Ok((m, parent, root, gen::JF_SINGLE_FILE))
    }
}

/// The job id as 32 hex digits.
pub fn hex(id: &[u8; 16]) -> String {
    ava1::hex::encode(id)
}

/// Sends `src` (a file or a folder) into the PS4 folder `dest_dir` as job `job_id`. `progress`
/// and `cancel` are the caller's to watch and to set; reuse `job_id` to resume.
#[allow(clippy::too_many_arguments)]
pub async fn upload(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    src: &Path,
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    // Off the async threads: a big folder, or a network drive that hangs, takes its time to list.
    let (from, to) = (src.to_path_buf(), dest_dir.to_string());
    let (m, read_from, root, flags) = tokio::task::spawn_blocking(move || plan(&from, &to))
        .await
        .map_err(|e| fail("source", format!("listing {} stopped: {e}", src.display())))??;
    let job = Job {
        manifest: Arc::new(m),
        source: Arc::new(LocalSource::new(read_from)),
        seq: None,
        root,
        flags,
    };
    send(client, console, job_id, job, progress, cancel, tuning).await
}

/// [`upload`] of what `source` reads, wherever that is: `(name, true)` is a folder called `name`
/// whose root `source` is, `(name, false)` the file `name` in it.
#[allow(clippy::too_many_arguments)]
pub async fn upload_from(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    source: Arc<dyn Source>,
    (name, is_dir): (&str, bool),
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    let (from, file) = (source.clone(), name.to_string());
    let listed = tokio::task::spawn_blocking(move || {
        if is_dir {
            manifest::walk(&*from, &|_: &str| false)
        } else {
            manifest::single(&*from, &file)
        }
    });
    let m = listed
        .await
        .map_err(|e| fail("source", format!("listing {name} stopped: {e}")))?
        .map_err(|e| fail("source", format!("cannot read {name}: {e}")))?;
    let job = Job {
        manifest: Arc::new(m),
        source,
        seq: None,
        root: join_remote(dest_dir, name),
        flags: if is_dir { 0 } else { gen::JF_SINGLE_FILE },
    };
    send(client, console, job_id, job, progress, cancel, tuning).await
}

/// The manifest of the files `rels` ('/'-separated, below `from`) and the folders they lie in:
/// nothing else of `from` is in it.
fn manifest_of(source: &dyn Source, rels: &[String]) -> std::io::Result<Manifest> {
    let mut entries: std::collections::BTreeMap<Vec<String>, manifest::Entry> = Default::default();
    for rel in rels {
        let parts: Vec<String> = rel.split('/').map(str::to_string).collect();
        for n in 1..=parts.len() {
            if entries.contains_key(&parts[..n]) {
                continue;
            }
            let path = parts[..n].join("/");
            let m = source.stat(&path)?;
            if m.is_dir != (n < parts.len()) {
                return Err(std::io::Error::other(format!("{path} changed")));
            }
            let entry = manifest::Entry {
                kind: if m.is_dir {
                    gen::ENTRY_DIR
                } else {
                    gen::ENTRY_FILE
                },
                mode: m.mode,
                size: m.size,
                mtime: m.mtime,
                path,
                root: None,
            };
            entries.insert(parts[..n].to_vec(), entry);
        }
    }
    // By their paths' parts: each folder before what is in it, as a walk lists them.
    Ok(Manifest {
        entries: entries.into_values().collect(),
    })
}

/// Sends the files `rels` of the folder `from` into the PS4 folder `root` as one job, each at its
/// own place below it. What else is in either folder is left alone.
#[allow(clippy::too_many_arguments)]
pub async fn upload_list(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    from: &Path,
    rels: &[String],
    root: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    let source = Arc::new(LocalSource::new(from.to_path_buf()));
    let (s, rels) = (source.clone(), rels.to_vec());
    let m = tokio::task::spawn_blocking(move || manifest_of(&*s, &rels))
        .await
        .map_err(|e| fail("source", format!("listing the files stopped: {e}")))?
        .map_err(|e| fail("source", format!("cannot read a file: {e}")))?;
    let job = Job {
        manifest: Arc::new(m),
        source,
        seq: None,
        root: root.trim_end_matches('/').to_string(),
        flags: 0,
    };
    send(client, console, job_id, job, progress, cancel, tuning).await
}

/// Where an archive's files land: inside `dest_dir` itself, keeping the archive's own folders.
pub fn archive_root(dest_dir: &str) -> String {
    let t = dest_dir.trim_end_matches('/');
    if t.is_empty() {
        "/".to_string()
    } else {
        t.to_string()
    }
}

/// Lists `archive` (off the async runtime: a `.rar` runs the helper program, a compressed tar
/// is decoded whole) for an upload. A listing stopped by `opts.cancel` is `cancelled`.
pub async fn open_archive(
    archive: &Path,
    format: Option<Format>,
    opts: OpenOptions,
) -> Result<crate::archive::Opened, UploadError> {
    let path = archive.to_path_buf();
    tokio::task::spawn_blocking(move || crate::archive::open(&path, format, &opts))
        .await
        .map_err(|e| fail("source", format!("listing the archive stopped: {e}")))?
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::Interrupted {
                fail("cancelled", "cancelled")
            } else {
                source_error(&e, archive)
            }
        })
}

/// An archive or source read error as the upload's reason: an archive's own [`Fault`] keeps its
/// reason (`archive_damaged`, ...); anything else is `source`.
fn source_error(e: &std::io::Error, what: &Path) -> UploadError {
    match fault_of(e) {
        Some(f) => fail(f.reason, f.message.clone()),
        None => fail("source", format!("reading {}: {e}", what.display())),
    }
}

/// Extracts the archive `archive` (`.zip`, `.7z`, `.rar`, a tar) on this computer while sending
/// its files into the PS4 folder `dest_dir` as job `job_id`: they land unpacked, keeping the
/// archive's own folders, and replace files with the same names. Resume, cancel and progress
/// work as for [`upload`]; `opts` carries a `.rar`'s password (never logged) and the exclusions.
#[allow(clippy::too_many_arguments)]
pub async fn upload_archive(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    archive: &Path,
    mut opts: OpenOptions,
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    opts.cancel = Some(cancel.clone());
    let opened = open_archive(archive, None, opts).await?;
    let faults = opened.faults.clone();
    let job = Job {
        manifest: Arc::new(opened.manifest),
        source: opened.source,
        seq: opened.seq,
        root: archive_root(dest_dir),
        flags: 0,
    };
    send_fitting(client, console, job_id, job, progress, cancel, tuning, true)
        .await
        .map_err(|e| match (&e.source, faults.first()) {
            (Some(_), Some(f)) => fail(f.reason, f.message),
            (Some(io), None) => source_error(io, archive),
            (None, _) => e,
        })
}

/// One upload job: what it moves, how its files are read, and where it lands.
pub(crate) struct Job {
    pub manifest: Arc<Manifest>,
    pub source: Arc<dyn Source>,
    pub seq: Option<Arc<dyn SeqSource>>,
    pub root: String,
    pub flags: u32,
}

/// Free space for `dest` on the PS4, or for its nearest folder that exists (an upload may make
/// `dest`). None: the PS4 did not say.
pub async fn free_in(client: &Client, console: &str, dest: &str) -> Option<u64> {
    let mut at = dest.trim_end_matches('/').to_string();
    for _ in 0..16 {
        let path = if at.is_empty() { "/" } else { at.as_str() };
        match client.fs_freespace(console, path).await {
            Ok(f) => return Some(f.usable),
            // Only a folder that is not there is worth a look one level up.
            Err(e) if classify(&e).reason != crate::client::REFUSED || path == "/" => return None,
            Err(_) => {}
        }
        at = at[..at.rfind('/')?].to_string();
    }
    None
}

/// Whether what an upload still has to put on the PS4 fits in `free` bytes. The PS4 has said by
/// then what it holds of the job, so a resume is asked only for the rest.
fn fits_in(free: u64) -> SpaceGate {
    Arc::new(move |f: &SpaceFigures| {
        let needs = f.to_allocate();
        if needs <= free {
            return Ok(());
        }
        Err(format!(
            "not enough free space on the PS4: the files need {needs} bytes, {free} bytes are free"
        ))
    })
}

/// Sends `job` until it is done, retrying lost sessions and "busy" answers.
pub(crate) async fn send(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    job: Job,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    send_fitting(
        client, console, job_id, job, progress, cancel, tuning, false,
    )
    .await
}

/// [`send`]. With `must_fit` it ends with `no_room` before the first byte when what is still to be
/// sent does not fit on the PS4's drive.
#[allow(clippy::too_many_arguments)]
async fn send_fitting(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    job: Job,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
    mut must_fit: bool,
) -> Result<Uploaded, UploadError> {
    let Job {
        manifest,
        source,
        seq,
        root,
        flags,
    } = job;
    // Before anything is written: on a USB drive the second of two such names would replace the
    // first, and the upload would end as done with one file fewer.
    if let Some((a, b)) = name_clash(&manifest, &root) {
        return Err(fail(NAME_CLASH, name_clash_message(&a, &b)));
    }
    let persist = client.dir().join("send").join(hex(&job_id));
    let first_wait = tuning.backoff.unwrap_or(Duration::from_millis(250));
    let mut wait = first_wait;
    let (mut lost, mut busy) = (0u32, 0u32);
    let away_limit = tuning.away_limit.unwrap_or(AWAY_LIMIT);
    // A session was open once: from then on a PS4 that does not answer is waited for.
    let mut connected = false;
    let mut away = Duration::ZERO;
    let mut quiet = Duration::ZERO;
    let mut durable_seen = progress.bytes_durable.load(Ordering::Relaxed);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(fail("cancelled", "cancelled"));
        }
        let tried = Instant::now();
        let session = match client.session(console).await {
            Ok(s) => s,
            // Too many connections or devices there now: as a "busy" answer to the job's open.
            Err(ava1::Ava1Error::Refused { code, message }) if code == gen::ERR_BUSY => {
                busy += 1;
                if busy > MAX_BUSY {
                    return Err(fail("busy", format!("the PS4 stays busy: {message}")));
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                continue;
            }
            Err(e) => {
                let f = classify(&e);
                // Only a PS4 that does not answer is worth waiting for; anything else is for the
                // person. One whose helper is gone may get it again, once it was there at all.
                let gone = f.reason == crate::client::UNREACHABLE
                    || (connected && f.reason == crate::client::HELPER_NOT_RUNNING);
                let give_up = if connected {
                    away >= away_limit
                } else {
                    lost >= MAX_LOST
                };
                if !gone || give_up {
                    return Err(fail(f.reason, f.message));
                }
                lost += 1;
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                away += tried.elapsed().min(TRY_COUNTS);
                continue;
            }
        };
        connected = true;
        let readback = tuning.readback && session.peer_caps() & gen::CAP_READBACK != 0;
        let mut opts = SendOptions::upload(&root);
        opts.flags = if readback {
            flags | gen::JF_READBACK
        } else {
            flags
        };
        opts.persist = Some(persist.clone());
        opts.progress = progress.clone();
        opts.cancel = cancel.clone();
        opts.bandwidth_cap = tuning.bandwidth_cap;
        opts.seq = seq.clone();
        // Once for each run: a session lost on the way changes nothing about the room.
        if std::mem::take(&mut must_fit) {
            opts.space_gate = free_in(client, console, &root).await.map(fits_in);
        }
        let sent_before = progress.bytes_sent.load(Ordering::Relaxed);
        let mut link = session.job(job_id);
        let ended = match send_job(&mut link, manifest.clone(), source.clone(), opts).await {
            // The PS4 says this as the job's result or as a refusal, whichever it gets to send.
            Ok(r) if r.status == gen::ERR_STALLED => Err(SendError::Refused {
                status: r.status,
                message: r.message.unwrap_or_default(),
            }),
            other => other,
        };
        match ended {
            Ok(r) if r.status == gen::STATUS_OK => {
                let _ = std::fs::remove_dir_all(&persist);
                return Ok(Uploaded {
                    dest: root,
                    files: manifest.files(),
                    bytes: manifest.bytes(),
                    sent: progress
                        .bytes_sent
                        .load(Ordering::Relaxed)
                        .saturating_sub(sent_before),
                    readback,
                });
            }
            Ok(r) => return Err(refused(r.status, r.message.unwrap_or_default())),
            Err(SendError::Cancelled) => return Err(fail("cancelled", "cancelled")),
            Err(SendError::Disconnected(why)) => {
                client.forget(console).await;
                let durable = progress.bytes_durable.load(Ordering::Relaxed);
                if durable > durable_seen {
                    // It was working: the PS4's "busy" while it settles what the dropped session
                    // sent is a new wait too.
                    (durable_seen, busy, wait) = (durable, 0, first_wait);
                    away = Duration::ZERO;
                }
                if away >= away_limit {
                    return Err(fail(
                        crate::client::UNREACHABLE,
                        format!("the PS4 stopped answering ({why}); retry to go on from where it stopped"),
                    ));
                }
                ps4upload_core::clog!(
                    Info,
                    "transfer",
                    "upload {} to {console}: session lost ({why}); trying again",
                    hex(&job_id)
                );
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                away += tried.elapsed().min(TRY_COUNTS);
            }
            Err(SendError::Refused { status, message })
                if is_unfinished_there(status, &message) =>
            {
                return Err(fail(UNFINISHED_THERE, message));
            }
            Err(SendError::Refused { status, message }) if status == gen::ERR_BUSY => {
                busy += 1;
                if busy > MAX_BUSY {
                    return Err(fail("busy", format!("the PS4 stays busy: {message}")));
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
            }
            Err(SendError::OpenTimeout(t)) => {
                busy += 1;
                if busy > MAX_BUSY {
                    return Err(fail(
                        crate::client::UNREACHABLE,
                        format!("the PS4 did not answer the upload in {t:?}"),
                    ));
                }
                tokio::time::sleep(wait).await;
            }
            Err(SendError::Refused { status, message })
                if status == gen::ERR_STALLED && tuning.quiet_limit.is_some() =>
            {
                let durable = progress.bytes_durable.load(Ordering::Relaxed);
                quiet = quiet_for(quiet, tried.elapsed(), durable > durable_seen);
                if durable > durable_seen {
                    // Data came: "busy" answers are counted from here again.
                    (busy, wait) = (0, first_wait);
                }
                durable_seen = durable_seen.max(durable);
                if tuning.quiet_limit.is_some_and(|limit| quiet >= limit) {
                    return Err(fail(QUIET, message));
                }
                ps4upload_core::clog!(
                    Info,
                    "transfer",
                    "upload {} to {console}: no data for a while; trying again",
                    hex(&job_id)
                );
                tokio::time::sleep(first_wait).await;
            }
            Err(SendError::Refused { status, message }) => return Err(refused(status, message)),
            Err(SendError::NoRoom(d)) => return Err(fail("no_room", d)),
            Err(SendError::Source(e)) => {
                let mut f = fail("source", format!("reading the file on this computer: {e}"));
                f.source = Some(Arc::new(e));
                return Err(f);
            }
            Err(e) => return Err(fail("refused", e.to_string())),
        }
    }
}

fn refused(status: u16, message: String) -> UploadError {
    // Said by whichever side gave up; it is not the PS4 that refuses here. A file that reads back
    // wrong from the PS4's drive has the same status and other words.
    if status == gen::ERR_VERIFY && message.contains("damaged on the way") {
        return fail(DAMAGED, message);
    }
    let reason = match status {
        gen::ERR_NO_SPACE => "no_room",
        gen::ERR_BUSY => "busy",
        gen::ERR_CANCELLED => "cancelled",
        gen::ERR_VERIFY => "verify",
        _ => "refused",
    };
    let m = if status == gen::ERR_STALLED {
        // The PS4 only ends such an upload: it is this side that sent nothing.
        format!("no data was sent for too long, so the PS4 ended the upload: {message}")
    } else if message.is_empty() {
        format!("the PS4 refused the upload (status {status})")
    } else {
        format!("the PS4 refused the upload: {message}")
    };
    fail(reason, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_node::TestNode;

    /// AVA1's words (c/ava1_recv.c): another "busy" is worth asking again, this one is not.
    #[test]
    fn an_unfinished_upload_at_the_place_is_not_just_busy() {
        let words = "an unfinished upload still has files there: go on with it, or discard it";
        assert!(is_unfinished_there(gen::ERR_BUSY, words));
        assert!(!is_unfinished_there(
            gen::ERR_BUSY,
            "another job writes there"
        ));
        assert!(!is_unfinished_there(gen::ERR_EXISTS, words));
    }

    #[test]
    fn names_that_are_one_on_a_usb_drive_are_found_before_anything_is_sent() {
        assert!(ignores_case("/mnt/usb0/games") && ignores_case("/mnt/usb7"));
        for p in [
            "/data/x",
            "/user/app",
            "/mnt/usbdrive",
            "/mnt/ext0/x",
            "/mnt/usb",
        ] {
            assert!(!ignores_case(p), "{p}");
        }
        let files = |l: &[&'static str]| case_clash(l.iter().map(|p| (*p, false)));
        assert_eq!(
            files(&["Game/a.txt", "Game/b.txt", "Game/A.TXT"]),
            Some(("Game/a.txt".into(), "Game/A.TXT".into()))
        );
        // The folders differ, the files are one.
        assert!(files(&["Data/x.bin", "data/x.bin"]).is_some());
        assert_eq!(files(&["a/x", "b/x", "a/y"]), None);
        // Two folders only merge; a folder and a file of one name do not fit together.
        assert_eq!(case_clash([("Data", true), ("data", true)]), None);
        assert!(case_clash([("Data", true), ("data", false)]).is_some());
        // The same path twice is not a clash with itself.
        assert_eq!(case_clash([("a", true), ("a", true), ("a/b", false)]), None);

        let entry = |path: &str, kind: u8| manifest::Entry {
            kind,
            mode: 0o644,
            size: 1,
            mtime: 0,
            path: path.to_string(),
            root: None,
        };
        let m = Manifest {
            entries: vec![
                entry("save", gen::ENTRY_DIR),
                entry("save/a.txt", gen::ENTRY_FILE),
                entry("save/A.TXT", gen::ENTRY_FILE),
            ],
        };
        // Only where capitals do not count: the PS4's own storage keeps both.
        assert!(name_clash(&m, "/data/games/x").is_none());
        let (a, b) = name_clash(&m, "/mnt/usb0/x").unwrap();
        let said = name_clash_message(&a, &b);
        assert!(
            said.contains("save/a.txt") && said.contains("save/A.TXT"),
            "{said}"
        );
    }

    #[test]
    fn a_silent_source_is_counted_only_while_nothing_lands() {
        let min = |n: u64| Duration::from_secs(60 * n);
        // An hour of work, then the first silence.
        let q = quiet_for(Duration::ZERO, min(60), true);
        assert_eq!(q, Duration::ZERO);
        let q = quiet_for(quiet_for(q, min(3), false), min(3), false);
        assert_eq!(q, min(6));
        // This computer slept for a night: the source was not silent that long.
        assert_eq!(quiet_for(q, min(480), false), q);
        assert_eq!(quiet_for(q, min(3), true), Duration::ZERO);
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn names_a_share_made_up_are_found_and_a_games_own_are_not() {
        for made_up in ["C69YSY~1.TXT", "TYCOL1~X", "_PTVME~B.TXT", "LPM47I~9"] {
            assert!(looks_made_up(made_up), "{made_up}");
        }
        for real in [
            "eboot.bin",
            "param.sfo",
            "a very long file name.bin",
            "ABCDEFG~1.TXT",
            "abcdef~1.txt",
            "ABCDEF~1.",
            "ABCDEF~1.TEXT",
            "ABCDEF_1.TXT",
        ] {
            assert!(!looks_made_up(real), "{real}");
        }
        let d = std::env::temp_dir().join(format!("ps4u-madeup-{}", std::process::id()));
        std::fs::create_dir_all(d.join("S0YQZ1~A")).unwrap();
        std::fs::write(d.join("eboot.bin"), b"x").unwrap();
        std::fs::write(d.join("S0YQZ1~A/C69YSY~1.TXT"), b"x").unwrap();
        let e = plan(&d, "/data").unwrap_err();
        assert_eq!(e.reason, NAMES_MADE_UP);
        assert!(e.message.starts_with("2 file name(s)"), "{}", e.message);
        std::fs::remove_dir_all(d.join("S0YQZ1~A")).unwrap();
        assert!(plan(&d, "/data").is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn remote_joins() {
        assert_eq!(join_remote("/data/", "a.bin"), "/data/a.bin");
        assert_eq!(join_remote("/data", "a.bin"), "/data/a.bin");
    }

    /// A PS4 with too many connections or devices just now is waited for, as one that is busy with
    /// other uploads is.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_ps4_with_no_room_for_a_session_is_asked_again() {
        let node = TestNode::start().await;
        let to = node.port();
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        // The first two are turned away, as the helper does it; the others go through.
        tokio::spawn(async move {
            let mut n = 0;
            while let Ok((mut s, _)) = door.accept().await {
                n += 1;
                if n > 2 {
                    tokio::spawn(async move {
                        let mut on = tokio::net::TcpStream::connect(("127.0.0.1", to)).await?;
                        tokio::io::copy_bidirectional(&mut s, &mut on).await
                    });
                    continue;
                }
                tokio::spawn(async move {
                    let (r, w) = s.into_split();
                    let _ = ava1::conn::FrameReader::new(r).recv().await;
                    let no = gen::Error {
                        code: gen::ERR_BUSY,
                        message: "too many sessions".into(),
                    };
                    let mut w = ava1::conn::FrameWriter::new(w);
                    let _ = w.send_msg(0, &no).await;
                    tokio::time::sleep(Duration::from_millis(200)).await;
                });
            }
        });
        let file = node.local_file("a.bin", b"hello");
        let tuning = Tuning {
            backoff: Some(Duration::from_millis(5)),
            ..Tuning::default()
        };
        upload(
            &node.client_through(port),
            "127.0.0.1",
            [9; 16],
            &file,
            "/data",
            Arc::default(),
            Arc::default(),
            &tuning,
        )
        .await
        .unwrap();
        assert_eq!(node.file("/data/a.bin").as_deref(), Some(&b"hello"[..]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_and_a_folder_arrive_whole() {
        let node = TestNode::start().await;
        let body = data(300_000);
        let local = node.local_file("a.bin", &body);
        let id = ava1::keys::random_bytes().unwrap();
        let up = upload(
            &node.client,
            &node.console(),
            id,
            &local,
            "/data/games",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/games/a.bin");
        assert_eq!(up.bytes, body.len() as u64);
        assert_eq!(node.file("/data/games/a.bin").as_deref(), Some(&body[..]));

        let dir = node.scratch().join("pc/Game");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("one.txt"), b"one").unwrap();
        std::fs::write(dir.join("sub/two.bin"), data(400_000)).unwrap();
        let id = ava1::keys::random_bytes().unwrap();
        let up = upload(
            &node.client,
            &node.console(),
            id,
            &dir,
            "/data",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/Game");
        assert_eq!(up.files, 2);
        assert_eq!(
            node.file("/data/Game/one.txt").as_deref(),
            Some(&b"one"[..])
        );
        assert_eq!(node.file("/data/Game/sub/two.bin"), Some(data(400_000)));
    }

    /// Passes connections on `at` to `to` until it is aborted, which cuts them all.
    async fn link(at: u16, to: u16) -> (u16, tokio::task::JoinHandle<()>) {
        let l = loop {
            match tokio::net::TcpListener::bind(("127.0.0.1", at)).await {
                Ok(l) => break l,
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        };
        let port = l.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let mut open = tokio::task::JoinSet::new();
            while let Ok((mut a, _)) = l.accept().await {
                open.spawn(async move {
                    if let Ok(mut b) = tokio::net::TcpStream::connect(("127.0.0.1", to)).await {
                        let _ = tokio::io::copy_bidirectional(&mut a, &mut b).await;
                    }
                });
            }
        });
        (port, task)
    }

    /// Cuts the link of a running upload and keeps it down for `down` (nothing listens there).
    async fn upload_over_an_outage(
        down: Duration,
        away_limit: Option<Duration>,
    ) -> (Result<Uploaded, UploadError>, TestNode, Vec<u8>) {
        let node = TestNode::start().await;
        let body = data(6 << 20);
        let local = node.local_file("big.bin", &body);
        let (port, up) = link(0, node.port()).await;
        let client = node.client_through(port);
        let progress: Arc<Progress> = Arc::default();
        let p = progress.clone();
        let cut = tokio::spawn(async move {
            while p.bytes_sent.load(Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            up.abort();
            tokio::time::sleep(down).await;
        });
        let to = node.port();
        let back = tokio::spawn(async move {
            cut.await.unwrap();
            link(port, to).await
        });
        let r = upload(
            &client,
            &node.console(),
            [9; 16],
            &local,
            "/data",
            progress,
            Arc::default(),
            &Tuning {
                bandwidth_cap: Some(4 << 20),
                backoff: Some(Duration::from_millis(5)),
                away_limit,
                ..Tuning::default()
            },
        )
        .await;
        back.await.unwrap().1.abort();
        (r, node, body)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_upload_waits_for_a_ps4_that_comes_back() {
        // Nothing listens for far longer than six quick tries last: the helper was sent again.
        let (r, node, body) = upload_over_an_outage(Duration::from_millis(1500), None).await;
        assert_eq!(r.unwrap().bytes, body.len() as u64);
        assert_eq!(node.file("/data/big.bin"), Some(body));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_upload_gives_up_on_a_ps4_that_stays_away() {
        let (r, node, _) =
            upload_over_an_outage(Duration::from_secs(2), Some(Duration::from_millis(200))).await;
        let reason = r.unwrap_err().reason;
        assert!(
            [
                crate::client::HELPER_NOT_RUNNING,
                crate::client::UNREACHABLE
            ]
            .contains(&reason),
            "{reason}"
        );
        assert_eq!(node.file("/data/big.bin"), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missing_source_is_a_source_error() {
        let node = TestNode::start().await;
        let e = upload(
            &node.client,
            &node.console(),
            [1; 16],
            &node.scratch().join("nope.bin"),
            "/data",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, "source");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_zip_and_a_7z_land_extracted_in_the_folder() {
        let node = TestNode::start().await;
        let big = data(300_000);
        let zip = node.scratch().join("pc/Game.zip");
        std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
        crate::archive::zip::write_zip(
            &zip,
            &[
                ("Game/eboot.bin", &big, true),
                ("Game/sce_sys/param.sfo", b"sfo", false),
            ],
        );
        node.put("/data/games/keep.txt", b"keep".to_vec());
        let progress: Arc<Progress> = Arc::default();
        let up = upload_archive(
            &node.client,
            &node.console(),
            ava1::keys::random_bytes().unwrap(),
            &zip,
            OpenOptions::default(),
            "/data/games/",
            progress.clone(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/games");
        assert_eq!(up.files, 2);
        assert_eq!(node.file("/data/games/Game/eboot.bin"), Some(big.clone()));
        assert_eq!(
            node.file("/data/games/Game/sce_sys/param.sfo").as_deref(),
            Some(&b"sfo"[..])
        );
        // What was already in the folder stays.
        assert_eq!(
            node.file("/data/games/keep.txt").as_deref(),
            Some(&b"keep"[..])
        );
        assert_eq!(
            progress.bytes_total.load(Ordering::Relaxed),
            big.len() as u64 + 3
        );

        let sz = node.scratch().join("pc/Other.7z");
        crate::archive::sevenz::write_7z(&sz, &[("a/one.bin", &big), ("b.txt", b"bee")]);
        let up = upload_archive(
            &node.client,
            &node.console(),
            ava1::keys::random_bytes().unwrap(),
            &sz,
            OpenOptions::default(),
            "/data/x",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.files, 2);
        assert_eq!(node.file("/data/x/a/one.bin"), Some(big));
        assert_eq!(node.file("/data/x/b.txt").as_deref(), Some(&b"bee"[..]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_archive_that_climbs_out_sends_nothing() {
        let node = TestNode::start().await;
        let zip = node.scratch().join("pc/evil.zip");
        std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
        crate::archive::zip::write_zip(
            &zip,
            &[
                ("fine.txt", b"fine", false),
                ("../../evil.txt", b"x", false),
            ],
        );
        let e = upload_archive(
            &node.client,
            &node.console(),
            ava1::keys::random_bytes().unwrap(),
            &zip,
            OpenOptions::default(),
            "/data/games",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, crate::archive::UNSAFE);
        assert_eq!(node.file("/data/games/fine.txt"), None);
        assert_eq!(node.file("/data/evil.txt"), None);
        assert_eq!(node.file("/evil.txt"), None);
    }

    /// Small files and large ones are read in two ways: the reason has to come through both.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_damaged_entry_fails_the_job_as_damaged() {
        for (name, size) in [("small", 24), ("large", 9_000_000)] {
            let node = TestNode::start().await;
            let zip = node.scratch().join("pc/bad.zip");
            std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
            let body = data(size);
            crate::archive::zip::write_zip(&zip, &[("a.bin", &body, false)]);
            let mut bytes = std::fs::read(&zip).unwrap();
            let at = bytes.windows(16).position(|w| w == &body[..16]).unwrap();
            bytes[at] ^= 1;
            std::fs::write(&zip, &bytes).unwrap();
            let e = upload_archive(
                &node.client,
                &node.console(),
                ava1::keys::random_bytes().unwrap(),
                &zip,
                OpenOptions::default(),
                "/data",
                Arc::default(),
                Arc::default(),
                &Tuning::default(),
            )
            .await
            .unwrap_err();
            assert_eq!(e.reason, crate::archive::DAMAGED, "{name}: {e}");
        }
    }

    #[test]
    fn a_silent_source_is_not_called_a_refusal() {
        let e = refused(gen::ERR_STALLED, "no data for 120 s".into());
        assert_eq!(e.reason, "refused");
        assert!(e.message.starts_with("no data was sent"), "{e}");
        assert!(refused(gen::ERR_IO, "x".into())
            .message
            .contains("refused the upload"));
    }

    #[test]
    fn an_archive_lands_in_the_folder_itself() {
        assert_eq!(archive_root("/data/games/"), "/data/games");
        assert_eq!(archive_root("/"), "/");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_rar_lands_extracted_with_its_password() {
        if !crate::archive::rar_helper::helper_path().is_file() {
            eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
            return;
        }
        let node = TestNode::start().await;
        let rar = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/rar/crypted.rar");
        assert!(
            rar.is_file(),
            "missing test fixture {} (is it committed?)",
            rar.display()
        );
        let send = |pw: &'static str| {
            let (client, console, rar) = (node.client.clone(), node.console(), rar.clone());
            async move {
                upload_archive(
                    &client,
                    &console,
                    ava1::keys::random_bytes().unwrap(),
                    &rar,
                    OpenOptions {
                        password: Some(pw.to_string()),
                        ..OpenOptions::default()
                    },
                    "/data/r",
                    Arc::default(),
                    Arc::default(),
                    &Tuning::default(),
                )
                .await
            }
        };
        let e = send("wrong").await.unwrap_err();
        assert_eq!(e.reason, crate::archive::PASSWORD_WRONG, "{e}");
        assert!(
            !e.message.contains("wrong\""),
            "the password is never in a message"
        );
        let up = send("unrar").await.unwrap();
        assert!(up.files >= 1);
        assert_eq!(
            node.file("/data/r/.gitignore").as_deref(),
            Some(&b"target\nCargo.lock\n"[..])
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn tars_land_extracted_without_what_is_left_out() {
        use crate::archive::tar::{write_tar, Codec};
        let node = TestNode::start().await;
        let big = data(300_000);
        std::fs::create_dir_all(node.scratch().join("pc")).unwrap();
        for (name, codec) in [("a.tar", Codec::None), ("b.tar.zst", Codec::Zstd)] {
            let p = node.scratch().join("pc").join(name);
            write_tar(
                &p,
                &[
                    ("G/eboot.bin", &big),
                    ("G/.DS_Store", b"junk"),
                    ("G/x.txt", b"x"),
                ],
                codec,
            );
            let dest = format!("/data/{name}");
            let up = upload_archive(
                &node.client,
                &node.console(),
                ava1::keys::random_bytes().unwrap(),
                &p,
                OpenOptions {
                    excludes: vec![".DS_Store".into()],
                    ..OpenOptions::default()
                },
                &dest,
                Arc::default(),
                Arc::default(),
                &Tuning::default(),
            )
            .await
            .unwrap();
            assert_eq!(up.files, 2, "{name}");
            assert_eq!(node.file(&format!("{dest}/G/eboot.bin")), Some(big.clone()));
            assert_eq!(node.file(&format!("{dest}/G/.DS_Store")), None, "{name}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stopped_listing_is_a_cancel() {
        let node = TestNode::start().await;
        let p = node.scratch().join("pc/c.tar.gz");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        crate::archive::tar::write_tar(&p, &[("a", b"a")], crate::archive::tar::Codec::Gzip);
        let e = upload_archive(
            &node.client,
            &node.console(),
            ava1::keys::random_bytes().unwrap(),
            &p,
            OpenOptions::default(),
            "/data",
            Arc::default(),
            Arc::new(AtomicBool::new(true)),
            &Tuning::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, "cancelled");
    }
}
