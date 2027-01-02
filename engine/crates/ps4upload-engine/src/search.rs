//! Search: files and folders on a PS4 found by name under one folder. The engine walks the
//! folder with the helper's `fs.list` (nothing new on the PS4), as a job the app follows and can
//! stop. A search ends at a result cap, a depth, a time limit and a count of names looked at, so
//! a whole drive never holds the helper for long. The PS4's system folders are not walked.
//!
//! `POST /api/ps4/search {addr, path, pattern, kind?, max_results?, max_depth?, max_seconds?}`
//! starts one: `{id}`. `GET /api/ps4/search/{id}` is how it stands, with its results so far.
//! `POST /api/ps4/search/{id}/cancel` stops it (its results so far stay).

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{classify, client as c, gen};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, kind_name, missing_addr, need_addr, no_client, AppState};

/// Results kept by default, and at most.
pub const DEFAULT_RESULTS: usize = 500;
pub const MAX_RESULTS: usize = 2000;
/// Folders below the starting one walked by default, and at most.
pub const DEFAULT_DEPTH: u32 = 10;
pub const MAX_DEPTH: u32 = 24;
/// How long a search may run by default, and at most.
pub const DEFAULT_SECONDS: u64 = 60;
pub const MAX_SECONDS: u64 = 300;
/// Names looked at before a search stops, whatever else it was asked.
pub const MAX_SCANNED: u64 = 200_000;
/// Entries asked for per `fs.list` call.
const PAGE: u16 = 500;
/// Searches kept for their results (the oldest finished ones go first).
const KEPT: usize = 16;

/// The PS4's own folders: never walked (a search started in one still lists that one).
pub const SKIPPED: &[&str] = &[
    "/dev",
    "/proc",
    "/sys",
    "/system",
    "/system_ex",
    "/system_data",
    "/system_tmp",
    "/preinst",
    "/preinst2",
    "/update",
    "/mnt/sandbox",
    "/mnt/proc",
    // The helper's own data folder.
    "/data/ps4upload",
];

/// Whether `path` (a folder below the starting one) is left out of a walk.
pub fn system_folder(path: &str) -> bool {
    SKIPPED.contains(&path)
}

/// What a name is matched against: with `*` or `?` the whole name (a pattern), else any part of
/// it. Letters match whatever their case.
#[derive(Clone, Debug)]
pub struct Matcher {
    pattern: Vec<char>,
    glob: bool,
}

impl Matcher {
    pub fn new(pattern: &str) -> Matcher {
        let p = pattern.trim().to_lowercase();
        Matcher {
            glob: p.contains(['*', '?']),
            pattern: p.chars().collect(),
        }
    }

    pub fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = name.to_lowercase().chars().collect();
        if self.glob {
            glob(&self.pattern, &name)
        } else {
            self.pattern.is_empty()
                || name
                    .windows(self.pattern.len())
                    .any(|w| w == self.pattern.as_slice())
        }
    }
}

/// `*` any run of characters, `?` one character (iterative, with one backtrack point).
fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, si));
            pi += 1;
        } else if let Some((sp, ss)) = star {
            pi = sp + 1;
            si = ss + 1;
            star = Some((sp, ss + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&ch| ch == '*')
}

/// Which entries count as results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Any,
    Files,
    Folders,
}

/// How far a search goes.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub results: usize,
    pub depth: u32,
    pub time: Duration,
    pub scanned: u64,
}

/// One result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    pub mtime: u64,
}

/// How a search stands. `stopped_by`: why it ended early (`results`, `depth`, `time`,
/// `scanned`), or None when it looked everywhere it could.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub state: &'static str,
    pub hits: Vec<Hit>,
    pub scanned: u64,
    pub folders: u64,
    /// Folders the PS4 would not list (no permission, gone meanwhile): left out, the walk goes on.
    pub unreadable: u64,
    pub current: String,
    pub stopped_by: Option<&'static str>,
    /// When the search failed: the reason token and the message.
    pub error: Option<(&'static str, String)>,
}

/// One `fs.list` page: the entries (name, kind, size, mtime) and whether more follow.
pub type Page = (Vec<(String, u8, u64, u64)>, bool);

/// A failed listing: whether it ends the search (the helper is gone) or only skips the folder
/// (the PS4 refused it), with the reason token and message.
#[derive(Debug)]
pub struct ListError {
    pub fatal: bool,
    pub reason: &'static str,
    pub message: String,
}

impl ListError {
    fn from_ava1(e: &ava1::Ava1Error) -> ListError {
        let f = classify(e);
        ListError {
            fatal: f.reason != c::REFUSED,
            reason: f.reason,
            message: f.message,
        }
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Walks `root` breadth-first with `list` (path, offset → one page), writing into `progress` as
/// it goes, until it has looked everywhere, a limit is reached or `cancel` is set. Pure but for
/// `list`: the tests give it a folder tree in memory.
pub async fn walk<L, F>(
    root: &str,
    matcher: &Matcher,
    want: Want,
    limits: Limits,
    cancel: &AtomicBool,
    progress: &Mutex<Progress>,
    mut list: L,
) where
    L: FnMut(String, u32) -> F,
    F: Future<Output = Result<Page, ListError>>,
{
    let started = Instant::now();
    let set = |f: &mut dyn FnMut(&mut Progress)| {
        f(&mut progress.lock().unwrap_or_else(|e| e.into_inner()))
    };
    let mut queue: VecDeque<(String, u32)> = VecDeque::from([(root.to_string(), 0)]);
    let mut depth_cut = false;
    let end = |state: &'static str, by: Option<&'static str>| {
        set(&mut |p| {
            p.state = state;
            p.stopped_by = by;
            p.current.clear();
        })
    };
    while let Some((dir, depth)) = queue.pop_front() {
        set(&mut |p| p.current = dir.clone());
        let mut offset = 0u32;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return end("cancelled", None);
            }
            if started.elapsed() >= limits.time {
                return end("done", Some("time"));
            }
            let (entries, more) = match list(dir.clone(), offset).await {
                Ok(page) => page,
                Err(e) if e.fatal || dir == root => {
                    return set(&mut |p| {
                        p.state = "failed";
                        p.current.clear();
                        p.error = Some((e.reason, e.message.clone()));
                    });
                }
                Err(_) => {
                    set(&mut |p| p.unreadable += 1);
                    break;
                }
            };
            offset += entries.len() as u32;
            let mut stop = None;
            set(&mut |p| {
                if offset == entries.len() as u32 {
                    p.folders += 1;
                }
                for (name, kind, size, mtime) in &entries {
                    if name == "." || name == ".." {
                        continue;
                    }
                    p.scanned += 1;
                    let path = join(&dir, name);
                    let is_dir = *kind == gen::ENTRY_DIR;
                    let wanted = match want {
                        Want::Any => true,
                        Want::Files => !is_dir,
                        Want::Folders => is_dir,
                    };
                    if wanted && matcher.matches(name) {
                        p.hits.push(Hit {
                            path: path.clone(),
                            name: name.clone(),
                            kind: kind_name(*kind),
                            size: *size,
                            mtime: *mtime,
                        });
                        if p.hits.len() >= limits.results {
                            stop = Some("results");
                            return;
                        }
                    }
                    if p.scanned >= limits.scanned {
                        stop = Some("scanned");
                        return;
                    }
                    if is_dir && !system_folder(&path) {
                        if depth < limits.depth {
                            queue.push_back((path, depth + 1));
                        } else {
                            depth_cut = true;
                        }
                    }
                }
            });
            if let Some(by) = stop {
                return end("done", Some(by));
            }
            if !more || entries.is_empty() {
                break;
            }
        }
    }
    end("done", depth_cut.then_some("depth"))
}

/// One search the engine runs or ran.
pub struct Search {
    pub addr: String,
    pub path: String,
    pub pattern: String,
    pub cancel: AtomicBool,
    pub progress: Mutex<Progress>,
    pub started: Instant,
}

impl Search {
    fn json(&self, id: &str) -> Value {
        let p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        let hits: Vec<Value> = p
            .hits
            .iter()
            .map(|h| {
                json!({
                    "path": h.path,
                    "name": h.name,
                    "kind": h.kind,
                    "size": h.size,
                    "mtime": crate::real_time(Some(h.mtime)).unwrap_or(0),
                })
            })
            .collect();
        json!({
            "id": id,
            "addr": self.addr,
            "path": self.path,
            "pattern": self.pattern,
            "state": p.state,
            "hits": hits,
            "scanned": p.scanned,
            "folders": p.folders,
            "unreadable": p.unreadable,
            "current": p.current,
            "stopped_by": p.stopped_by,
            "error": p.error.as_ref().map(|e| e.1.clone()),
            "reason": p.error.as_ref().map(|e| e.0),
            "elapsed_ms": self.started.elapsed().as_millis() as u64,
        })
    }

    fn running(&self) -> bool {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            == "running"
    }
}

type Registry = Mutex<(Vec<String>, HashMap<String, Arc<Search>>)>;

/// The searches this engine keeps, oldest first.
fn registry() -> &'static Registry {
    static R: OnceLock<Registry> = OnceLock::new();
    R.get_or_init(Mutex::default)
}

fn keep(id: String, s: Arc<Search>) {
    keep_in(registry(), id, s)
}

fn keep_in(reg: &Registry, id: String, s: Arc<Search>) {
    let mut r = reg.lock().unwrap_or_else(|e| e.into_inner());
    while r.0.len() >= KEPT {
        // The oldest finished one goes; with every one still running, the oldest.
        let at =
            r.0.iter()
                .position(|k| r.1.get(k).is_none_or(|s| !s.running()))
                .unwrap_or(0);
        let old = r.0.remove(at);
        if let Some(s) = r.1.remove(&old) {
            s.cancel.store(true, Ordering::SeqCst);
        }
    }
    r.0.push(id.clone());
    r.1.insert(id, s);
}

fn find(id: &str) -> Option<Arc<Search>> {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .1
        .get(id)
        .cloned()
}

fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(1);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    format!("s{t:x}-{}", N.fetch_add(1, Ordering::SeqCst))
}

#[derive(Deserialize)]
pub struct SearchBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    pattern: Option<String>,
    kind: Option<String>,
    max_results: Option<usize>,
    max_depth: Option<u32>,
    max_seconds: Option<u64>,
}

fn bad(msg: &str) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", msg)
}

/// `POST /api/ps4/search {addr, path, pattern, kind?: "any"|"file"|"dir", max_results?,
/// max_depth?, max_seconds?}` → `{id}`: the walk runs on in the engine. The starting folder is
/// listed first, so a wrong folder or a helper that does not answer is the answer here.
pub async fn start(State(st): State<AppState>, Json(b): Json<SearchBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| p.starts_with('/') && !p.contains('\0'))
    else {
        return bad("path must be absolute");
    };
    let path = if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path
    };
    let pattern = b.pattern.unwrap_or_default().trim().to_string();
    if pattern.is_empty() || pattern.chars().all(|ch| ch == '*') {
        return bad("type part of a name to look for");
    }
    if pattern.contains('/') || pattern.chars().count() > 255 {
        return bad("a name has no / and is at most 255 characters");
    }
    let want = match b.kind.as_deref().unwrap_or("any") {
        "any" | "" => Want::Any,
        "file" => Want::Files,
        "dir" => Want::Folders,
        _ => return bad("kind is any, file or dir"),
    };
    let limits = Limits {
        results: b
            .max_results
            .unwrap_or(DEFAULT_RESULTS)
            .clamp(1, MAX_RESULTS),
        depth: b.max_depth.unwrap_or(DEFAULT_DEPTH).min(MAX_DEPTH),
        time: Duration::from_secs(
            b.max_seconds
                .unwrap_or(DEFAULT_SECONDS)
                .clamp(1, MAX_SECONDS),
        ),
        scanned: MAX_SCANNED,
    };
    let Some(client) = st.client.clone() else {
        return no_client();
    };
    // The starting folder answers before the search is a job.
    if let Err(e) = client.fs_list(&addr, &path, 0, 1).await {
        return ava1_err(&e);
    }
    let id = new_id();
    let search = Arc::new(Search {
        addr: addr.clone(),
        path: path.clone(),
        pattern: pattern.clone(),
        cancel: AtomicBool::new(false),
        progress: Mutex::new(Progress {
            state: "running",
            ..Progress::default()
        }),
        started: Instant::now(),
    });
    keep(id.clone(), search.clone());
    ps4upload_core::clog!(Info, "search", "{id}: {pattern:?} under {path}");
    let log_id = id.clone();
    tokio::spawn(async move {
        let matcher = Matcher::new(&pattern);
        let list = |dir: String, offset: u32| {
            let (client, addr) = (client.clone(), addr.clone());
            async move {
                client
                    .fs_list(&addr, &dir, offset, PAGE)
                    .await
                    .map(|r| {
                        let entries = r
                            .entries
                            .into_iter()
                            .map(|e| (e.name, e.kind, e.size, e.mtime.unwrap_or(0)))
                            .collect();
                        (entries, r.more != 0)
                    })
                    .map_err(|e| ListError::from_ava1(&e))
            }
        };
        walk(
            &path,
            &matcher,
            want,
            limits,
            &search.cancel,
            &search.progress,
            list,
        )
        .await;
        let p = search.progress.lock().unwrap_or_else(|e| e.into_inner());
        ps4upload_core::clog!(
            Info,
            "search",
            "{log_id}: {} ({} found, {} looked at)",
            p.state,
            p.hits.len(),
            p.scanned
        );
    });
    Json(json!({ "id": id })).into_response()
}

fn unknown() -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        "no such search (the engine keeps the last 16)",
    )
}

/// `GET /api/ps4/search/{id}` → `{id, addr, path, pattern, state: "running"|"done"|"cancelled"|
/// "failed", hits: [{path, name, kind, size, mtime}], scanned, folders, unreadable, current,
/// stopped_by: null|"results"|"depth"|"time"|"scanned", error, reason, elapsed_ms}`.
pub async fn status(UrlPath(id): UrlPath<String>) -> Response {
    match find(&id) {
        Some(s) => Json(s.json(&id)).into_response(),
        None => unknown(),
    }
}

/// `POST /api/ps4/search/{id}/cancel` → `{ok:true}`: the walk stops at its next step.
pub async fn cancel(UrlPath(id): UrlPath<String>) -> Response {
    match find(&id) {
        Some(s) => {
            s.cancel.store(true, Ordering::SeqCst);
            Json(json!({ "ok": true })).into_response()
        }
        None => unknown(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder tree in memory: path → entries (name, kind).
    fn tree() -> HashMap<String, Vec<(String, u8)>> {
        let d = gen::ENTRY_DIR;
        let f = gen::ENTRY_FILE;
        let mut t = HashMap::new();
        let mut put = |p: &str, e: &[(&str, u8)]| {
            t.insert(
                p.to_string(),
                e.iter().map(|(n, k)| (n.to_string(), *k)).collect(),
            );
        };
        put("/", &[("data", d), ("system", d), ("mnt", d)]);
        put("/system", &[("secret.pkg", f)]);
        put("/mnt", &[("usb0", d), ("sandbox", d)]);
        put("/mnt/sandbox", &[("hidden.pkg", f)]);
        put("/mnt/usb0", &[("Game.PKG", f), ("notes.txt", f)]);
        put(
            "/data",
            &[("pkg", d), ("ps4upload", d), ("locked", d), ("a.pkg", f)],
        );
        put("/data/ps4upload", &[("helper.pkg", f)]);
        put("/data/pkg", &[("b.pkg", f), ("deep", d)]);
        put("/data/pkg/deep", &[("c.pkg", f), ("deeper", d)]);
        put("/data/pkg/deep/deeper", &[("d.pkg", f)]);
        t
    }

    fn lister(
        t: HashMap<String, Vec<(String, u8)>>,
        page: usize,
    ) -> impl FnMut(String, u32) -> std::future::Ready<Result<Page, ListError>> {
        move |dir: String, offset: u32| {
            let r = match t.get(&dir) {
                Some(all) => {
                    let rest: Vec<_> = all
                        .iter()
                        .skip(offset as usize)
                        .take(page)
                        .map(|(n, k)| (n.clone(), *k, 7, 1))
                        .collect();
                    let more = offset as usize + rest.len() < all.len();
                    Ok((rest, more))
                }
                None => Err(ListError {
                    fatal: false,
                    reason: "refused",
                    message: "fs_list_dir_opendir_errno_13".into(),
                }),
            };
            std::future::ready(r)
        }
    }

    fn limits() -> Limits {
        Limits {
            results: 100,
            depth: 10,
            time: Duration::from_secs(30),
            scanned: 1000,
        }
    }

    async fn run(root: &str, pat: &str, want: Want, l: Limits) -> Progress {
        let p = Mutex::new(Progress {
            state: "running",
            ..Progress::default()
        });
        let cancel = AtomicBool::new(false);
        walk(
            root,
            &Matcher::new(pat),
            want,
            l,
            &cancel,
            &p,
            lister(tree(), 2),
        )
        .await;
        p.into_inner().unwrap()
    }

    fn paths(p: &Progress) -> Vec<&str> {
        let mut v: Vec<&str> = p.hits.iter().map(|h| h.path.as_str()).collect();
        v.sort();
        v
    }

    #[test]
    fn names_match_by_part_or_by_pattern() {
        assert!(Matcher::new("game").matches("My Game.pkg"));
        assert!(Matcher::new("GAME").matches("my game.pkg"));
        assert!(!Matcher::new("games").matches("game.pkg"));
        assert!(Matcher::new("*.pkg").matches("Game.PKG"));
        assert!(!Matcher::new("*.pkg").matches("game.pkg.part"));
        assert!(Matcher::new("cusa?????").matches("CUSA07211"));
        assert!(!Matcher::new("cusa?????").matches("CUSA0721"));
        assert!(Matcher::new("a*b*c").matches("aXXbYYc"));
        assert!(!Matcher::new("a*b*c").matches("aXXbYY"));
        assert!(Matcher::new("*").matches(""));
    }

    #[tokio::test]
    async fn walks_every_folder_but_the_system_ones() {
        let p = run("/", "*.pkg", Want::Any, limits()).await;
        assert_eq!(p.state, "done");
        assert_eq!(
            paths(&p),
            [
                "/data/a.pkg",
                "/data/pkg/b.pkg",
                "/data/pkg/deep/c.pkg",
                "/data/pkg/deep/deeper/d.pkg",
                "/mnt/usb0/Game.PKG",
            ]
        );
        // /data/locked is not in the tree: the PS4 refused it, the walk went on.
        assert_eq!(p.unreadable, 1);
        assert_eq!(p.stopped_by, None);
        assert!(p.current.is_empty());
    }

    #[tokio::test]
    async fn a_system_folder_asked_for_is_searched() {
        let p = run("/system", "secret", Want::Any, limits()).await;
        assert_eq!(paths(&p), ["/system/secret.pkg"]);
    }

    #[tokio::test]
    async fn files_or_folders_only() {
        let p = run("/data", "deep", Want::Folders, limits()).await;
        assert_eq!(paths(&p), ["/data/pkg/deep", "/data/pkg/deep/deeper"]);
        let p = run("/data", "deep", Want::Files, limits()).await;
        assert!(p.hits.is_empty());
    }

    #[tokio::test]
    async fn stops_at_the_result_cap() {
        let p = run(
            "/",
            "*.pkg",
            Want::Any,
            Limits {
                results: 2,
                ..limits()
            },
        )
        .await;
        assert_eq!(p.hits.len(), 2);
        assert_eq!(p.stopped_by, Some("results"));
        assert_eq!(p.state, "done");
    }

    #[tokio::test]
    async fn stops_at_the_depth() {
        let p = run(
            "/data",
            "*.pkg",
            Want::Any,
            Limits {
                depth: 1,
                ..limits()
            },
        )
        .await;
        assert_eq!(paths(&p), ["/data/a.pkg", "/data/pkg/b.pkg"]);
        assert_eq!(p.stopped_by, Some("depth"));
    }

    #[tokio::test]
    async fn stops_at_the_time_limit_and_the_scan_cap() {
        let p = run(
            "/",
            "*.pkg",
            Want::Any,
            Limits {
                time: Duration::ZERO,
                ..limits()
            },
        )
        .await;
        assert_eq!(p.stopped_by, Some("time"));
        assert!(p.hits.is_empty());

        let p = run(
            "/",
            "*.pkg",
            Want::Any,
            Limits {
                scanned: 3,
                ..limits()
            },
        )
        .await;
        assert_eq!(p.stopped_by, Some("scanned"));
        assert_eq!(p.scanned, 3);
    }

    #[tokio::test]
    async fn a_cancel_stops_it() {
        let p = Mutex::new(Progress::default());
        let cancel = AtomicBool::new(true);
        walk(
            "/",
            &Matcher::new("pkg"),
            Want::Any,
            limits(),
            &cancel,
            &p,
            lister(tree(), 2),
        )
        .await;
        let p = p.into_inner().unwrap();
        assert_eq!(p.state, "cancelled");
        assert!(p.hits.is_empty());
    }

    #[tokio::test]
    async fn the_helper_going_away_fails_it() {
        let p = Mutex::new(Progress::default());
        let cancel = AtomicBool::new(false);
        walk(
            "/data",
            &Matcher::new("pkg"),
            Want::Any,
            limits(),
            &cancel,
            &p,
            |_d: String, _o: u32| {
                std::future::ready(Err(ListError {
                    fatal: true,
                    reason: "helper_not_running",
                    message: "gone".into(),
                }))
            },
        )
        .await;
        let p = p.into_inner().unwrap();
        assert_eq!(p.state, "failed");
        assert_eq!(p.error.as_ref().map(|e| e.0), Some("helper_not_running"));
    }

    #[test]
    fn the_registry_keeps_the_newest() {
        let mk = || {
            Arc::new(Search {
                addr: "a".into(),
                path: "/".into(),
                pattern: "x".into(),
                cancel: AtomicBool::new(false),
                progress: Mutex::new(Progress {
                    state: "done",
                    ..Progress::default()
                }),
                started: Instant::now(),
            })
        };
        let reg = Registry::default();
        let first = new_id();
        keep_in(&reg, first.clone(), mk());
        for _ in 0..KEPT {
            keep_in(&reg, new_id(), mk());
        }
        let r = reg.lock().unwrap();
        assert!(!r.1.contains_key(&first));
        assert_eq!(r.0.len(), KEPT);
        assert_eq!(r.1.len(), KEPT);
    }
}
