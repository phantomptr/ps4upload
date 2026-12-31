//! Copies from a saved source to this computer: `POST /api/sources/fetch`. What the app uses
//! to send a file or folder from a server to the PS4 (fetched here first, then the usual upload),
//! and what an assistant asks for with `sources_fetch`.
//!
//! A fetch is a background job kept in memory; `GET /api/sources/fetch/{id}` follows it. Files go
//! to `dest_dir` when given, else to a folder of the engine's own (`<data>/staging/sources/<id>`).
//! A file is written as `<name>.part` and renamed once whole, so a cut-off copy is never taken
//! for a finished one.
//!
//! The engine's own copies are temporary: one whose upload is done or cancelled is removed
//! ([`release_after_transfer`], started by `POST /api/transfers` and `/api/transfers/archive`), a
//! failed upload keeps it for a retry until its queue item is removed, a fetch that failed or was
//! stopped removes what it wrote (nothing goes on with it), and at engine start [`sweep_staging`]
//! removes any left from more than a day before.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::Path as UrlPath;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::{api, path, RemoteError};

/// The bytes one read from the source asks for.
const CHUNK: u64 = 4 << 20;
/// Left free on this computer by a copy: it never fills the disk to the last byte.
const HEADROOM: u64 = 1 << 30;
/// Files one fetch copies at most.
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// One fetch as `GET /api/sources/fetch/{id}` shows it.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: String,
    /// What is copied (`remote://...`).
    pub src: String,
    /// The folder it goes into.
    pub dest: String,
    /// The copy itself once there: the file, or the folder named like the source's.
    pub local_path: String,
    pub state: State,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub error: Option<String>,
}

struct Job {
    view: Mutex<View>,
    done: AtomicU64,
    cancel: AtomicBool,
    /// When it ended (done, failed or cancelled): kept [`KEEP_FINISHED`] after that.
    ended: Mutex<Option<std::time::Instant>>,
}

/// How long a fetch that ended can still be asked about.
const KEEP_FINISHED: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Forgets the fetches that ended more than `keep` ago.
fn prune(map: &mut HashMap<String, Arc<Job>>, keep: std::time::Duration) {
    map.retain(|_, j| {
        j.ended
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none_or(|at| at.elapsed() < keep)
    });
}

fn jobs() -> &'static Mutex<HashMap<String, Arc<Job>>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Arc<Job>>>> = OnceLock::new();
    JOBS.get_or_init(Default::default)
}

fn job(id: &str) -> Option<Arc<Job>> {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
}

/// Whether any copy runs now.
pub fn any_running() -> bool {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|j| j.ended.lock().unwrap_or_else(|e| e.into_inner()).is_none())
}

fn view_of(j: &Job) -> View {
    let mut v = j.view.lock().unwrap_or_else(|e| e.into_inner()).clone();
    v.bytes_done = j.done.load(Ordering::Relaxed);
    v
}

/// The folder of the engine's own copies: `<data>/staging/sources` (in tests, one temp folder).
pub fn staging_root() -> Option<PathBuf> {
    #[cfg(test)]
    {
        static ROOT: OnceLock<PathBuf> = OnceLock::new();
        Some(ROOT.get_or_init(|| super::test_dir("staging")).clone())
    }
    #[cfg(not(test))]
    {
        ps4upload_core::state_dir::state_dir().map(|d| d.join("staging").join("sources"))
    }
}

/// Where a fetch with no `dest_dir` goes.
fn staging(id: &str) -> Result<PathBuf, String> {
    staging_root()
        .map(|b| b.join(id))
        .ok_or_else(|| "no data folder to copy into; give dest_dir".to_string())
}

/// The fetch folder (`<staging root>/<fetch id>`) holding `src`, when `src` is one of the
/// engine's own copies.
pub fn staging_dir_of(root: &Path, src: &Path) -> Option<PathBuf> {
    let rest = src.strip_prefix(root).ok()?;
    let first = rest.components().next()?;
    let id = first.as_os_str().to_str()?;
    (id.starts_with('f') && rest.components().count() >= 2).then(|| root.join(id))
}

/// [`staging_dir_of`] this engine's own folder.
pub fn staged_copy(src: &Path) -> Option<PathBuf> {
    staging_dir_of(&staging_root()?, src)
}

/// An upload in this state no longer needs its copy: done, cancelled, or gone from the queue.
/// A failed one can be retried, so its copy stays.
pub fn releases(state: Option<crate::transfers::State>) -> bool {
    use crate::transfers::State as T;
    matches!(state, None | Some(T::Done) | Some(T::Cancelled))
}

/// Uploads still reading each fetch folder.
fn holds() -> &'static Mutex<HashMap<PathBuf, usize>> {
    static H: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
    H.get_or_init(Default::default)
}

/// How often a held copy's upload is looked at.
const HOLD_POLL: std::time::Duration = std::time::Duration::from_secs(2);

/// Removes the fetch folder `dir` once the upload `transfer` is done or cancelled and nothing else
/// reads it: another upload, or an item of the queue that waits or can be resumed. A failed upload
/// keeps it: a retry needs it.
pub fn release_after_transfer(st: crate::AppState, transfer: String, dir: PathBuf) {
    *holds()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(dir.clone())
        .or_insert(0) += 1;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(HOLD_POLL).await;
            if releases(st.transfers.get(&transfer).map(|v| v.state)) {
                break;
            }
        }
        let last = {
            let mut h = holds().lock().unwrap_or_else(|e| e.into_inner());
            let n = h.get_mut(&dir).map(|n| {
                *n -= 1;
                *n
            });
            if n == Some(0) {
                h.remove(&dir);
            }
            n == Some(0)
        };
        if last {
            while dir.exists() && crate::browser_upload::still_needed(&st, &dir) {
                tokio::time::sleep(HOLD_POLL).await;
            }
            let _ = tokio::fs::remove_dir_all(&dir).await;
            ps4upload_core::clog!(Info, "sources", "copy {} removed", dir.display());
        }
    });
}

/// Removes the fetch folders in `root` last changed more than `older_than` ago that nothing
/// `needed` (left by an engine that stopped before their uploads ended). Returns how many went.
pub fn sweep_staging(
    root: &Path,
    older_than: std::time::Duration,
    needed: &dyn Fn(&Path) -> bool,
) -> usize {
    let Ok(rd) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > older_than);
        if old && !needed(&e.path()) {
            let p = e.path();
            let gone = if p.is_dir() {
                std::fs::remove_dir_all(&p)
            } else {
                std::fs::remove_file(&p)
            };
            if gone.is_ok() {
                n += 1;
            }
        }
    }
    if n > 0 {
        ps4upload_core::clog!(
            Info,
            "sources",
            "removed {n} old copies from {}",
            root.display()
        );
    }
    n
}

/// Why `total` bytes do not go where `free` are free.
pub(crate) fn no_room(free: u64, total: u64) -> Option<String> {
    (free < total.saturating_add(HEADROOM)).then(|| {
        let gib = |n: u64| format!("{:.1} GiB", n as f64 / f64::from(1 << 30));
        format!(
            "not enough free space on this computer: the copy needs {}, {} are free",
            gib(total),
            gib(free)
        )
    })
}

#[derive(Deserialize)]
pub struct FetchBody {
    /// The file or folder on a saved source (`remote://<id>/<path>`).
    pub path: String,
    /// A folder on this computer; left out, one of the engine's own.
    #[serde(default)]
    pub dest_dir: Option<String>,
}

/// `POST /api/sources/fetch {path, dest_dir?}` → `{id, dest, local_path}`: starts copying a file
/// or folder from a saved source to this computer.
pub async fn start(Json(b): Json<FetchBody>) -> Response {
    let src = b.path.trim().to_string();
    let parsed = match path::parse(&src) {
        Ok(p) => p,
        Err(e) => return api::remote_err(&e),
    };
    let entry = match api::stat(&src).await {
        Ok(e) => e,
        Err(e) => return api::remote_err(&e),
    };
    let files = if entry.is_dir {
        match api::walk_whole(&src, MAX_FILES + 1).await {
            Ok(v) if v.len() > MAX_FILES => {
                return crate::api_err(
                    StatusCode::BAD_REQUEST,
                    "too_many",
                    format!("this folder holds more than {MAX_FILES} files"),
                )
            }
            Ok(v) => v,
            Err(e) => return api::remote_err(&e),
        }
    } else {
        vec![(src.clone(), entry.clone())]
    };
    let mut r = [0u8; 6];
    let _ = getrandom::fill(&mut r);
    let id = format!(
        "f{}",
        r.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let dest = match b
        .dest_dir
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(d) if Path::new(d).is_absolute() => PathBuf::from(d),
        Some(_) => {
            return crate::api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "dest_dir must be a full path on this computer",
            )
        }
        None => match staging(&id) {
            Ok(d) => d,
            Err(e) => return crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
        },
    };
    let name = parsed
        .path
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("source")
        .to_string();
    let local_path = match path::local_join(&dest, &name) {
        Ok(p) => p,
        Err(e) => return api::remote_err(&e),
    };
    if local_path.exists() {
        return crate::api_err(
            StatusCode::CONFLICT,
            "exists",
            format!("{} is already there", local_path.display()),
        );
    }
    // Before anything is written: on a disk where capitals do not count (most Mac and Windows
    // disks) the second of two such names replaced the first, and the copy ended as done.
    if entry.is_dir && ignores_case(&dest) {
        let base = src.trim_end_matches('/');
        let rels: Vec<String> = files
            .iter()
            .map(|(remote, _)| {
                let rel = remote.strip_prefix(base).unwrap_or(remote);
                path::decode_rel(rel.trim_start_matches('/'))
            })
            .collect();
        let clash = ps4upload_ava1::upload::case_clash(rels.iter().map(|r| (r.as_str(), false)));
        if let Some((a, b)) = clash {
            return crate::api_err(
                StatusCode::CONFLICT,
                ps4upload_ava1::upload::NAME_CLASH,
                format!(
                    "{a} and {b} differ only in capital letters, and this computer's disk keeps \
                     just one of them: nothing was copied. Rename one on the server"
                ),
            );
        }
    }
    let total = files
        .iter()
        .fold(0u64, |n, (_, e)| n.saturating_add(e.size));
    // Before hours of copying, not after them.
    let at = dest.clone();
    let free = tokio::task::spawn_blocking(move || ps4upload_fpkg::space::free_bytes(&at))
        .await
        .ok()
        .flatten();
    if let Some(words) = free.and_then(|free| no_room(free, total)) {
        return crate::api_err(StatusCode::INSUFFICIENT_STORAGE, "no_room_here", words);
    }
    let j = Arc::new(Job {
        view: Mutex::new(View {
            id: id.clone(),
            src: src.clone(),
            dest: dest.display().to_string(),
            local_path: local_path.display().to_string(),
            state: State::Running,
            bytes_done: 0,
            bytes_total: total,
            files_done: 0,
            files_total: files.len() as u64,
            error: None,
        }),
        done: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
        ended: Mutex::new(None),
    });
    {
        let mut all = jobs().lock().unwrap_or_else(|e| e.into_inner());
        prune(&mut all, KEEP_FINISHED);
        all.insert(id.clone(), Arc::clone(&j));
    }
    ps4upload_core::clog!(
        Info,
        "sources",
        "fetch {id}: {} file(s), {total} bytes, to {}",
        files.len(),
        dest.display()
    );
    let base = src.trim_end_matches('/').to_string();
    let is_dir = entry.is_dir;
    let job = Arc::clone(&j);
    // Our own folder is removed whole when the copy does not finish; in a folder the caller gave,
    // what this copy wrote goes (`copy_all`).
    let own = b.dest_dir.as_deref().is_none_or(|d| d.trim().is_empty());
    let own_dir = dest.clone();
    tokio::spawn(async move {
        let r = copy_all(&job, &files, &base, is_dir, &local_path).await;
        if r.is_err() && own {
            let _ = tokio::fs::remove_dir_all(&own_dir).await;
        }
        let mut v = job.view.lock().unwrap_or_else(|e| e.into_inner());
        match r {
            Ok(()) => v.state = State::Done,
            Err(e) if job.cancel.load(Ordering::Relaxed) => {
                v.state = State::Cancelled;
                v.error = Some(e);
            }
            Err(e) => {
                ps4upload_core::clog!(Warn, "sources", "fetch {}: {e}", v.id);
                v.state = State::Failed;
                v.error = Some(e);
            }
        }
        *job.ended.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
    });
    let v = view_of(&j);
    Json(json!({ "id": v.id, "dest": v.dest, "local_path": v.local_path })).into_response()
}

/// Whether two names that differ only in capital letters are one file in `dir` (or, while it
/// is not there yet, in the nearest folder above it that is): asked of the disk itself, by
/// looking the folder up under its own name with the capitals swapped.
pub(crate) fn ignores_case(dir: &Path) -> bool {
    let mut at = Some(dir);
    while let Some(p) = at {
        let name = p.file_name().and_then(|n| n.to_str());
        if let (Ok(meta), Some(name)) = (std::fs::metadata(p), name) {
            let swapped: String = name
                .chars()
                .map(|c| match c {
                    c if c.is_ascii_lowercase() => c.to_ascii_uppercase(),
                    c => c.to_ascii_lowercase(),
                })
                .collect();
            if swapped != name {
                return std::fs::metadata(p.with_file_name(swapped))
                    .is_ok_and(|other| same_file(&meta, &other));
            }
        }
        at = p.parent();
    }
    // No folder on the way has a letter in its name: what such disks usually are.
    cfg!(any(target_os = "macos", windows))
}

#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    // Found under the swapped name too: the one folder, on Windows' disks.
    true
}

/// Copies `files` to `local`. When it does not finish, what it wrote goes again: nothing takes such
/// a copy up, a full disk would stay full, and the next try would find `local` there already.
async fn copy_all(
    job: &Job,
    files: &[(String, super::Entry)],
    base: &str,
    is_dir: bool,
    local: &Path,
) -> Result<(), String> {
    let mut begun = Vec::new();
    let r = copy_each(job, files, base, is_dir, local, &mut begun).await;
    if r.is_err() && is_dir {
        for (to, _) in begun.iter().filter(|(_, landed)| *landed) {
            let _ = tokio::fs::remove_file(to).await;
        }
        for (to, _) in &begun {
            // Only empty folders go: something else may have been put there meanwhile.
            for dir in to.ancestors().skip(1).take_while(|d| d.starts_with(local)) {
                if tokio::fs::remove_dir(dir).await.is_err() {
                    break;
                }
            }
        }
    }
    r
}

async fn copy_each(
    job: &Job,
    files: &[(String, super::Entry)],
    base: &str,
    is_dir: bool,
    local: &Path,
    // Each file's place here, and whether this copy put one there.
    begun: &mut Vec<(PathBuf, bool)>,
) -> Result<(), String> {
    for (remote, _) in files {
        let to = if is_dir {
            let rel = remote
                .strip_prefix(base)
                .unwrap_or(remote)
                .trim_start_matches('/');
            let mut p = local.to_path_buf();
            for seg in path::decode_rel(rel).split('/').filter(|s| !s.is_empty()) {
                p = path::local_join(&p, seg).map_err(|e| api::error_with_hint(&e))?;
            }
            p
        } else {
            local.to_path_buf()
        };
        begun.push((to.clone(), false));
        copy_one(job, remote, &to).await?;
        if let Some(last) = begun.last_mut() {
            last.1 = true;
        }
        job.view
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .files_done += 1;
    }
    if files.is_empty() && is_dir {
        tokio::fs::create_dir_all(local)
            .await
            .map_err(|e| format!("{}: {e}", local.display()))?;
    }
    Ok(())
}

async fn copy_one(job: &Job, remote: &str, to: &Path) -> Result<(), String> {
    let (file, _) = api::open_file(remote)
        .await
        .map_err(|e| api::error_with_hint(&e))?;
    if let Some(dir) = to.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut out = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("{}: {e}", part.display()))?;
    let size = file.size();
    // How far the source was read; `piece` is what the last read brought.
    let mut at = 0u64;
    let mut piece: Vec<u8> = Vec::new();
    loop {
        if job.cancel.load(Ordering::Relaxed) {
            drop(out);
            let _ = tokio::fs::remove_file(&part).await;
            return Err("cancelled".into());
        }
        let left = size - at;
        let next = async {
            if left == 0 {
                return Ok(Vec::new());
            }
            match file.read_at(at, CHUNK.min(left)).await {
                Ok(b) if b.is_empty() => Err(RemoteError::Io(format!(
                    "{remote} ended at {at} of {size} bytes"
                ))),
                other => other,
            }
        };
        // The next piece is read while this one is written: the network and the disk work at the
        // same time.
        let (wrote, next) = tokio::join!(out.write_all(&piece), next);
        if let Err(e) = wrote {
            // A full disk, most often: the cut-off file must not stay and keep it full.
            drop(out);
            let _ = tokio::fs::remove_file(&part).await;
            return Err(format!("{}: {e}", part.display()));
        }
        job.done.fetch_add(piece.len() as u64, Ordering::Relaxed);
        if left == 0 {
            break;
        }
        piece = match next {
            Ok(b) => b,
            Err(e) => {
                drop(out);
                let _ = tokio::fs::remove_file(&part).await;
                return Err(api::error_with_hint(&e));
            }
        };
        at += piece.len() as u64;
    }
    let landed = match out.flush().await {
        Ok(()) => {
            drop(out);
            tokio::fs::rename(&part, to)
                .await
                .map_err(|e| format!("{}: {e}", to.display()))
        }
        Err(e) => {
            drop(out);
            Err(format!("{}: {e}", part.display()))
        }
    };
    if landed.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    landed
}

/// `GET /api/sources/fetch/{id}` → the fetch ([`View`]).
pub async fn status(UrlPath(id): UrlPath<String>) -> Response {
    match job(&id) {
        Some(j) => Json(view_of(&j)).into_response(),
        None => crate::api_err(StatusCode::NOT_FOUND, "not_found", "no such fetch"),
    }
}

/// `POST /api/sources/fetch/{id}/cancel`: stops a running fetch; a cut-off file is removed.
pub async fn cancel(UrlPath(id): UrlPath<String>) -> Response {
    match job(&id) {
        Some(j) => {
            j.cancel.store(true, Ordering::Relaxed);
            Json(json!({ "ok": true })).into_response()
        }
        None => crate::api_err(StatusCode::NOT_FOUND, "not_found", "no such fetch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_does_not_fit_is_refused_before_it_starts() {
        assert_eq!(no_room(5 << 30, 4 << 30), None);
        let words = no_room(5 << 30, (4 << 30) + 1).unwrap();
        assert!(words.contains("5.0 GiB are free"), "{words}");
        // A listing that adds up to more than there can be.
        assert!(no_room(u64::MAX - 1, u64::MAX).is_some());
    }

    use crate::sources::pool::testing::install_global;
    use crate::sources::store::{conn, Protocol, Secret};

    async fn body(r: Response) -> (StatusCode, serde_json::Value) {
        let code = r.status();
        let b = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        (code, serde_json::from_slice(&b).unwrap_or_default())
    }

    async fn wait(id: &str) -> serde_json::Value {
        for _ in 0..200 {
            let (_, v) = body(status(UrlPath(id.to_string())).await).await;
            if v["state"] != "running" {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("the fetch did not end");
    }

    #[test]
    fn only_our_own_copies_are_released_and_only_when_their_upload_is_over() {
        use crate::transfers::State as T;
        let root = Path::new("/data/staging/sources");
        assert_eq!(
            staging_dir_of(root, Path::new("/data/staging/sources/f0a1b2/game.pkg")),
            Some(root.join("f0a1b2"))
        );
        assert_eq!(
            staging_dir_of(root, Path::new("/data/staging/sources/f0a1b2/dir/x/y.bin")),
            Some(root.join("f0a1b2"))
        );
        // The fetch folder itself, someone else's folder, a file elsewhere: never.
        assert_eq!(
            staging_dir_of(root, Path::new("/data/staging/sources/f0a1b2")),
            None
        );
        assert_eq!(
            staging_dir_of(root, Path::new("/data/staging/sources/mine/x.pkg")),
            None
        );
        assert_eq!(staging_dir_of(root, Path::new("/Users/me/x.pkg")), None);
        assert!(releases(Some(T::Done)));
        assert!(releases(Some(T::Cancelled)));
        assert!(releases(None));
        assert!(!releases(Some(T::Failed)));
        assert!(!releases(Some(T::Running)));
        assert!(!releases(Some(T::Queued)));
    }

    #[test]
    fn fetches_that_ended_long_ago_are_forgotten() {
        let job = |ended: Option<std::time::Duration>| {
            Arc::new(Job {
                view: Mutex::new(View {
                    id: String::new(),
                    src: String::new(),
                    dest: String::new(),
                    local_path: String::new(),
                    state: State::Running,
                    bytes_done: 0,
                    bytes_total: 0,
                    files_done: 0,
                    files_total: 0,
                    error: None,
                }),
                done: AtomicU64::new(0),
                cancel: AtomicBool::new(false),
                ended: Mutex::new(ended.and_then(|ago| std::time::Instant::now().checked_sub(ago))),
            })
        };
        let mut map = HashMap::new();
        map.insert("running".to_string(), job(None));
        map.insert(
            "recent".to_string(),
            job(Some(std::time::Duration::from_secs(5))),
        );
        map.insert(
            "old".to_string(),
            job(Some(std::time::Duration::from_secs(7200))),
        );
        prune(&mut map, KEEP_FINISHED);
        let mut left: Vec<_> = map.keys().cloned().collect();
        left.sort();
        assert_eq!(left, ["recent", "running"]);
    }

    #[test]
    fn the_sweep_removes_only_copies_older_than_a_day() {
        let root = crate::sources::test_dir("sweep");
        let old = root.join("fold");
        let new = root.join("fnew");
        std::fs::create_dir_all(old.join("sub")).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("sub/a.pkg"), b"x").unwrap();
        std::fs::write(new.join("b.pkg"), b"x").unwrap();
        std::fs::write(root.join("stray.part"), b"x").unwrap();
        let two_days = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        for p in [&old, &root.join("stray.part")] {
            std::fs::File::open(p)
                .unwrap()
                .set_modified(two_days)
                .unwrap();
        }
        let day = std::time::Duration::from_secs(24 * 3600);
        assert_eq!(sweep_staging(&root, day, &|_| false), 2);
        assert!(!old.exists() && !root.join("stray.part").exists());
        assert!(new.join("b.pkg").exists());
        assert_eq!(sweep_staging(&root.join("missing"), day, &|_| false), 0);
    }

    #[tokio::test]
    async fn a_folder_with_a_file_named_like_a_whole_path_is_not_copied() {
        let r = install_global(&[
            ("/fetch/odd/a.pkg", b"a"),
            ("/fetch/odd/C:\\Users\\Public\\x.bat", b"x"),
        ]);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let (_, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/odd"),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        let done = wait(v["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "failed", "{done}");
    }

    #[tokio::test]
    async fn a_folder_copy_that_fails_leaves_nothing_in_the_folder_it_was_given() {
        let r = install_global(&[
            ("/fetch/broken/a.pkg", b"a"),
            ("/fetch/broken/sub/b.bin", b"b"),
            ("/fetch/broken/z:\\x.bat", b"x"),
        ]);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let dest = crate::sources::test_dir("fetch-broken");
        std::fs::write(dest.join("mine.txt"), b"mine").unwrap();
        // Twice: what the first left would refuse the second as "already there".
        for _ in 0..2 {
            let (code, v) = body(
                start(Json(FetchBody {
                    path: format!("remote://{id}/fetch/broken"),
                    dest_dir: Some(dest.display().to_string()),
                }))
                .await,
            )
            .await;
            assert_eq!(code, StatusCode::OK, "{v}");
            let done = wait(v["id"].as_str().unwrap()).await;
            assert_eq!(done["state"], "failed", "{done}");
            assert!(done["files_done"].as_u64().unwrap() > 0, "{done}");
            assert!(!dest.join("broken").exists());
        }
        assert!(dest.join("mine.txt").exists());
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[tokio::test]
    async fn two_names_that_are_one_on_this_disk_are_refused_before_anything_is_copied() {
        let r = install_global(&[
            ("/fetch/case/sub/a.txt", b"small"),
            ("/fetch/case/sub/A.TXT", b"CAPITALS"),
            ("/fetch/case/b.bin", b"b"),
        ]);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let dest = crate::sources::test_dir("fetch-case");
        let (code, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/case"),
                dest_dir: Some(dest.display().to_string()),
            }))
            .await,
        )
        .await;
        if ignores_case(&dest) {
            // Most Mac and Windows disks: one of the two would have replaced the other.
            assert_eq!(code, StatusCode::CONFLICT, "{v}");
            assert_eq!(v["reason"], "name_clash");
            let said = v["error"].as_str().unwrap();
            assert!(
                said.contains("sub/a.txt") && said.contains("sub/A.TXT"),
                "{said}"
            );
            assert!(!dest.join("case").exists());
        } else {
            // A disk that tells them apart keeps both.
            assert_eq!(code, StatusCode::OK, "{v}");
            let done = wait(v["id"].as_str().unwrap()).await;
            assert_eq!(done["state"], "done", "{done}");
            assert_eq!(
                std::fs::read(dest.join("case/sub/a.txt")).unwrap(),
                b"small"
            );
            assert_eq!(
                std::fs::read(dest.join("case/sub/A.TXT")).unwrap(),
                b"CAPITALS"
            );
        }
    }

    #[tokio::test]
    async fn a_file_and_a_folder_come_over_whole() {
        let big: Vec<u8> = (0..(9u32 << 20)).map(|i| (i % 253) as u8).collect();
        let r = install_global(&[
            ("/fetch/one/game.pkg", big.as_slice()),
            ("/fetch/one/sub/b.bin", b"bee"),
        ]);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let dest = crate::sources::test_dir("fetch");
        let (code, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some(dest.display().to_string()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{v}");
        let done = wait(v["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["bytes_done"], big.len() as u64);
        assert_eq!(std::fs::read(dest.join("game.pkg")).unwrap(), big);

        let (_, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one"),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        let done = wait(v["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["files_total"], 2);
        let local = PathBuf::from(done["local_path"].as_str().unwrap());
        assert!(local.ends_with("one"));
        assert_eq!(std::fs::read(local.join("sub/b.bin")).unwrap(), b"bee");
        assert_eq!(std::fs::read(local.join("game.pkg")).unwrap(), big);

        // Already there: refused, nothing written over.
        let (code, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some(dest.display().to_string()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::CONFLICT, "{v}");
        // Not there, not a source, a relative folder.
        let (code, _) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/none.pkg"),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        let (code, _) = body(
            start(Json(FetchBody {
                path: "remote://gone-0000/a".into(),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        let (code, _) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some("relative/x".into()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(&dest);
    }
}
