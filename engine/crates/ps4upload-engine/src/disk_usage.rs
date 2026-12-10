//! Disk usage: what takes the space in a PS4 folder, walked with `fs.list` (the helper has no
//! recursive size).
//!
//! * `POST /api/ps4/disk-usage` `{addr, path}` → the walk's status (with its `id`)
//! * `GET  /api/ps4/disk-usage/{id}` → `{id, path, state, dirs_scanned, files, bytes, skipped,
//!   elapsed_ms, partial?, error?, tree?}`
//! * `POST /api/ps4/disk-usage/{id}/cancel` → the status; the walk stops at its next folder
//!
//! `state` is `running`, then `done`, `cancelled` or `failed` (scan_jobs.rs: one walk per PS4).
//! `tree` comes with the final status: every folder below `path` with its recursive totals, its
//! largest sub-folders and files, largest first, so the app can go into a folder without
//! walking again. A walk never follows a symbolic link, never enters the PS4's system trees
//! ([`SYSTEM`]) or the helper's trust store, does not fail on a folder it cannot read (each is
//! noted in the folder's `note`), and stops after [`MAX_DIRS`] folders, [`MAX_WALL`] or below
//! [`MAX_DEPTH`]: the result is then `partial` and those folders are noted.

use std::time::Duration;

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::path_policy::{in_protected, is_clean, under};
use crate::scan_jobs::{unknown, Done};
use crate::walk::{normalize, walk, Folder, Limits, Listing};
use crate::{api_err, missing_addr, need_addr, no_client, AppState};

pub const KIND: &str = "disk_usage";
/// Lists in flight: a share of the helper's management calls that leaves the app's own pollers
/// room.
const WORKERS: usize = 3;
pub const MAX_DIRS: u64 = 100_000;
pub const MAX_WALL: Duration = Duration::from_secs(10 * 60);
pub const MAX_DEPTH: usize = 32;
/// Files kept by name per folder; the rest are summed.
const TOP_FILES: usize = 20;
/// Sub-folders kept per folder, largest first; the rest are summed.
const TOP_DIRS: usize = 200;

/// Folders no walk enters: devices and process files, the per-game sandboxes (they mount
/// folders found elsewhere: an installed game would count twice) and the disc. The PS4's own
/// layout here is from what is known of its FreeBSD base, not checked on a PS4 yet.
pub const SYSTEM: &[&str] = &["/dev", "/proc", "/mnt/sandbox", "/mnt/disc", "/mnt/proc"];

/// Why the walk leaves a folder out, or None to read it.
pub fn skip_rule(path: &str) -> Option<&'static str> {
    if SYSTEM.iter().any(|s| under(path, s, false)) || in_protected(path) {
        Some("system")
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DuFile {
    pub name: String,
    pub size: u64,
}

/// One folder of the result. `bytes`, `files` and `dirs` count everything below it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DuDir {
    pub name: String,
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    /// Folders at or below this one that were not read.
    pub skipped: u64,
    /// Why this folder was not read: `system`, `too_deep`, `unreadable` or `not_scanned`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
    /// The largest sub-folders, largest first; `more_dirs*` sums the others.
    pub children: Vec<DuDir>,
    pub more_dirs: u64,
    pub more_dirs_bytes: u64,
    /// The largest files directly inside, largest first; `more_files*` sums the others.
    pub top_files: Vec<DuFile>,
    pub more_files: u64,
    pub more_bytes: u64,
}

/// A folder as the walk tells it, before the totals.
#[derive(Default)]
struct Node {
    name: String,
    note: Option<&'static str>,
    children: Vec<usize>,
    top_files: Vec<DuFile>,
    more_files: u64,
    more_bytes: u64,
}

/// Collects the walk's folders into a tree.
#[derive(Default)]
pub struct TreeBuilder {
    nodes: Vec<Option<Node>>,
}

impl TreeBuilder {
    pub fn visit(&mut self, f: Folder) {
        if self.nodes.len() <= f.idx {
            self.nodes.resize_with(f.idx + 1, || None);
        }
        let mut node = Node {
            name: f.name.to_string(),
            ..Node::default()
        };
        match f.listing {
            Listing::Skipped(note) => node.note = Some(note),
            Listing::Listed(entries) => {
                let mut files: Vec<DuFile> = entries
                    .iter()
                    .filter(|e| e.is_file())
                    .map(|e| DuFile {
                        name: e.name.clone(),
                        size: e.size,
                    })
                    .collect();
                files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
                for extra in files.drain(TOP_FILES.min(files.len())..) {
                    node.more_files += 1;
                    node.more_bytes += extra.size;
                }
                node.top_files = files;
            }
        }
        if let Some(Some(parent)) = f.parent.and_then(|p| self.nodes.get_mut(p)) {
            parent.children.push(f.idx);
        }
        self.nodes[f.idx] = Some(node);
    }

    /// The tree, totals summed bottom-up (a folder's number is above its parent's, so going
    /// backwards meets every child first).
    pub fn build(self) -> DuDir {
        let mut nodes = self.nodes;
        let mut built: Vec<Option<DuDir>> = (0..nodes.len()).map(|_| None).collect();
        for i in (0..nodes.len()).rev() {
            let Some(n) = nodes[i].take() else {
                continue;
            };
            let own: u64 = n.top_files.iter().map(|f| f.size).sum::<u64>() + n.more_bytes;
            let mut d = DuDir {
                name: n.name,
                bytes: own,
                files: n.top_files.len() as u64 + n.more_files,
                skipped: u64::from(n.note.is_some()),
                note: n.note,
                top_files: n.top_files,
                more_files: n.more_files,
                more_bytes: n.more_bytes,
                ..DuDir::default()
            };
            let mut children: Vec<DuDir> = n
                .children
                .iter()
                .filter_map(|&c| built.get_mut(c).and_then(Option::take))
                .collect();
            for ch in &children {
                d.bytes += ch.bytes;
                d.files += ch.files;
                d.dirs += 1 + ch.dirs;
                d.skipped += ch.skipped;
            }
            children.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
            for extra in children.drain(TOP_DIRS.min(children.len())..) {
                d.more_dirs += 1;
                d.more_dirs_bytes += extra.bytes;
            }
            d.children = children;
            built[i] = Some(d);
        }
        built.into_iter().next().flatten().unwrap_or_default()
    }
}

#[derive(Deserialize)]
pub struct DiskUsageBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The folder to size: /user (the PS4's storage), /data, /mnt/usb0, /mnt/ext0, ...
    path: Option<String>,
}

/// `POST /api/ps4/disk-usage {addr, path}`: starts the walk (or joins the same one) and answers
/// its status; another walk running on this PS4: 409 `busy` with its `id`.
pub async fn start(State(st): State<AppState>, Json(b): Json<DiskUsageBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let path = b.path.unwrap_or_default();
    if !path.starts_with('/') || path.split('/').any(|s| s == "..") || path.contains('\0') {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path must be absolute, without '..'",
        );
    }
    let path = normalize(&path);
    if !is_clean(&path) || skip_rule(&path).is_some() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "this is a system folder: it is not sized",
        );
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let scan = match st.scans.start(KIND, &addr, &path) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let job = scan.clone();
    let sizes = crate::folder_sizes::global(st.data_dir.as_deref());
    tokio::spawn(async move {
        let limits = Limits {
            workers: WORKERS,
            max_dirs: MAX_DIRS,
            max_wall: MAX_WALL,
            max_depth: MAX_DEPTH,
        };
        let mut tree = TreeBuilder::default();
        let r = walk(
            c,
            &job.addr,
            &job.path,
            &limits,
            skip_rule,
            &job.progress,
            || job.should_stop(),
            |f| tree.visit(f),
        )
        .await;
        let result = match r {
            Ok(partial) => {
                let tree = tree.build();
                ps4upload_core::clog!(
                    Info,
                    "disk-usage",
                    "{} on {}: {} folders, {} files, {} bytes, {} skipped{}",
                    job.path,
                    job.addr,
                    tree.dirs + 1,
                    tree.files,
                    tree.bytes,
                    tree.skipped,
                    partial
                        .map(|p| format!(" (partial: {p})"))
                        .unwrap_or_default()
                );
                // Measured anyway: Files shows these sizes too (folder_sizes.rs).
                sizes.from_space_walk(
                    &job.addr,
                    &job.path,
                    &tree,
                    partial.is_some(),
                    crate::logs::now_ms(),
                );
                Ok(Done {
                    key: "tree",
                    json: serde_json::to_string(&tree).unwrap_or_else(|_| "null".into()),
                    partial,
                })
            }
            Err(e) => Err(ps4upload_ava1::classify(&e).message),
        };
        job.finish(result);
    });
    scan.status()
}

/// `GET /api/ps4/disk-usage/{id}`
pub async fn status(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.scans.find(KIND, &id) {
        Some(s) => s.status(),
        None => unknown(),
    }
}

/// `POST /api/ps4/disk-usage/{id}/cancel`
pub async fn cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.scans.find(KIND, &id) {
        Some(s) => {
            s.cancel();
            s.status()
        }
        None => unknown(),
    }
}

/// A tree from folders told by hand (tests).
#[cfg(test)]
pub(crate) fn test_tree(entries: Vec<(usize, Option<usize>, &str, Listing)>) -> DuDir {
    let mut t = TreeBuilder::default();
    for (idx, parent, name, listing) in entries {
        t.visit(Folder {
            idx,
            parent,
            name,
            path: name,
            depth: 0,
            listing,
        });
    }
    t.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::Entry;
    use ps4upload_ava1::gen;

    fn file(name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            kind: gen::ENTRY_FILE,
            size,
            mtime: 0,
        }
    }

    #[test]
    fn system_folders_are_left_out() {
        for p in [
            "/dev",
            "/dev/x",
            "/mnt/sandbox/CUSA00001_000",
            "/data/ps4upload/ava",
        ] {
            assert_eq!(skip_rule(p), Some("system"), "{p}");
        }
        for p in ["/data", "/user", "/mnt/usb0", "/devices", "/data/ps4upload"] {
            assert_eq!(skip_rule(p), None, "{p}");
        }
    }

    #[test]
    fn totals_add_up_largest_first() {
        let root_files = [file("small", 1), file("big", 100)];
        let a_files: Vec<Entry> = (0..25).map(|i| file(&format!("f{i:02}"), i)).collect();
        let tree = test_tree(vec![
            (0, None, "data", Listing::Listed(&root_files)),
            (1, Some(0), "a", Listing::Listed(&a_files)),
            (2, Some(0), "locked", Listing::Skipped("unreadable")),
            (3, Some(1), "deep", Listing::Listed(&[])),
        ]);
        let a_total: u64 = (0..25).sum();
        assert_eq!(tree.bytes, 101 + a_total);
        assert_eq!(tree.files, 27);
        assert_eq!(tree.dirs, 3);
        assert_eq!(tree.skipped, 1);
        assert_eq!(tree.top_files[0].name, "big");
        assert_eq!(tree.children[0].name, "a");
        assert_eq!(tree.children[1].note, Some("unreadable"));
        let a = &tree.children[0];
        assert_eq!(a.top_files.len(), TOP_FILES);
        assert_eq!(a.top_files[0].name, "f24");
        assert_eq!(a.more_files, 5);
        assert_eq!(a.more_bytes, (0..5).sum::<u64>());
        assert_eq!(a.children.len(), 1);
    }
}
