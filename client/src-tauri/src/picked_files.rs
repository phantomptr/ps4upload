//! Files picked on a phone, made into real paths the engine can open.
//!
//! The engine (linked into the phone app) reads a local path. A phone's file picker does not give
//! one:
//! - Android hands back a `content://` address. [`picked_stage`] opens it (through the fs plugin,
//!   which asks Android for the file) and copies it, piece by piece, into
//!   `<app cache>/picked/<job>/<name>`; the page passes that path on.
//! - iOS copies the picked file into the app's temporary `<bundle>-Inbox` folder itself and hands
//!   back a `file://` address of that copy; the page only turns it into a path.
//!
//! Either copy goes once its job is over ([`picked_release`], called by the page), and at the next
//! start whatever is left goes too ([`sweep`]), except a copy the engine's queue still has to
//! read: the queue is kept over a restart (a phone closes an app in the background whenever it
//! likes), so a package waiting in it still needs its copy.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// The event a copy in progress sends (`{ job, name, done, total }`), at most every [`PROGRESS_EVERY`].
pub const PROGRESS_EVENT: &str = "picked-progress";
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Copied in pieces of this size: a game package of many GB never sits in memory.
const CHUNK: usize = 4 << 20;
/// The folder under the app's cache folder the copies go in.
const PICKED_DIR: &str = "picked";
/// A name for a copy when Android tells nothing usable.
const FALLBACK_NAME: &str = "picked-file";

/// Copies in progress, by job, with the flag that stops one.
static RUNNING: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Staged {
    /// The copy, a real path; empty when skipped.
    path: String,
    /// The file's name, as shown on the phone.
    name: String,
    size: u64,
    /// Not copied: its name does not end in one of the accepted extensions.
    skipped: bool,
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    job: &'a str,
    name: &'a str,
    done: u64,
    total: u64,
}

/// Android: copy the picked `content://` file into the app's cache folder and say where it is.
/// `job` names this copy (letters, digits and `-` are kept); `accept` (lower-case extensions, no
/// dot) skips a file of another kind before anything is copied. Off Android there is nothing to
/// copy and this fails.
#[tauri::command]
pub async fn picked_stage<R: Runtime>(
    app: AppHandle<R>,
    uri: String,
    job: String,
    accept: Vec<String>,
) -> Result<Staged, String> {
    if !uri.starts_with("content://") {
        return Err("not a content:// address".into());
    }
    let job = clean_job(&job).ok_or("bad job name")?;
    let root = picked_root(&app)?;
    let cancel = Arc::new(AtomicBool::new(false));
    running_insert(&job, cancel.clone());
    let res = tauri::async_runtime::spawn_blocking(move || {
        stage_blocking(&app, &uri, &job, &accept, &root, &cancel)
    })
    .await
    .map_err(|e| format!("picked_stage: {e}"));
    res?
}

/// Stop the copy `job` (its partial copy is removed).
#[tauri::command]
pub fn picked_cancel(job: String) {
    if let Ok(guard) = RUNNING.lock() {
        if let Some(flag) = guard.as_ref().and_then(|m| m.get(&job)) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

/// Remove one copy, only if it is one: inside `<cache>/picked/<job>/` (the job's folder goes) or
/// directly inside an iOS `-Inbox` folder of the temporary folder. True when something went.
#[tauri::command]
pub async fn picked_release<R: Runtime>(app: AppHandle<R>, path: String) -> Result<bool, String> {
    // A computer's own paths are never copies.
    if !cfg!(any(target_os = "android", target_os = "ios")) {
        return Ok(false);
    }
    let root = picked_root(&app).ok();
    let tmp = std::env::temp_dir();
    tauri::async_runtime::spawn_blocking(move || release(root.as_deref(), &tmp, Path::new(&path)))
        .await
        .map_err(|e| format!("picked_release: {e}"))
}

/// At start: every copy a former run left behind goes, except those the engine's queue (in
/// `engine_data`, the engine's data folder) still has to read. Phones only: a computer's
/// temporary folder is not this app's alone.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn sweep<R: Runtime>(app: &AppHandle<R>, engine_data: Option<PathBuf>) {
    // Once a process: Android can run the app's setup again when it makes the screen again
    // (engine_mobile.rs), and by then the engine may be reading copies made in this run.
    static SWEPT: AtomicBool = AtomicBool::new(false);
    if SWEPT.swap(true, Ordering::Relaxed) {
        return;
    }
    let root = picked_root(app).ok();
    std::thread::spawn(move || {
        let keep = match engine_data {
            Some(dir) => queue_sources(&dir.join(QUEUE_FILE)),
            None => Some(HashSet::new()),
        };
        let Some(keep) = keep else {
            eprintln!("[picked] the queue cannot be read: every copy stays for now");
            return;
        };
        let n = sweep_all(root.as_deref(), &std::env::temp_dir(), &keep);
        if n > 0 {
            eprintln!("[picked] removed {n} copies left from before");
        }
    });
}

fn picked_root<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|d| d.join(PICKED_DIR))
        .map_err(|e| format!("no cache folder: {e}"))
}

fn running_insert(job: &str, flag: Arc<AtomicBool>) {
    if let Ok(mut guard) = RUNNING.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(job.to_string(), flag);
    }
}

fn running_remove(job: &str) {
    if let Ok(mut guard) = RUNNING.lock() {
        if let Some(m) = guard.as_mut() {
            m.remove(job);
        }
    }
}

fn stage_blocking<R: Runtime>(
    app: &AppHandle<R>,
    uri: &str,
    job: &str,
    accept: &[String],
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Staged, String> {
    let out = stage_inner(app, uri, job, accept, root, cancel);
    running_remove(job);
    if out.is_err() {
        let _ = std::fs::remove_dir_all(root.join(job));
    }
    out
}

fn stage_inner<R: Runtime>(
    app: &AppHandle<R>,
    uri: &str,
    job: &str,
    accept: &[String],
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Staged, String> {
    let file = open_picked(app, uri)?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let name = fd_name(&file)
        .or_else(|| name_from_uri(uri))
        .unwrap_or_else(|| FALLBACK_NAME.to_string());
    if !accepted(&name, accept) {
        return Ok(Staged {
            path: String::new(),
            name,
            size: total,
            skipped: true,
        });
    }
    let dir = root.join(job);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let dest = dir.join(&name);
    let mut out = std::fs::File::create(&dest)
        .map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    let name_ref = name.as_str();
    let send = |done: u64, total: u64| {
        let _ = app.emit(
            PROGRESS_EVENT,
            Progress {
                job,
                name: name_ref,
                done,
                total,
            },
        );
    };
    send(0, total);
    let mut last = Instant::now();
    let done = copy_chunked(file, &mut out, cancel, |done| {
        if last.elapsed() >= PROGRESS_EVERY {
            last = Instant::now();
            send(done, total);
        }
    })
    .map_err(|e| copy_error(&e))?;
    out.sync_all().map_err(|e| copy_error(&e))?;
    send(done, total.max(done));
    Ok(Staged {
        path: dest.to_string_lossy().into_owned(),
        name,
        size: done,
        skipped: false,
    })
}

#[cfg(target_os = "android")]
fn open_picked<R: Runtime>(app: &AppHandle<R>, uri: &str) -> Result<std::fs::File, String> {
    use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
    let path: FilePath = uri.parse().map_err(|_| "bad address".to_string())?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    app.fs()
        .open(path, opts)
        .map_err(|e| format!("cannot open the picked file: {e}"))
}

#[cfg(not(target_os = "android"))]
fn open_picked<R: Runtime>(_app: &AppHandle<R>, _uri: &str) -> Result<std::fs::File, String> {
    Err("only the Android app copies picked files".into())
}

/// Android: the name behind an open file descriptor (`/proc/self/fd/N` points at the real file
/// for a file on the phone's storage). None for a pipe, a socket or anything nameless.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn fd_name(file: &std::fs::File) -> Option<String> {
    use std::os::fd::AsRawFd;
    let target = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    if !target.is_absolute() {
        return None;
    }
    let name = target.file_name()?.to_string_lossy().into_owned();
    // A removed file reads "name (deleted)": keep the name.
    clean_name(name.strip_suffix(" (deleted)").unwrap_or(&name))
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
fn fd_name(_file: &std::fs::File) -> Option<String> {
    None
}

/// The file name a `content://` address carries, when it carries one: the last part of its last
/// segment, decoded (`.../document/primary%3ADownload%2Fgame.pkg` → `game.pkg`). None for an id
/// such as `msf:1234` or `1234`.
pub fn name_from_uri(uri: &str) -> Option<String> {
    let rest = uri.split_once("://")?.1;
    let rest = rest.split(['?', '#']).next()?;
    let seg = rest.rsplit('/').find(|s| !s.is_empty())?;
    let decoded = percent_decode(seg);
    let last = decoded.rsplit(['/', ':']).next()?;
    // An id, not a name.
    if !last.contains('.') {
        return None;
    }
    clean_name(last)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A safe file name: no folder parts, no control characters, not `.`/`..`, at most 200 bytes
/// (kept on a character boundary, the extension kept). None when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() {
        return None;
    }
    const MAX: usize = 200;
    if s.len() <= MAX {
        return Some(s);
    }
    let ext = s
        .rfind('.')
        .map(|i| &s[i..])
        .filter(|e| e.len() <= 16)
        .unwrap_or("");
    let mut cut = MAX - ext.len();
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(format!("{}{ext}", &s[..cut]))
}

/// A job name kept to letters, digits and `-` (it names a folder); None when empty or too long.
pub fn clean_job(job: &str) -> Option<String> {
    let ok = !job.is_empty()
        && job.len() <= 64
        && job.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    ok.then(|| job.to_string())
}

/// Whether `name` ends in one of `accept` (lower-case, no dot); an empty list takes anything.
pub fn accepted(name: &str, accept: &[String]) -> bool {
    if accept.is_empty() {
        return true;
    }
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    accept
        .iter()
        .any(|a| a.trim_start_matches('.').eq_ignore_ascii_case(&ext))
}

/// Copy `from` into `to` in [`CHUNK`] pieces, calling `progress(bytes so far)` after each, until
/// the end or until `cancel` is set (then an `Interrupted` error).
pub fn copy_chunked<Rd: Read, W: Write>(
    mut from: Rd,
    to: &mut W,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> std::io::Result<u64> {
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "cancelled",
            ));
        }
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buf[..n])?;
        done += n as u64;
        progress(done);
    }
    to.flush()?;
    Ok(done)
}

/// The page's text for a failed copy: a token it can translate, then the detail.
fn copy_error(e: &std::io::Error) -> String {
    // ENOSPC: the phone is full.
    if e.raw_os_error() == Some(28) || e.kind() == std::io::ErrorKind::StorageFull {
        return format!("no_room: {e}");
    }
    if e.kind() == std::io::ErrorKind::Interrupted {
        return "cancelled".into();
    }
    format!("copy_failed: {e}")
}

fn canonical_or_same(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The iOS copies' folders in `tmp`: `-Inbox` is the suffix the picker gives its copies' folder.
fn inbox_dirs(tmp: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(tmp) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("-Inbox"))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// See [`picked_release`].
pub fn release(root: Option<&Path>, tmp: &Path, path: &Path) -> bool {
    let path = canonical_or_same(path);
    if let Some(root) = root {
        let root = canonical_or_same(root);
        if let Ok(rel) = path.strip_prefix(&root) {
            // <root>/<job>/<name>: the job's folder goes.
            let mut parts = rel.components();
            if let (Some(job), Some(_), None) = (parts.next(), parts.next(), parts.next()) {
                return std::fs::remove_dir_all(root.join(job)).is_ok();
            }
            return false;
        }
    }
    for dir in inbox_dirs(tmp) {
        if path.parent() == Some(canonical_or_same(&dir).as_path()) && path.is_file() {
            return std::fs::remove_file(&path).is_ok();
        }
    }
    false
}

/// The engine's queue file in its data folder (ps4upload-engine queue.rs `FILE`).
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
const QUEUE_FILE: &str = "engine-queue.json";

/// The local files the engine's queue may still read: `request.src` and `request.archive` of
/// every item that is not `done` or `cancelled` (a failed or interrupted one can be resumed).
/// An empty set when there is no queue file; None when the file cannot be read or understood,
/// so nothing is removed on a guess.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub fn queue_sources(file: &Path) -> Option<HashSet<PathBuf>> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(HashSet::new()),
        Err(_) => return None,
    };
    let stored: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let mut keep = HashSet::new();
    for item in stored.get("items")?.as_array()? {
        let status = item.get("status").and_then(|s| s.as_str()).unwrap_or("");
        if matches!(status, "done" | "cancelled") {
            continue;
        }
        for key in ["src", "archive"] {
            let path = item
                .get("request")
                .and_then(|r| r.get(key))
                .and_then(|v| v.as_str());
            if let Some(path) = path.filter(|p| p.starts_with('/')) {
                keep.insert(canonical_or_same(Path::new(path)));
            }
        }
    }
    Some(keep)
}

/// See [`sweep`]. How many copies went. `keep`: files that stay (with their job's folder).
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub fn sweep_all(root: Option<&Path>, tmp: &Path, keep: &HashSet<PathBuf>) -> u32 {
    let mut n = 0;
    if let Some(root) = root {
        if let Ok(rd) = std::fs::read_dir(root) {
            for e in rd.flatten() {
                let here = canonical_or_same(&e.path());
                if keep.iter().any(|k| k.starts_with(&here)) {
                    continue;
                }
                let ok = if e.path().is_dir() {
                    std::fs::remove_dir_all(e.path()).is_ok()
                } else {
                    std::fs::remove_file(e.path()).is_ok()
                };
                n += u32::from(ok);
            }
        }
    }
    for dir in inbox_dirs(tmp) {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if keep.contains(&canonical_or_same(&e.path())) {
                continue;
            }
            if e.path().is_file() && std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "ps4upload-picked-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_from_content_addresses() {
        assert_eq!(
            name_from_uri(
                "content://com.android.externalstorage.documents/document/primary%3ADownload%2FGame%20One.pkg"
            )
            .as_deref(),
            Some("Game One.pkg")
        );
        assert_eq!(
            name_from_uri("content://media/external/file/CUSA00001.json?x=1").as_deref(),
            Some("CUSA00001.json")
        );
        assert_eq!(
            name_from_uri(
                "content://com.android.providers.downloads.documents/document/msf%3A1234"
            ),
            None
        );
        assert_eq!(name_from_uri("content://x/document/1234"), None);
        assert_eq!(name_from_uri("not an address"), None);
        // A broken escape stays as it is.
        assert_eq!(
            name_from_uri("content://x/a%2.pkg").as_deref(),
            Some("a%2.pkg")
        );
    }

    #[test]
    fn clean_names() {
        assert_eq!(clean_name("a/b\\c.pkg").as_deref(), Some("a_b_c.pkg"));
        assert_eq!(clean_name("..").as_deref(), None);
        assert_eq!(clean_name(" ").as_deref(), None);
        assert_eq!(clean_name("..hidden.elf").as_deref(), Some("hidden.elf"));
        assert_eq!(clean_name("a\nb.bin").as_deref(), Some("a_b.bin"));
        let long = format!("{}.pkg", "é".repeat(150));
        let got = clean_name(&long).unwrap();
        assert!(got.len() <= 200);
        assert!(got.ends_with(".pkg"));
    }

    #[test]
    fn job_names() {
        assert_eq!(clean_job("abc-123").as_deref(), Some("abc-123"));
        assert_eq!(clean_job(""), None);
        assert_eq!(clean_job("../x"), None);
        assert_eq!(clean_job(&"a".repeat(65)), None);
    }

    #[test]
    fn accepted_extensions() {
        let pkg = vec!["pkg".to_string()];
        assert!(accepted("Game.PKG", &pkg));
        assert!(!accepted("Game.zip", &pkg));
        assert!(!accepted("pkg", &pkg));
        assert!(accepted("anything", &[]));
    }

    #[test]
    fn copies_in_pieces_and_stops_when_asked() {
        let data = vec![7u8; CHUNK * 2 + 123];
        let mut out = Vec::new();
        let mut calls = Vec::new();
        let n = copy_chunked(&data[..], &mut out, &AtomicBool::new(false), |d| {
            calls.push(d)
        })
        .unwrap();
        assert_eq!(n, data.len() as u64);
        assert_eq!(out, data);
        assert_eq!(calls.last().copied(), Some(data.len() as u64));
        assert!(calls.len() >= 3);

        let stop = AtomicBool::new(true);
        let err = copy_chunked(&data[..], &mut Vec::new(), &stop, |_| {}).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(copy_error(&err), "cancelled");
    }

    #[test]
    fn releases_only_its_own_copies() {
        let base = tempdir("release");
        let root = base.join("picked");
        let tmp = base.join("tmp");
        std::fs::create_dir_all(root.join("job1")).unwrap();
        std::fs::write(root.join("job1/game.pkg"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("app-Inbox")).unwrap();
        std::fs::write(tmp.join("app-Inbox/c.json"), b"x").unwrap();
        std::fs::write(tmp.join("other.txt"), b"x").unwrap();

        assert!(!release(Some(&root), &tmp, &tmp.join("other.txt")));
        assert!(tmp.join("other.txt").exists());
        assert!(!release(Some(&root), &tmp, &root.join("job1")));
        assert!(release(Some(&root), &tmp, &root.join("job1/game.pkg")));
        assert!(!root.join("job1").exists());
        assert!(release(Some(&root), &tmp, &tmp.join("app-Inbox/c.json")));
        assert!(!tmp.join("app-Inbox/c.json").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sweep_removes_every_copy_and_nothing_else() {
        let base = tempdir("sweep");
        let root = base.join("picked");
        let tmp = base.join("tmp");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/x.pkg"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("app-Inbox")).unwrap();
        std::fs::write(tmp.join("app-Inbox/y.elf"), b"x").unwrap();
        std::fs::write(tmp.join("keep.txt"), b"x").unwrap();
        assert_eq!(sweep_all(Some(&root), &tmp, &HashSet::new()), 2);
        assert!(!root.join("a").exists());
        assert!(!tmp.join("app-Inbox/y.elf").exists());
        assert!(tmp.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sweep_keeps_what_the_queue_still_reads() {
        let base = tempdir("sweep-queue");
        let root = base.join("picked");
        let tmp = base.join("tmp");
        for job in ["waiting", "failed", "done", "stray"] {
            std::fs::create_dir_all(root.join(job)).unwrap();
            std::fs::write(root.join(job).join("g.pkg"), b"x").unwrap();
        }
        std::fs::create_dir_all(tmp.join("app-Inbox")).unwrap();
        std::fs::write(tmp.join("app-Inbox/queued.pkg"), b"x").unwrap();
        std::fs::write(tmp.join("app-Inbox/old.pkg"), b"x").unwrap();
        let item = |status: &str, key: &str, path: PathBuf| {
            serde_json::json!({ "id": status, "status": status, "request": { key: path } })
        };
        let queue = base.join("engine-queue.json");
        let stored = serde_json::json!({ "version": 1, "items": [
            item("queued", "src", root.join("waiting/g.pkg")),
            item("failed", "archive", root.join("failed/g.pkg")),
            item("done", "src", root.join("done/g.pkg")),
            item("interrupted", "src", tmp.join("app-Inbox/queued.pkg")),
            // On the PS4 or a link: not a file of this phone.
            { "id": "x", "status": "queued", "request": { "path": "/data/pkg/a.pkg" } },
            { "id": "y", "status": "queued", "request": { "src": "https://example.com/a.pkg" } },
        ]});
        std::fs::write(&queue, stored.to_string()).unwrap();
        let keep = queue_sources(&queue).unwrap();
        assert_eq!(keep.len(), 3);
        assert_eq!(sweep_all(Some(&root), &tmp, &keep), 3);
        assert!(root.join("waiting/g.pkg").exists());
        assert!(root.join("failed/g.pkg").exists());
        assert!(!root.join("done").exists());
        assert!(!root.join("stray").exists());
        assert!(tmp.join("app-Inbox/queued.pkg").exists());
        assert!(!tmp.join("app-Inbox/old.pkg").exists());

        // No queue yet: nothing to keep. A file that cannot be understood: no answer.
        assert_eq!(queue_sources(&base.join("none.json")), Some(HashSet::new()));
        std::fs::write(&queue, b"{ not json").unwrap();
        assert_eq!(queue_sources(&queue), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
