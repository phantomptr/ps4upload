//! Cleanup: leftovers in the PS4's data folder the user can safely remove.
//!
//! * `POST /api/ps4/cleanup/scan` `{addr}` → the scan's status (with its `id`)
//! * `GET  /api/ps4/cleanup/scan/{id}` → `{id, path, state, ..., items?, total_bytes?}`
//! * `POST /api/ps4/cleanup/scan/{id}/cancel` → the status
//! * `POST /api/ps4/cleanup/delete` `{addr, paths}` → `{jobs:[{path, job}], refused:[{path,
//!   reason}]}`
//!
//! The scan walks `/data` (scan_jobs.rs: one walk per PS4) and lists three kinds of leftovers:
//!
//! * `package`: a `.pkg` file. Installing one from the PS4 (or an upload) leaves it in `/data`;
//!   the PS4's installer copies the game, so the file is not needed once it is installed.
//! * `partial`: an upload that never finished: the `<name>.ava-part` file or folder the upload
//!   writes into until the last byte is in (the `ava1` crate's receiver, and the helper's own),
//!   not written to for ten minutes: a newer one may be going on from another computer.
//! * `empty_folder`: a folder with nothing in it. `/data/pkg` and GoldHEN's folders stay, even
//!   empty: they are where things are put.
//!
//! Each one says which game it belongs to (`title_id`) where that is certain: a package by its own
//! header, anything else by a content id in its name. A game's page shows its own by it. The rest
//! say nothing: a guess could have the wrong game's files deleted.
//!
//! Never offered and never deleted ([`path_policy::cleanup_may_delete`], the helper's own rules
//! and more): anything outside `/data`, the helper's own folder (`/data/ps4upload`), and so
//! never `/system*`, installed games (`/user/app`, `/user/patch`, `/user/addcont`) or save data.
//! The delete route checks every path again, whatever asked for it.

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::path_policy::{cleanup_may_delete, in_protected, under};
use crate::scan_jobs::{unknown, Done};
use crate::walk::{join, list_all, walk, Folder, Limits, Listing};
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const KIND: &str = "cleanup";
/// Where leftovers are looked for.
pub const ROOT: &str = "/data";
/// What an unfinished upload writes into.
pub const PART_SUFFIX: &str = ".ava-part";
/// An unfinished upload written to this recently may still be going on, from this app on another
/// computer (or in Docker), which this engine knows nothing of: it is no leftover yet. The files
/// of the tests are all new.
pub(crate) const PART_AGE_S: u64 = if cfg!(test) { 0 } else { 10 * 60 };
const WORKERS: usize = 3;
const MAX_DIRS: u64 = 50_000;
const MAX_WALL: Duration = Duration::from_secs(5 * 60);
const MAX_DEPTH: usize = 12;
/// At most this many paths in one delete.
const MAX_DELETE: usize = 1000;
/// Folders kept even when empty: where things are put.
const KEEP_EMPTY: &[&str] = &["/data/pkg", "/data/GoldHEN"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Package,
    Partial,
    EmptyFolder,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: u64,
    /// The game it belongs to; none when that is not certain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
}

/// The walk's folders the scan does not enter: the helper's own folder and its trust store.
pub fn skip_rule(path: &str) -> Option<&'static str> {
    if in_protected(path) || under(path, "/data/ps4upload", false) {
        Some("system")
    } else {
        None
    }
}

fn ends_with_ci(name: &str, suffix: &str) -> bool {
    name.len() >= suffix.len()
        && name.is_char_boundary(name.len() - suffix.len())
        && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// A folder kept even when empty.
fn keep_empty(path: &str) -> bool {
    KEEP_EMPTY
        .iter()
        .any(|k| path == *k || (k.ends_with("GoldHEN") && under(path, k, false)))
}

#[derive(Default)]
struct Node {
    path: String,
    parent: Option<usize>,
    /// A `.ava-part` folder, or inside one.
    partial: bool,
    inside_partial: bool,
    own_bytes: u64,
    /// When a file directly in it was last written.
    newest: u64,
    empty: bool,
}

/// Collects leftovers as the walk tells its folders.
#[derive(Default)]
pub struct Finder {
    nodes: Vec<Option<Node>>,
    /// A folder's time, from its parent's listing.
    dir_mtime: HashMap<String, u64>,
    items: Vec<Item>,
}

impl Finder {
    pub fn visit(&mut self, f: Folder) {
        if self.nodes.len() <= f.idx {
            self.nodes.resize_with(f.idx + 1, || None);
        }
        let parent_partial = f
            .parent
            .and_then(|p| self.nodes.get(p))
            .and_then(Option::as_ref)
            .is_some_and(|p| p.partial || p.inside_partial);
        let mut node = Node {
            path: f.path.to_string(),
            parent: f.parent,
            partial: f.idx != 0 && ends_with_ci(f.name, PART_SUFFIX),
            inside_partial: parent_partial,
            ..Node::default()
        };
        if let Listing::Listed(entries) = f.listing {
            node.empty = entries.is_empty();
            let quiet = node.partial || node.inside_partial;
            for e in entries {
                let path = join(f.path, &e.name);
                if e.is_dir() {
                    self.dir_mtime.insert(path, e.mtime);
                    continue;
                }
                if !e.is_file() {
                    continue;
                }
                node.own_bytes += e.size;
                node.newest = node.newest.max(e.mtime);
                if quiet {
                    continue;
                }
                let kind = if ends_with_ci(&e.name, PART_SUFFIX) {
                    Kind::Partial
                } else if ends_with_ci(&e.name, ".pkg") {
                    Kind::Package
                } else {
                    continue;
                };
                self.items.push(Item {
                    path,
                    kind,
                    size: e.size,
                    mtime: e.mtime,
                    title_id: None,
                });
            }
        }
        self.nodes[f.idx] = Some(node);
    }

    /// The leftovers, every one allowed by the cleanup rules: packages and unfinished uploads
    /// largest first, then empty folders by name.
    pub fn finish(mut self) -> Vec<Item> {
        // Totals bottom-up (a folder's number is above its parent's).
        let mut total = vec![0u64; self.nodes.len()];
        let mut newest = vec![0u64; self.nodes.len()];
        for i in (0..self.nodes.len()).rev() {
            let Some(n) = &self.nodes[i] else {
                continue;
            };
            total[i] += n.own_bytes;
            newest[i] = newest[i].max(n.newest);
            if let Some(p) = n.parent {
                total[p] += total[i];
                newest[p] = newest[p].max(newest[i]);
            }
        }
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(n) = n else {
                continue;
            };
            let mtime = self.dir_mtime.get(&n.path).copied().unwrap_or(0);
            if n.partial && !n.inside_partial {
                self.items.push(Item {
                    path: n.path.clone(),
                    kind: Kind::Partial,
                    size: total[i],
                    // The last write anywhere in it: the folder's own time stays as it was while
                    // the files in it are written.
                    mtime: mtime.max(newest[i]),
                    title_id: None,
                });
            } else if i != 0 && n.empty && !n.inside_partial && !keep_empty(&n.path) {
                self.items.push(Item {
                    path: n.path.clone(),
                    kind: Kind::EmptyFolder,
                    size: 0,
                    mtime,
                    title_id: None,
                });
            }
        }
        let mut items: Vec<Item> = self
            .items
            .into_iter()
            .filter(|i| cleanup_may_delete(&i.path))
            .collect();
        items.sort_by(|a, b| {
            let rank = |k: Kind| match k {
                Kind::Package => 0,
                Kind::Partial => 1,
                Kind::EmptyFolder => 2,
            };
            rank(a.kind)
                .cmp(&rank(b.kind))
                .then_with(|| b.size.cmp(&a.size))
                .then_with(|| a.path.cmp(&b.path))
        });
        items
    }
}

/// The folders this engine's uploads to `addr` write into now, or will when they run or resume:
/// queued, running and paused ones, one that goes on by itself when its PS4 is back, and what the
/// engine's queue still has to do. Their `.ava-part` is not a leftover.
pub(crate) fn upload_dests(st: &AppState, addr: &str) -> Vec<String> {
    use crate::queue::{Kind as Q, Status};
    use crate::transfers::State;
    let host = ps4upload_ava1::client::host_of(addr);
    let back = st.transfers.come_back_ids();
    let mut dests: Vec<String> = st
        .transfers
        .list()
        .into_iter()
        .filter(|t| {
            matches!(t.state, State::Queued | State::Running | State::Paused)
                || back.contains(&t.id)
        })
        .filter(|t| ps4upload_ava1::client::host_of(&t.addr) == host)
        .map(|t| t.dest)
        .collect();
    let console = host.to_ascii_lowercase();
    dests.extend(
        st.queue
            .items()
            .into_iter()
            .filter(|i| i.kind != Q::Install && i.console == console)
            .filter(|i| {
                use Status::{Interrupted, Paused, Queued, Running};
                matches!(i.status, Queued | Running | Paused | Interrupted)
            })
            .filter_map(|i| i.request.get("dest")?.as_str().map(str::to_string)),
    );
    let whole = |d: String| match d.trim_end_matches('/') {
        "" => "/".to_string(),
        d => d.to_string(),
    };
    dests.into_iter().map(whole).collect()
}

/// Whether the unfinished upload `path` is one an upload in `dests` still needs: `<dest>.ava-part`,
/// anything inside `dest`, or a staged folder `dest` itself is in.
pub(crate) fn in_progress(path: &str, dests: &[String]) -> bool {
    let base = if ends_with_ci(path, PART_SUFFIX) {
        &path[..path.len() - PART_SUFFIX.len()]
    } else {
        path
    };
    dests
        .iter()
        .any(|d| d == "/" || under(base, d, false) || under(d, base, false))
}

/// The time on the PS4's clock, which its files are stamped by: the two clocks can be hours apart.
/// This computer's when the PS4 doesn't say.
pub(crate) async fn ps4_now(c: &ps4upload_ava1::Client, addr: &str) -> u64 {
    c.call(
        addr,
        gen::METHOD_TIME_GET,
        b"{}",
        std::time::Duration::from_secs(5),
    )
    .await
    .ok()
    .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    .and_then(|v| v.get("unix")?.as_u64())
    .filter(|t| *t > 0)
    .unwrap_or_else(|| crate::logs::now_ms() / 1000)
}

/// Whether something last written at `mtime` was written within `age` seconds of `now`, both on
/// the PS4's clock ([`ps4_now`]).
pub(crate) fn written_lately(mtime: u64, now: u64, age: u64) -> bool {
    mtime > 0 && mtime.abs_diff(now) < age
}

/// Whether the unfinished upload `path`, or anything in it, was written within `age` seconds of
/// `now`, or the PS4 does not say: this is asked before it is deleted, and what cannot be read may
/// be another engine's upload that runs. A big folder is looked through only so far.
pub(crate) async fn part_is_new(
    c: &ps4upload_ava1::Client,
    addr: &str,
    path: &str,
    now: u64,
    age: u64,
) -> bool {
    const MOST_FOLDERS: usize = 64;
    let s = match c.fs_stat(addr, path).await {
        Ok(s) => s,
        Err(e) => return !crate::is_missing(&e),
    };
    if written_lately(s.mtime, now, age) {
        return true;
    }
    if s.kind != gen::ENTRY_DIR {
        return false;
    }
    let mut folders = std::collections::VecDeque::from([path.to_string()]);
    for _ in 0..MOST_FOLDERS {
        let Some(dir) = folders.pop_front() else {
            break;
        };
        let entries = match list_all(c, addr, &dir).await {
            Ok(entries) => entries,
            Err(e) if crate::is_missing(&e) => continue,
            Err(_) => return true,
        };
        for e in entries {
            if written_lately(e.mtime, now, age) {
                return true;
            }
            if e.is_dir() {
                folders.push_back(join(&dir, &e.name));
            }
        }
    }
    false
}

/// `items` without the unfinished uploads an upload or extract in `dests` still needs, and
/// without the packages in `installing`.
fn without_what_is_in_use(items: Vec<Item>, dests: &[String], installing: &[String]) -> Vec<Item> {
    items
        .into_iter()
        .filter(|i| match i.kind {
            Kind::Partial => !in_progress(&i.path, dests),
            Kind::Package => !is_installing(&i.path, installing),
            Kind::EmptyFolder => true,
        })
        .collect()
}

/// Whether an install needs the package `path`, as its first file or a later part of it;
/// `/user/data` is `/data` under another name.
fn is_installing(path: &str, installing: &[String]) -> bool {
    fn plain(p: &str) -> &str {
        p.strip_prefix("/user")
            .filter(|r| r.starts_with("/data/"))
            .unwrap_or(p)
    }
    let path = plain(path);
    installing.iter().map(|p| plain(p)).any(|p| {
        p == path
            || match (p.rsplit_once('/'), path.rsplit_once('/')) {
                (Some((dir, first)), Some((same, other))) => {
                    dir == same && crate::split_pkg::named_with(first, other)
                }
                _ => false,
            }
    })
}

/// The packages on the PS4 that an install reads now, or that one waiting in the queue will
/// read: the PS4's installer copies the game out of the file, so the file is no leftover until
/// that is over.
pub(crate) fn packages_in_use(st: &AppState, addr: &str) -> Vec<String> {
    use crate::queue::{Kind as Q, Status};
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    let mut paths = crate::install_runs::installing_from(&host);
    paths.extend(
        st.queue
            .items()
            .into_iter()
            .filter(|i| i.kind == Q::Install && i.console == host)
            // An interrupted one too: its Resume installs the file again.
            .filter(|i| {
                use Status::{Interrupted, Paused, Queued, Running};
                matches!(i.status, Queued | Running | Paused | Interrupted)
            })
            .filter_map(|i| {
                i.request
                    .get("path")?
                    .as_str()
                    .map(|p| p.trim().to_string())
            }),
    );
    paths
}

/// Package headers are read for this long; a package after that is known by its name alone.
const READ_FOR: Duration = Duration::from_secs(30);

/// The title id in the content id `name` holds (`UP0000-CUSA00001_00-NAMEOFTHEGAME000.pkg`). None
/// when it holds none, or those of two games.
fn title_in_name(name: &str) -> Option<String> {
    const LEN: usize = 36;
    let b = name.as_bytes();
    let mut found: Option<String> = None;
    for at in 0..(b.len() + 1).saturating_sub(LEN) {
        let id = &b[at..at + LEN];
        // A longer run of letters around it is some other name.
        let alone = (at == 0 || !b[at - 1].is_ascii_alphanumeric())
            && b.get(at + LEN).is_none_or(|n| !n.is_ascii_alphanumeric());
        let shaped = id.iter().enumerate().all(|(i, x)| match i {
            6 | 19 => *x == b'-',
            16 => *x == b'_',
            0 | 1 | 7..=10 => x.is_ascii_alphabetic(),
            2..=5 | 11..=15 | 17 | 18 => x.is_ascii_digit(),
            _ => x.is_ascii_alphanumeric(),
        });
        if !alone || !shaped {
            continue;
        }
        let title = String::from_utf8_lossy(&id[7..16]).to_ascii_uppercase();
        if found.as_ref().is_some_and(|f| *f != title) {
            return None;
        }
        found = Some(title);
    }
    found
}

/// Says of each leftover which game it belongs to, where that is certain. A package's own header
/// goes before its name, which anyone can change.
async fn name_games(
    st: &AppState,
    c: &std::sync::Arc<ps4upload_ava1::Client>,
    addr: &str,
    items: &mut [Item],
    stop: impl Fn() -> bool,
) {
    let until = tokio::time::Instant::now() + READ_FOR;
    for i in items.iter_mut() {
        i.title_id = title_in_name(i.path.rsplit('/').next().unwrap_or_default());
        if i.kind != Kind::Package || stop() || tokio::time::Instant::now() >= until {
            continue;
        }
        let read = crate::console_packages::read_package(st, c, addr, &i.path, (i.size, i.mtime));
        if let Ok(Ok(p)) = tokio::time::timeout_at(until, read).await {
            if crate::games::title_id_ok(&p.title_id) {
                i.title_id = Some(p.title_id);
            }
        }
    }
    // The later parts of a package in parts have no header: they are their first part's.
    // Only when every header was read, as one with a header of its own is a package of its own.
    if stop() || tokio::time::Instant::now() >= until {
        return;
    }
    let firsts: Vec<(String, String)> = items
        .iter()
        .filter_map(|i| Some((i.path.clone(), i.title_id.clone()?)))
        .collect();
    for i in items {
        let Some((dir, name)) = i.path.rsplit_once('/') else {
            continue;
        };
        if i.kind != Kind::Package
            || i.title_id.is_some()
            || !crate::split_pkg::named_as_later_part(name)
        {
            continue;
        }
        let mut of = firsts.iter().filter(|(p, _)| {
            p.rsplit_once('/')
                .is_some_and(|(d, first)| d == dir && crate::split_pkg::named_with(first, name))
        });
        if let (Some((_, title)), None) = (of.next(), of.next()) {
            i.title_id = Some(title.clone());
        }
    }
}

#[derive(Deserialize)]
pub struct CleanupScanBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/cleanup/scan {addr}`: starts looking for leftovers in /data (or joins that
/// scan) and answers its status; another walk running on this PS4: 409 `busy`.
pub async fn scan(State(st): State<AppState>, Json(b): Json<CleanupScanBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let scan = match st.scans.start(KIND, &addr, ROOT) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let job = scan.clone();
    let st = st.clone();
    tokio::spawn(async move {
        let client = c.clone();
        let limits = Limits {
            workers: WORKERS,
            max_dirs: MAX_DIRS,
            max_wall: MAX_WALL,
            max_depth: MAX_DEPTH,
        };
        let mut finder = Finder::default();
        let r = walk(
            c,
            &job.addr,
            &job.path,
            &limits,
            skip_rule,
            &job.progress,
            || job.should_stop(),
            |f| finder.visit(f),
        )
        .await;
        let result = match r {
            Ok(partial) => {
                // Uploads that run, wait or are paused now, as the scan ends.
                // And what an extract on the PS4 still unpacks, or an install still reads.
                let mut dests = upload_dests(&st, &job.addr);
                dests.extend(crate::file_tools::extract_dests(&client, &job.addr).await);
                let installing = packages_in_use(&st, &job.addr);
                let mut items = without_what_is_in_use(finder.finish(), &dests, &installing);
                let now = ps4_now(&client, &job.addr).await;
                items.retain(|i| {
                    i.kind != Kind::Partial || !written_lately(i.mtime, now, PART_AGE_S)
                });
                name_games(&st, &client, &job.addr, &mut items, || job.should_stop()).await;
                let total: u64 = items.iter().map(|i| i.size).sum();
                ps4upload_core::clog!(
                    Info,
                    "cleanup",
                    "{} on {}: {} leftovers, {} bytes{}",
                    job.path,
                    job.addr,
                    items.len(),
                    total,
                    partial
                        .map(|p| format!(" (partial: {p})"))
                        .unwrap_or_default()
                );
                Ok(Done {
                    key: "items",
                    json: format!(
                        "{},\"total_bytes\":{total}",
                        serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
                    ),
                    partial,
                })
            }
            Err(e) => Err(ps4upload_ava1::classify(&e).message),
        };
        job.finish(result);
    });
    scan.status()
}

/// `GET /api/ps4/cleanup/scan/{id}`
pub async fn scan_status(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.scans.find(KIND, &id) {
        Some(s) => s.status(),
        None => unknown(),
    }
}

/// `POST /api/ps4/cleanup/scan/{id}/cancel`
pub async fn scan_cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.scans.find(KIND, &id) {
        Some(s) => {
            s.cancel();
            s.status()
        }
        None => unknown(),
    }
}

#[derive(Deserialize)]
pub struct CleanupDeleteBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The leftovers to delete (paths from the scan's `items`).
    paths: Option<Vec<String>>,
}

/// How many of the deletes run on the PS4 at a time.
const AT_ONCE: usize = 6;
/// The answer comes after this at the latest (and one more request to the PS4).
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);

/// The PS4 can take no more jobs now.
fn is_full(e: &ava1::Ava1Error) -> bool {
    matches!(e, ava1::Ava1Error::Refused { code, .. } if *code == gen::ERR_BUSY)
}

/// Waits until one of the jobs in `running` has ended and takes it out; false when none had by
/// `due`, or there is none. Reading how a job ended is what frees its place on the PS4.
async fn one_ended(
    c: &ps4upload_ava1::Client,
    addr: &str,
    running: &mut std::collections::VecDeque<[u8; 16]>,
    due: std::time::Instant,
) -> bool {
    while !running.is_empty() {
        for at in 0..running.len() {
            let over = match c.job_status(addr, running[at]).await {
                Ok(s) => s.state != Some(0),
                // The PS4 no longer knows it.
                Err(ava1::Ava1Error::Refused { .. }) => true,
                Err(_) => false,
            };
            if over {
                running.remove(at);
                return true;
            }
            if std::time::Instant::now() >= due {
                return false;
            }
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    false
}

/// Whether `path` is a folder with something in it that is not an unfinished upload. One that is
/// gone is not.
async fn holds_files(
    c: &ps4upload_ava1::Client,
    addr: &str,
    path: &str,
) -> Result<bool, ava1::Ava1Error> {
    if ends_with_ci(path, PART_SUFFIX) {
        return Ok(false);
    }
    match c.fs_stat(addr, path).await {
        Ok(s) if s.kind == gen::ENTRY_DIR => {}
        Ok(_) => return Ok(false),
        Err(e) if crate::is_missing(&e) => return Ok(false),
        Err(e) => return Err(e),
    }
    Ok(!c.fs_list(addr, path, 0, 1).await?.entries.is_empty())
}

/// `POST /api/ps4/cleanup/delete {addr, paths}`: one delete job on the PS4 for each path the
/// cleanup rules allow (`jobs`, followed in `GET /api/ps4/jobs`); the others are `refused`
/// (`changed`: a folder that is not empty any more; `later`: the PS4 was still busy with the ones
/// before it when this answer was due, ask for it again).
///
/// The PS4 keeps 32 jobs at most and runs 8: a few are started at a time, and each one's end is
/// read, which makes room for the next.
pub async fn delete(State(st): State<AppState>, Json(b): Json<CleanupDeleteBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let paths = b.paths.unwrap_or_default();
    if paths.is_empty() || paths.len() > MAX_DELETE {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("paths is a list of 1 to {MAX_DELETE} leftovers to delete"),
        );
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let mut jobs = Vec::new();
    let mut refused = Vec::new();
    let now = ps4_now(&c, &addr).await;
    let due = std::time::Instant::now() + ANSWER_WITHIN;
    let mut running = std::collections::VecDeque::new();
    for path in paths {
        let path = path.trim().to_string();
        if !cleanup_may_delete(&path) {
            refused.push(json!({ "path": path, "reason": "not_allowed" }));
            continue;
        }
        if running.len() >= AT_ONCE && !one_ended(&c, &addr, &mut running, due).await {
            refused.push(json!({ "path": path, "reason": "later" }));
            continue;
        }
        // Asked for each one: with many to delete, an upload or an install can start meanwhile.
        let mut dests = upload_dests(&st, &addr);
        dests.extend(crate::file_tools::extract_dests(&c, &addr).await);
        let installing = packages_in_use(&st, &addr);
        // An unfinished upload this engine is still writing (or will resume) since the scan, or
        // the folder one goes into; or one written to just now, which another engine may be.
        if (ends_with_ci(&path, PART_SUFFIX) && in_progress(&path, &dests))
            || dests.iter().any(|d| under(d, &path, false))
            || is_installing(&path, &installing)
            || (ends_with_ci(&path, PART_SUFFIX)
                && part_is_new(&c, &addr, &path, now, PART_AGE_S).await)
        {
            refused.push(json!({ "path": path, "reason": "busy" }));
            continue;
        }
        let args = json!({ "path": path }).to_string();
        // An empty folder may have been filled since the scan, and the delete takes all of it.
        let started = match holds_files(&c, &addr, &path).await {
            Ok(true) => {
                refused.push(json!({ "path": path, "reason": "changed" }));
                continue;
            }
            Ok(false) => loop {
                let r = c.job_run(&addr, gen::JOB_OP_DELETE, args.as_bytes()).await;
                // Other work fills the PS4's list: room comes as it ends.
                match &r {
                    Err(e) if is_full(e) && std::time::Instant::now() < due => {
                        if !one_ended(&c, &addr, &mut running, due).await {
                            tokio::time::sleep(LOOK_AGAIN).await;
                        }
                    }
                    _ => break r,
                }
            },
            Err(e) => Err(e),
        };
        match started {
            Err(e) if is_full(&e) => refused.push(json!({ "path": path, "reason": "later" })),
            Ok(id) => {
                running.push_back(id);
                let id = ava1::hex::encode(&id);
                crate::api::started_jobs()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id.clone(), "delete");
                ps4upload_core::clog!(Info, "cleanup", "delete {path}: job {id}");
                jobs.push(json!({ "path": path, "job": id }));
            }
            // The PS4 answers nothing at all: no point asking for the rest.
            Err(e) if jobs.is_empty() && refused.is_empty() => return ava1_err(&e),
            Err(e) => {
                let f = ps4upload_ava1::classify(&e);
                refused.push(json!({ "path": path, "reason": f.reason, "error": f.message }));
            }
        }
    }
    Json(json!({ "jobs": jobs, "refused": refused })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::Entry;

    /// Another engine's upload is only known by its files' times: when they can't be read, it is not
    /// taken for a leftover.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unfinished_upload_that_cannot_be_read_is_not_old() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let part = "/data/Game.ava-part";
        node.put(&format!("{part}/a.bin"), b"x".to_vec());
        let (c, addr) = (&node.client, node.console());
        // A day from now, it is old.
        let now = crate::logs::now_ms() / 1000 + 86_400;
        let new = async |path| part_is_new(c, &addr, path, now, PART_AGE_S).await;
        assert!(!new(part).await);
        node.refuse(gen::METHOD_FS_LIST, 1, gen::ERR_IO);
        assert!(new(part).await);
        node.refuse(gen::METHOD_FS_STAT, 1, gen::ERR_IO);
        assert!(new(part).await);
        assert!(!new("/data/Gone.ava-part").await);
    }

    fn file(name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            kind: gen::ENTRY_FILE,
            size,
            mtime: 7,
        }
    }

    fn dir(name: &str) -> Entry {
        Entry {
            name: name.into(),
            kind: gen::ENTRY_DIR,
            size: 512,
            mtime: 9,
        }
    }

    fn folder<'a>(
        idx: usize,
        parent: Option<usize>,
        name: &'a str,
        path: &'a str,
        listing: Listing<'a>,
    ) -> Folder<'a> {
        Folder {
            idx,
            parent,
            name,
            path,
            depth: 0,
            listing,
        }
    }

    #[test]
    fn an_install_needs_every_part_of_its_package() {
        let on = ["/data/pkg/Game_0.pkg".to_string()];
        for part in [
            "/data/pkg/Game_0.pkg",
            "/data/pkg/Game_1.pkg",
            "/user/data/pkg/Game_12.PKG",
        ] {
            assert!(is_installing(part, &on), "{part}");
        }
        for other in [
            "/data/pkg/Other_1.pkg",
            "/data/old/Game_1.pkg",
            "/data/pkg/Game.pkg",
            "/data/pkg/Game_1.pkg.txt",
        ] {
            assert!(!is_installing(other, &on), "{other}");
        }
    }

    #[test]
    fn leftovers_are_found_and_kept_to_the_rules() {
        let root = [
            file("game.PKG", 5000),
            file("notes.txt", 1),
            file("movie.mkv.ava-part", 300),
            dir("pkg"),
            dir("up.ava-part"),
            dir("empty"),
            dir("GoldHEN"),
        ];
        let staged = [file("inside.pkg", 40), dir("sub")];
        let staged_sub = [file("more", 2)];
        let goldhen = [dir("plugins")];
        let mut f = Finder::default();
        f.visit(folder(0, None, "data", "/data", Listing::Listed(&root)));
        f.visit(folder(1, Some(0), "pkg", "/data/pkg", Listing::Listed(&[])));
        f.visit(folder(
            2,
            Some(0),
            "up.ava-part",
            "/data/up.ava-part",
            Listing::Listed(&staged),
        ));
        f.visit(folder(
            3,
            Some(0),
            "empty",
            "/data/empty",
            Listing::Listed(&[]),
        ));
        f.visit(folder(
            4,
            Some(0),
            "GoldHEN",
            "/data/GoldHEN",
            Listing::Listed(&goldhen),
        ));
        f.visit(folder(
            5,
            Some(2),
            "sub",
            "/data/up.ava-part/sub",
            Listing::Listed(&staged_sub),
        ));
        f.visit(folder(
            6,
            Some(4),
            "plugins",
            "/data/GoldHEN/plugins",
            Listing::Listed(&[]),
        ));
        let items = f.finish();
        let got: Vec<(&str, Kind, u64)> = items
            .iter()
            .map(|i| (i.path.as_str(), i.kind, i.size))
            .collect();
        assert_eq!(
            got,
            [
                ("/data/game.PKG", Kind::Package, 5000),
                ("/data/movie.mkv.ava-part", Kind::Partial, 300),
                // The staged folder, with everything in it, as one.
                ("/data/up.ava-part", Kind::Partial, 42),
                ("/data/empty", Kind::EmptyFolder, 0),
            ]
        );
        assert_eq!(items[3].mtime, 9);
        // The staged folder's time is that of the last write in it.
        let late = [Entry {
            mtime: 50,
            ..file("a", 1)
        }];
        let mut f = Finder::default();
        let part = [dir("up.ava-part")];
        f.visit(folder(0, None, "data", "/data", Listing::Listed(&part)));
        f.visit(folder(
            1,
            Some(0),
            "up.ava-part",
            "/data/up.ava-part",
            Listing::Listed(&[dir("sub")]),
        ));
        f.visit(folder(
            2,
            Some(1),
            "sub",
            "/data/up.ava-part/sub",
            Listing::Listed(&late),
        ));
        assert_eq!(f.finish()[0].mtime, 50);
    }

    /// An upload another engine writes: told by the last write anywhere in it.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unfinished_upload_written_to_just_now_is_new() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/data/up.ava-part/deep/a.bin", vec![1; 9]);
        node.put("/data/one.bin.ava-part", vec![1; 9]);
        let (c, addr) = (node.client.clone(), node.console());
        let now = crate::logs::now_ms() / 1000;
        for p in ["/data/up.ava-part", "/data/one.bin.ava-part"] {
            assert!(part_is_new(&c, &addr, p, now, 600).await, "{p}");
            assert!(!part_is_new(&c, &addr, p, now + 3600, 600).await, "{p}");
        }
        assert!(!part_is_new(&c, &addr, "/data/none.ava-part", now, 600).await);
        assert!(written_lately(now - 5, now, 600) && written_lately(now + 5, now, 600));
        assert!(!written_lately(0, now, 600) && !written_lately(now - 601, now, 600));
    }

    #[test]
    fn an_upload_still_writing_is_no_leftover() {
        let item = |path: &str, kind| Item {
            path: path.into(),
            kind,
            size: 1,
            mtime: 0,
            title_id: None,
        };
        let items = vec![
            item("/data/games/Movie.mkv.ava-part", Kind::Partial),
            item("/data/games/Big.ava-part", Kind::Partial),
            item("/data/old/Stale.bin.ava-part", Kind::Partial),
            item("/data/games/Old.pkg", Kind::Package),
        ];
        let dests = vec!["/data/games/Big".to_string(), "/data/games".to_string()];
        let left: Vec<String> = without_what_is_in_use(items.clone(), &dests, &[])
            .into_iter()
            .map(|i| i.path)
            .collect();
        assert_eq!(
            left,
            ["/data/old/Stale.bin.ava-part", "/data/games/Old.pkg"]
        );
        // A staged folder the upload's destination is inside.
        let left = without_what_is_in_use(items.clone(), &["/data/games/Big/sub".into()], &[]);
        assert!(!left.iter().any(|i| i.path == "/data/games/Big.ava-part"));
        // No upload: every leftover shows.
        assert_eq!(without_what_is_in_use(items.clone(), &[], &[]), items);
    }

    /// What an extract on the PS4 writes (each file under `.zip-<16 hex>.ava-part` first) is in
    /// use while it unpacks, and so is a package an install reads.
    #[test]
    fn an_extract_still_unpacking_and_a_package_being_installed_are_no_leftovers() {
        let item = |path: &str, kind| Item {
            path: path.into(),
            kind,
            size: 1,
            mtime: 0,
            title_id: None,
        };
        let items = vec![
            item("/data/unpack/.zip-0123456789abcdef.ava-part", Kind::Partial),
            item(
                "/data/unpack/sub/.zip-fedcba9876543210.ava-part",
                Kind::Partial,
            ),
            item("/data/other/.zip-0123456789abcdef.ava-part", Kind::Partial),
            item("/data/pkg/now.pkg", Kind::Package),
            item("/data/pkg/old.pkg", Kind::Package),
        ];
        let left: Vec<String> = without_what_is_in_use(
            items.clone(),
            &["/data/unpack".to_string()],
            &["/data/pkg/now.pkg".to_string()],
        )
        .into_iter()
        .map(|i| i.path)
        .collect();
        assert_eq!(
            left,
            [
                "/data/other/.zip-0123456789abcdef.ava-part",
                "/data/pkg/old.pkg"
            ]
        );
    }

    #[test]
    fn a_package_an_install_needs_is_known_by_either_of_its_names() {
        let installing = ["/user/data/pkg/now.pkg".to_string()];
        assert!(is_installing("/data/pkg/now.pkg", &installing));
        assert!(is_installing("/user/data/pkg/now.pkg", &installing));
        assert!(!is_installing("/data/pkg/old.pkg", &installing));
    }

    #[test]
    fn a_name_says_its_game_only_by_a_whole_content_id() {
        for (name, title) in [
            ("UP0000-CUSA00001_00-GAMEONE000000000.pkg", "CUSA00001"),
            (
                "EP9000-CUSA00002_00-ABCDEFGH12345678-A0101-V0100.pkg.ava-part",
                "CUSA00002",
            ),
            ("[old] up0000-cusa00001_00-gameone000000000", "CUSA00001"),
        ] {
            assert_eq!(title_in_name(name).as_deref(), Some(title), "{name}");
        }
        for name in [
            "",
            "CUSA00001.pkg",
            "Game CUSA00001 v1.02.pkg",
            "UP0000-CUSA00001_00-GAMEONE00000000.pkg",
            "UP0000-CUSA00001_00-GAMEONE0000000001.pkg",
            "XUP0000-CUSA00001_00-GAMEONE000000000.pkg",
            "UP0000-CUSA00001_00-GAMEONE000000000+UP0000-CUSA00002_00-GAMETWO000000000",
            "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}",
        ] {
            assert_eq!(title_in_name(name), None, "{name}");
        }
    }

    #[test]
    fn the_helpers_own_folder_is_never_walked() {
        assert_eq!(skip_rule("/data/ps4upload"), Some("system"));
        assert_eq!(skip_rule("/data/ps4upload/ava"), Some("system"));
        assert_eq!(skip_rule("/data/pkg"), None);
        assert!(ends_with_ci("A.PKG", ".pkg") && !ends_with_ci("pkg", ".pkg"));
        assert!(keep_empty("/data/pkg") && keep_empty("/data/GoldHEN/cheats"));
        assert!(!keep_empty("/data/pkg/old") && !keep_empty("/data/GoldHENx"));
    }
}
