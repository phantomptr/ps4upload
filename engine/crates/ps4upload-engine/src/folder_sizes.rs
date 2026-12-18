//! Folder sizes in Files: what a PS4 folder holds, shown in the Size column once it is known,
//! never measured behind the person's back.
//!
//! * `GET  /api/ps4/folder-sizes?addr=&dir=` → `{dir, self, children: {name: Entry}, queue}`: the
//!   known sizes of `dir` and of the folders directly in it
//! * `POST /api/ps4/folder-sizes/measure {addr, paths?, dir?}` → the queue: measure these
//!   folders, or every folder directly in `dir` ("Measure sizes here")
//! * `POST /api/ps4/folder-sizes/cancel {addr?}` → the queue: stop that PS4's (everyone's
//!   without `addr`)
//! * `GET  /api/ps4/folder-sizes/queue` → the queue
//!
//! `Entry` is `{bytes, files, measured_at_ms, source, partial}`: `source` is `measured` (asked for
//! here) or `space` (a "What takes space?" walk, disk_usage.rs, measured anyway). A measure walks
//! the folder with `fs.list`, as that walk does (walk.rs: links never followed, system folders
//! left out), one folder at a time for the whole engine, two lists in flight. `partial` says the
//! walk stopped early (too many folders, too long) or left folders out.
//!
//! Sizes are kept per PS4 and folder in `<data dir>/folder-sizes.json` (at most
//! [`MAX_PER_CONSOLE`] folders a PS4, the oldest dropped first), with the time each was measured,
//! so the app shows how old it is: a change made since (an upload, a delete) is not seen until
//! the folder is measured again. Not tried on a PS4 yet.
//!
//! "Keep folder sizes fresh" (`POST /api/ps4/folder-sizes/settings {keep_fresh}`, off by default,
//! `keep_fresh` in the queue): when nothing waits here and no upload runs on that PS4, known sizes
//! older than a day of the folders in a folder opened in Files in the last week are measured
//! again, each at most once a day.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::disk_usage::{skip_rule, DuDir};
use crate::path_policy::is_clean;
use crate::walk::{join, normalize, walk, Limits, Listing, Progress};
use crate::{api_err, missing_addr, need_addr, no_client, AppState};

pub const FILE: &str = "folder-sizes.json";
/// Folders kept per PS4; past it the oldest sizes go first.
pub const MAX_PER_CONSOLE: usize = 2000;
/// Folders waiting at most (a "Measure sizes here" in a big folder).
const MAX_QUEUE: usize = 500;
const LIMITS: Limits = Limits {
    workers: 2,
    max_dirs: 50_000,
    max_wall: Duration::from_secs(5 * 60),
    max_depth: 32,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub bytes: u64,
    pub files: u64,
    pub measured_at_ms: u64,
    /// `measured` or `space`.
    pub source: String,
    #[serde(default)]
    pub partial: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// PS4 host → folder → size.
    #[serde(default)]
    consoles: BTreeMap<String, BTreeMap<String, Entry>>,
    /// Measure known sizes again in the background ("Keep folder sizes fresh").
    #[serde(default)]
    keep_fresh: bool,
    /// PS4 host → the address it was opened at and the folders opened in Files, with when.
    #[serde(default)]
    opened: BTreeMap<String, Opened>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Opened {
    addr: String,
    dirs: BTreeMap<String, u64>,
}

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// Folders opened within this long are kept fresh.
const OPENED_WITHIN_MS: u64 = 7 * DAY_MS;
/// Opened folders remembered per PS4.
const MAX_OPENED: usize = 200;
/// How often the fresh sweep looks.
const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(String, String)>,
    running: Option<(String, String)>,
    last_error: Option<String>,
}

pub struct FolderSizes {
    file: Option<PathBuf>,
    stored: Mutex<Stored>,
    queue: Mutex<Queue>,
    /// Bumped whenever a known size changes: the app reloads when it moves.
    rev: AtomicU64,
    /// Stops the folder being measured now.
    stop: Arc<AtomicBool>,
    started: AtomicBool,
    wake: tokio::sync::Notify,
    /// When the fresh sweep last tried each (host, folder): at most once a day.
    tried: Mutex<std::collections::HashMap<(String, String), u64>>,
}

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

impl FolderSizes {
    pub fn new(file: Option<PathBuf>) -> FolderSizes {
        let stored = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<Stored>(&b).ok())
            .unwrap_or_default();
        FolderSizes {
            file,
            stored: Mutex::new(stored),
            queue: Mutex::default(),
            rev: AtomicU64::new(1),
            stop: Arc::new(AtomicBool::new(false)),
            started: AtomicBool::new(false),
            wake: tokio::sync::Notify::new(),
            tried: Mutex::default(),
        }
    }

    pub fn keep_fresh(&self) -> bool {
        self.store().keep_fresh
    }

    pub fn set_keep_fresh(&self, on: bool) {
        self.store().keep_fresh = on;
        self.save();
        self.wake.notify_one();
    }

    /// Notes that `dir` was opened in Files (kept for the fresh sweep). True when it was not noted
    /// in the last hour (the file is then worth writing).
    pub fn note_opened(&self, addr: &str, dir: &str, now: u64) -> bool {
        let mut s = self.store();
        let o = s.opened.entry(host_key(addr)).or_default();
        o.addr = addr.to_string();
        let dir = normalize(dir);
        let fresh = o
            .dirs
            .get(&dir)
            .is_some_and(|at| now.saturating_sub(*at) < 3_600_000);
        o.dirs.insert(dir, now);
        while o.dirs.len() > MAX_OPENED {
            let oldest = o
                .dirs
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => o.dirs.remove(&k),
                None => break,
            };
        }
        !fresh
    }

    /// The (address, folder) pairs the fresh sweep would measure again now: known sizes older
    /// than a day, directly in a folder opened in the last week, not tried in the last day.
    pub fn stale_opened(&self, now: u64) -> Vec<(String, String)> {
        let s = self.store();
        let tried = self.tried.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for (host, o) in &s.opened {
            let Some(m) = s.consoles.get(host) else {
                continue;
            };
            for (dir, at) in &o.dirs {
                if now.saturating_sub(*at) > OPENED_WITHIN_MS {
                    continue;
                }
                let prefix = if dir == "/" {
                    "/".to_string()
                } else {
                    format!("{dir}/")
                };
                for (p, e) in m
                    .range(prefix.clone()..)
                    .take_while(|(p, _)| p.starts_with(&prefix))
                {
                    let rest = &p[prefix.len()..];
                    if rest.is_empty() || rest.contains('/') {
                        continue;
                    }
                    let recent = tried
                        .get(&(host.clone(), p.clone()))
                        .is_some_and(|t| now.saturating_sub(*t) < DAY_MS);
                    if now.saturating_sub(e.measured_at_ms) > DAY_MS && !recent {
                        out.push((o.addr.clone(), p.clone()));
                    }
                }
            }
        }
        out
    }

    /// The sweep tried these now.
    fn mark_tried(&self, items: &[(String, String)], now: u64) {
        let mut t = self.tried.lock().unwrap_or_else(|e| e.into_inner());
        t.retain(|_, at| now.saturating_sub(*at) < DAY_MS);
        for (a, p) in items {
            t.insert((host_key(a), p.clone()), now);
        }
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Stored> {
        self.stored.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn q(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let bytes = serde_json::to_vec(&*self.store()).unwrap_or_default();
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = f.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, f)) {
            ps4upload_core::clog!(Warn, "files", "cannot save {}: {e}", f.display());
        }
    }

    /// Keeps a folder's size (and drops the oldest past [`MAX_PER_CONSOLE`]).
    pub fn put(&self, addr: &str, path: &str, e: Entry) {
        {
            let mut s = self.store();
            let m = s.consoles.entry(host_key(addr)).or_default();
            m.insert(normalize(path), e);
            while m.len() > MAX_PER_CONSOLE {
                let oldest = m
                    .iter()
                    .min_by_key(|(_, e)| e.measured_at_ms)
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => m.remove(&k),
                    None => break,
                };
            }
        }
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    /// The known sizes of `dir` and of the folders directly in it.
    pub fn known(&self, addr: &str, dir: &str) -> (Option<Entry>, BTreeMap<String, Entry>) {
        let dir = normalize(dir);
        let s = self.store();
        let Some(m) = s.consoles.get(&host_key(addr)) else {
            return (None, BTreeMap::new());
        };
        let prefix = if dir == "/" {
            "/".to_string()
        } else {
            format!("{dir}/")
        };
        let children = m
            .range(prefix.clone()..)
            .take_while(|(p, _)| p.starts_with(&prefix))
            .filter(|(p, _)| !p[prefix.len()..].is_empty() && !p[prefix.len()..].contains('/'))
            .map(|(p, e)| (p[prefix.len()..].to_string(), e.clone()))
            .collect();
        (m.get(&dir).cloned(), children)
    }

    /// Puts folders in line (each once). Returns how many were added.
    pub fn enqueue(&self, addr: &str, paths: &[String]) -> usize {
        let mut q = self.q();
        let mut added = 0;
        for p in paths {
            let item = (addr.to_string(), normalize(p));
            if q.running.as_ref() == Some(&item) || q.waiting.contains(&item) {
                continue;
            }
            if q.waiting.len() >= MAX_QUEUE {
                break;
            }
            q.waiting.push_back(item);
            added += 1;
        }
        drop(q);
        self.wake.notify_one();
        added
    }

    /// Takes this PS4's folders off the line (everyone's with None) and stops the one measured
    /// now when it is one of them.
    pub fn cancel(&self, addr: Option<&str>) {
        let mut q = self.q();
        let mine = |a: &str| addr.is_none_or(|x| host_key(x) == host_key(a));
        q.waiting.retain(|(a, _)| !mine(a));
        if q.running.as_ref().is_some_and(|(a, _)| mine(a)) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn queue_json(&self) -> Value {
        let q = self.q();
        json!({
            "rev": self.rev.load(Ordering::Relaxed),
            "running": q.running.as_ref().map(|(a, p)| json!({ "addr": a, "path": p })),
            "queued": q.waiting.iter().map(|(a, p)| json!({ "addr": a, "path": p })).collect::<Vec<_>>(),
            "last_error": q.last_error,
            "keep_fresh": self.keep_fresh(),
        })
    }

    /// Starts the worker (once): one folder at a time.
    pub fn start(self: &Arc<Self>, st: AppState) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut q = me.q();
                    let n = q.waiting.pop_front();
                    q.running = n.clone();
                    n
                };
                let Some((addr, path)) = next else {
                    // Nothing asked for: with "keep fresh" on, sizes gone stale where nothing runs.
                    if me.keep_fresh() {
                        let now = crate::logs::now_ms();
                        let stale: Vec<(String, String)> = me
                            .stale_opened(now)
                            .into_iter()
                            .filter(|(a, _)| !st.transfers.busy_on(a))
                            .take(MAX_QUEUE / 10)
                            .collect();
                        if !stale.is_empty() {
                            me.mark_tried(&stale, now);
                            let mut q = me.q();
                            for (a, p) in stale {
                                q.waiting.push_back((a, p));
                            }
                            continue;
                        }
                    }
                    let _ = tokio::time::timeout(SWEEP_EVERY, me.wake.notified()).await;
                    continue;
                };
                me.stop.store(false, Ordering::Relaxed);
                let r = match st.client.clone() {
                    Some(c) => measure(c, &addr, &path, &me.stop).await,
                    None => {
                        Err("the engine has no data folder, so it cannot reach the helper".into())
                    }
                };
                match r {
                    Ok(Some(e)) => {
                        me.put(&addr, &path, e);
                        me.save();
                        me.q().last_error = None;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        ps4upload_core::clog!(Warn, "files", "folder size {path} on {addr}: {e}");
                        me.q().last_error = Some(format!("{path}: {e}"));
                    }
                }
                me.q().running = None;
            }
        });
    }

    /// Keeps the sizes a "What takes space?" walk found: its folder and the ones directly in it.
    pub fn from_space_walk(&self, addr: &str, root: &str, tree: &DuDir, partial: bool, at_ms: u64) {
        let entry = |d: &DuDir| Entry {
            bytes: d.bytes,
            files: d.files,
            measured_at_ms: at_ms,
            source: "space".into(),
            partial: partial || d.skipped > 0,
        };
        self.put(addr, root, entry(tree));
        for c in &tree.children {
            self.put(addr, &join(&normalize(root), &c.name), entry(c));
        }
        self.save();
    }
}

/// The one store, for the engine (its file in `data_dir`, set by the first caller).
pub fn global(data_dir: Option<&Path>) -> Arc<FolderSizes> {
    static G: OnceLock<Arc<FolderSizes>> = OnceLock::new();
    G.get_or_init(|| Arc::new(FolderSizes::new(data_dir.map(|d| d.join(FILE)))))
        .clone()
}

/// What a folder holds, by walking it. None when it was stopped.
async fn measure(
    c: Arc<ps4upload_ava1::Client>,
    addr: &str,
    path: &str,
    stop: &AtomicBool,
) -> Result<Option<Entry>, String> {
    let progress = Progress::default();
    let mut left_out = false;
    let r = walk(
        c,
        addr,
        path,
        &LIMITS,
        skip_rule,
        &progress,
        || stop.load(Ordering::Relaxed),
        |f| {
            if matches!(f.listing, Listing::Skipped(_)) {
                left_out = true;
            }
        },
    )
    .await
    .map_err(|e| ps4upload_ava1::classify(&e).message)?;
    if r == Some("cancelled") {
        return Ok(None);
    }
    Ok(Some(Entry {
        bytes: progress.bytes.load(Ordering::Relaxed),
        files: progress.files.load(Ordering::Relaxed),
        measured_at_ms: crate::logs::now_ms(),
        source: "measured".into(),
        partial: r.is_some() || left_out,
    }))
}

// ─── Routes ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct KnownQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    #[serde(default)]
    dir: String,
}

/// `GET /api/ps4/folder-sizes?addr=&dir=`
pub async fn known(State(st): State<AppState>, Query(q): Query<KnownQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let fs = global(st.data_dir.as_deref());
    let dir = normalize(if q.dir.is_empty() { "/" } else { &q.dir });
    if fs.keep_fresh() {
        if fs.note_opened(&addr, &dir, crate::logs::now_ms()) {
            fs.save();
        }
        fs.start(st.clone());
    }
    let (me, children) = fs.known(&addr, &dir);
    Json(json!({ "dir": dir, "self": me, "children": children, "queue": fs.queue_json() }))
        .into_response()
}

#[derive(Deserialize)]
pub struct MeasureBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    dir: Option<String>,
}

/// `POST /api/ps4/folder-sizes/measure {addr, paths?, dir?}`
pub async fn measure_route(State(st): State<AppState>, Json(b): Json<MeasureBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let mut paths: Vec<String> = b.paths.iter().map(|p| normalize(p)).collect();
    if let Some(dir) = b.dir.as_deref().map(normalize) {
        let entries = match crate::walk::list_all(&c, &addr, &dir).await {
            Ok(e) => e,
            Err(e) => {
                let f = ps4upload_ava1::classify(&e);
                return api_err(StatusCode::BAD_GATEWAY, f.reason, f.message);
            }
        };
        paths.extend(
            entries
                .iter()
                .filter(|e| e.is_dir())
                .map(|e| join(&dir, &e.name)),
        );
    }
    paths.retain(|p| is_clean(p) && skip_rule(p).is_none());
    if paths.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "no folder to measure (system folders are not sized)",
        );
    }
    let fs = global(st.data_dir.as_deref());
    fs.start(st.clone());
    fs.enqueue(&addr, &paths);
    Json(fs.queue_json()).into_response()
}

#[derive(Deserialize, Default)]
pub struct CancelBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/folder-sizes/cancel {addr?}`
pub async fn cancel(State(st): State<AppState>, Json(b): Json<CancelBody>) -> Response {
    let fs = global(st.data_dir.as_deref());
    fs.cancel(crate::given_addr(b.addr).as_deref());
    Json(fs.queue_json()).into_response()
}

/// `GET /api/ps4/folder-sizes/queue`
pub async fn queue(State(st): State<AppState>) -> Response {
    Json(global(st.data_dir.as_deref()).queue_json()).into_response()
}

#[derive(Deserialize)]
pub struct SettingsBody {
    keep_fresh: bool,
}

/// `POST /api/ps4/folder-sizes/settings {keep_fresh}` → the queue (with `keep_fresh`): measure the
/// sizes Files knows again in the background, at most once a day, only in folders opened there
/// and only while no upload runs on that PS4. Off by default.
pub async fn settings(State(st): State<AppState>, Json(b): Json<SettingsBody>) -> Response {
    let fs = global(st.data_dir.as_deref());
    fs.set_keep_fresh(b.keep_fresh);
    if b.keep_fresh {
        fs.start(st.clone());
    }
    Json(fs.queue_json()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(bytes: u64, at: u64) -> Entry {
        Entry {
            bytes,
            files: 1,
            measured_at_ms: at,
            source: "measured".into(),
            partial: false,
        }
    }

    #[test]
    fn known_sizes_are_the_folder_and_its_direct_children() {
        let f = FolderSizes::new(None);
        f.put("192.0.2.1:9130", "/user/app", e(100, 1));
        f.put("192.0.2.1", "/user/app/CUSA00001", e(60, 2));
        f.put("192.0.2.1", "/user/app/CUSA00001/sce_sys", e(1, 3));
        f.put("192.0.2.1", "/user/apps", e(7, 4));
        let (me, kids) = f.known("192.0.2.1", "/user/app/");
        assert_eq!(me.map(|m| m.bytes), Some(100));
        assert_eq!(kids.keys().collect::<Vec<_>>(), vec!["CUSA00001"]);
        // Another PS4 knows nothing.
        assert!(f.known("192.0.2.2", "/user/app").1.is_empty());
        let (_, top) = f.known("192.0.2.1", "/");
        assert!(top.is_empty(), "{top:?}");
    }

    #[test]
    fn the_oldest_size_goes_first_past_the_cap() {
        let f = FolderSizes::new(None);
        for i in 0..(MAX_PER_CONSOLE as u64 + 3) {
            f.put("ps4", &format!("/data/d{i}"), e(i, 100 + i));
        }
        let s = f.store();
        let m = s.consoles.get("ps4").unwrap();
        assert_eq!(m.len(), MAX_PER_CONSOLE);
        assert!(!m.contains_key("/data/d0") && m.contains_key("/data/d3"));
    }

    #[test]
    fn the_queue_takes_each_folder_once_and_cancel_clears_a_ps4() {
        let f = FolderSizes::new(None);
        let r0 = f.queue_json()["rev"].as_u64().unwrap();
        assert_eq!(f.enqueue("a", &["/x".into(), "/x/".into(), "/y".into()]), 2);
        assert_eq!(f.enqueue("b", &["/x".into()]), 1);
        assert_eq!(f.queue_json()["queued"].as_array().unwrap().len(), 3);
        f.cancel(Some("a"));
        let q = f.queue_json();
        assert_eq!(q["queued"].as_array().unwrap().len(), 1);
        assert_eq!(q["queued"][0]["addr"], "b");
        f.put("b", "/x", e(1, 1));
        assert!(f.queue_json()["rev"].as_u64().unwrap() > r0);
    }

    #[test]
    fn keep_fresh_measures_old_sizes_in_opened_folders_once_a_day() {
        let f = FolderSizes::new(None);
        let now = 100 * DAY_MS;
        f.put("ps4", "/data/games/Old", e(1, now - 2 * DAY_MS));
        f.put("ps4", "/data/games/New", e(1, now - DAY_MS / 2));
        f.put("ps4", "/data/games/Old/inner", e(1, now - 5 * DAY_MS));
        f.put("ps4", "/data/elsewhere/Old", e(1, now - 3 * DAY_MS));
        // Nothing opened: nothing to do.
        assert!(f.stale_opened(now).is_empty());
        f.note_opened("ps4:9130", "/data/games", now - DAY_MS);
        let stale = f.stale_opened(now);
        assert_eq!(
            stale,
            vec![("ps4:9130".to_string(), "/data/games/Old".to_string())]
        );
        f.mark_tried(&stale, now);
        assert!(f.stale_opened(now + 1000).is_empty(), "once a day");
        // A day on, it is due again (and the newer one has gone stale too).
        assert_eq!(f.stale_opened(now + DAY_MS + 1).len(), 2);
        // Opened more than a week ago: left alone.
        let g = FolderSizes::new(None);
        g.put("ps4", "/data/games/Old", e(1, now - 2 * DAY_MS));
        g.note_opened("ps4", "/data/games", now - 8 * DAY_MS);
        assert!(g.stale_opened(now).is_empty());
    }

    #[test]
    fn a_space_walk_leaves_its_sizes() {
        let tree = crate::disk_usage::test_tree(vec![
            (0, None, "data", Listing::Listed(&[])),
            (1, Some(0), "games", Listing::Listed(&[])),
        ]);
        let f = FolderSizes::new(None);
        f.from_space_walk("ps4", "/data", &tree, false, 9);
        let (me, kids) = f.known("ps4", "/data");
        assert_eq!(me.unwrap().source, "space");
        assert!(kids.contains_key("games"));
    }
}
