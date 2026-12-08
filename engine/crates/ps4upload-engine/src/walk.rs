//! Reading PS4 folders with the helper's `fs.list`, page by page, and walking a whole tree
//! ([`walk`]: disk usage and cleanup). The helper `lstat`s each entry, so a symbolic link is kind
//! `link` and is never followed by anything built on this.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ps4upload_ava1::{gen, Client};
use tokio::task::JoinSet;

/// The helper's own ceiling for one `fs.list` page (payload/src/mgmt_fs.c, `FS_LIST_MAX`).
pub const PAGE: u16 = 256;
/// A folder with more pages than this (a million entries) is read no further.
const MAX_PAGES: usize = 4096;

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: u8,
    pub size: u64,
    pub mtime: u64,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == gen::ENTRY_DIR
    }
    pub fn is_file(&self) -> bool {
        self.kind == gen::ENTRY_FILE
    }
}

/// Every entry of one PS4 folder.
pub async fn list_all(c: &Client, addr: &str, path: &str) -> Result<Vec<Entry>, ava1::Ava1Error> {
    let mut out = Vec::new();
    for _ in 0..MAX_PAGES {
        let r = c.fs_list(addr, path, out.len() as u32, PAGE).await?;
        let n = r.entries.len();
        out.extend(r.entries.into_iter().map(|e| Entry {
            name: e.name,
            kind: e.kind,
            size: e.size,
            mtime: e.mtime.unwrap_or(0),
        }));
        if r.more == 0 || n == 0 {
            break;
        }
    }
    Ok(out)
}

/// `parent` + `/` + `name` (`/` + `name` at the top).
pub fn join(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", parent.trim_end_matches('/'))
    }
}

/// One spelling per folder: `/data//games/./x/` is `/data/games/x`; `/` stays.
pub fn normalize(path: &str) -> String {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect();
    format!("/{}", parts.join("/"))
}

// ---------------------------------------------------------------- A whole tree

/// One page should come back in well under a second; a wedged helper must not hold a worker.
const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// How far a walk goes.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Folders listed at once (the helper serves several management calls together).
    pub workers: usize,
    /// Folders listed in all, the first one included.
    pub max_dirs: u64,
    pub max_wall: Duration,
    /// Folders deeper than this below the root are not read (noted `too_deep`).
    pub max_depth: usize,
}

/// Live counts while a walk runs.
#[derive(Debug, Default)]
pub struct Progress {
    pub dirs: AtomicU64,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub skipped: AtomicU64,
}

/// A folder as the walk meets it.
pub enum Listing<'a> {
    /// Read: its entries.
    Listed(&'a [Entry]),
    /// Not read, and why: `system` (a folder no walk enters), `too_deep`, `unreadable` (the
    /// helper said no) or `not_scanned` (the walk stopped first).
    Skipped(&'static str),
}

/// What `visit` is told, once per folder. A folder is always told before the folders in it.
pub struct Folder<'a> {
    /// 0 for the root; a folder's number is always above its parent's.
    pub idx: usize,
    pub parent: Option<usize>,
    pub name: &'a str,
    pub path: &'a str,
    pub depth: usize,
    pub listing: Listing<'a>,
}

struct Meta {
    name: String,
    path: String,
    depth: usize,
    parent: Option<usize>,
}

/// Tells `visit` about folder `idx` and queues (or notes) the folders in it.
#[allow(clippy::too_many_arguments)]
fn absorb<V, S>(
    idx: usize,
    entries: &[Entry],
    metas: &mut Vec<Meta>,
    queue: &mut VecDeque<usize>,
    limits: &Limits,
    skip: &S,
    progress: &Progress,
    visit: &mut V,
) where
    V: FnMut(Folder),
    S: Fn(&str) -> Option<&'static str>,
{
    {
        let m = &metas[idx];
        visit(Folder {
            idx,
            parent: m.parent,
            name: &m.name,
            path: &m.path,
            depth: m.depth,
            listing: Listing::Listed(entries),
        });
    }
    let (parent_path, depth) = (metas[idx].path.clone(), metas[idx].depth);
    for e in entries {
        if e.is_file() {
            progress.files.fetch_add(1, Ordering::Relaxed);
            progress.bytes.fetch_add(e.size, Ordering::Relaxed);
        }
        if !e.is_dir() {
            continue;
        }
        let path = join(&parent_path, &e.name);
        let note = skip(&path).or((depth + 1 > limits.max_depth).then_some("too_deep"));
        let child = metas.len();
        metas.push(Meta {
            name: e.name.clone(),
            path,
            depth: depth + 1,
            parent: Some(idx),
        });
        match note {
            Some(note) => {
                progress.skipped.fetch_add(1, Ordering::Relaxed);
                skipped(child, metas, note, visit);
            }
            None => queue.push_back(child),
        }
    }
}

fn skipped<V: FnMut(Folder)>(idx: usize, metas: &[Meta], note: &'static str, visit: &mut V) {
    let m = &metas[idx];
    visit(Folder {
        idx,
        parent: m.parent,
        name: &m.name,
        path: &m.path,
        depth: m.depth,
        listing: Listing::Skipped(note),
    });
}

/// Walks every folder below `root` with `fs.list`, `limits.workers` lists at a time, telling
/// `visit` about each. Never follows a link (the helper reports one as kind `link`), never
/// enters a folder `skip` names (with its reason). The root's own listing failing is the walk's
/// error; a folder below it that cannot be read is told as `unreadable`. Answers why the walk
/// stopped early, if it did: `cancelled`, `folder_limit` or `time_limit`.
#[allow(clippy::too_many_arguments)]
pub async fn walk<V, S, X>(
    c: Arc<Client>,
    addr: &str,
    root: &str,
    limits: &Limits,
    skip: S,
    progress: &Progress,
    cancel: X,
    mut visit: V,
) -> Result<Option<&'static str>, ava1::Ava1Error>
where
    V: FnMut(Folder),
    S: Fn(&str) -> Option<&'static str>,
    X: Fn() -> bool,
{
    let root = normalize(root);
    let started = Instant::now();
    let entries = list_all(&c, addr, &root).await?;
    progress.dirs.fetch_add(1, Ordering::Relaxed);
    let mut metas = vec![Meta {
        name: root.rsplit('/').next().unwrap_or_default().to_string(),
        path: root.clone(),
        depth: 0,
        parent: None,
    }];
    let mut queue = VecDeque::new();
    absorb(
        0, &entries, &mut metas, &mut queue, limits, &skip, progress, &mut visit,
    );
    drop(entries);
    let mut listed: u64 = 1;
    let mut stop = None;
    let mut set: JoinSet<(usize, Option<Vec<Entry>>)> = JoinSet::new();
    loop {
        if stop.is_none() {
            stop = if cancel() {
                Some("cancelled")
            } else if listed >= limits.max_dirs && !queue.is_empty() {
                Some("folder_limit")
            } else if started.elapsed() >= limits.max_wall && !queue.is_empty() {
                Some("time_limit")
            } else {
                None
            };
        }
        while stop.is_none() && set.len() < limits.workers.max(1) {
            let Some(idx) = queue.pop_front() else {
                break;
            };
            listed += 1;
            let (c, addr, path) = (c.clone(), addr.to_string(), metas[idx].path.clone());
            set.spawn(async move {
                let r = tokio::time::timeout(LIST_TIMEOUT, list_all(&c, &addr, &path)).await;
                (idx, r.ok().and_then(Result::ok))
            });
        }
        if set.is_empty() {
            break;
        }
        // Timed, so a cancel is seen while the lists are out.
        let next = tokio::time::timeout(Duration::from_millis(200), set.join_next()).await;
        let Ok(Some(joined)) = next else {
            continue;
        };
        let Ok((idx, listing)) = joined else {
            continue;
        };
        match listing {
            Some(entries) => {
                progress.dirs.fetch_add(1, Ordering::Relaxed);
                absorb(
                    idx, &entries, &mut metas, &mut queue, limits, &skip, progress, &mut visit,
                );
            }
            None => {
                progress.skipped.fetch_add(1, Ordering::Relaxed);
                skipped(idx, &metas, "unreadable", &mut visit);
            }
        }
    }
    // Whatever is still queued was never read.
    while let Some(idx) = queue.pop_front() {
        progress.skipped.fetch_add(1, Ordering::Relaxed);
        skipped(idx, &metas, "not_scanned", &mut visit);
    }
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_have_one_spelling() {
        assert_eq!(normalize("/data//games/./x/"), "/data/games/x");
        assert_eq!(normalize("/"), "/");
        assert_eq!(normalize(""), "/");
        assert_eq!(join("/", "data"), "/data");
        assert_eq!(join("/data/", "x"), "/data/x");
    }
}
