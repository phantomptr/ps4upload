//! Network sources: the user's own servers (SMB, FTP, FTPS, SFTP, WebDAV) and cloud drives
//! ([`cloud`], read only) as places to browse for packages, read through one interface.
//!
//! A file on a saved server travels as a `remote://<source-id>/<path>` string (see [`path`]).
//! The engine resolves it against the saved sources ([`store`]) and reads it through
//! [`RemoteFs`]: listing for the app's browser and the library scan, positioned reads for Stream
//! & install (the package server serves it to the PS4 piece by piece) and for uploads to the PS4.
//! Reads, and one write: a rename (`RemoteFs::rename`, Library's Rename of package files), only
//! on a source whose owner turned on "allow renaming", and never onto a name already taken.

pub mod api;
pub mod cloud;
#[cfg(test)]
pub(crate) mod contract;
pub mod fetch;
pub mod ftp_fs;
// Only these can ask for an acknowledgement now.
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod ftp_read_tests;
pub mod hints;
pub mod host_key;
mod http_digest;
#[cfg(test)]
mod many_files_tests;
pub(crate) mod name_bytes;
pub mod nfs_fs;
pub mod path;
pub mod pool;
pub mod rename;
pub mod sftp_fs;
pub mod smb_fs;
pub mod store;
pub mod stream;
pub(crate) mod typed_host;
pub mod webdav_fs;

#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

use serde::Serialize;

/// Most entries one listing call returns; the rest follow through `next_cursor`.
pub const PAGE: usize = 200;

/// How long a folder's listing is kept for the pages after its first one.
const PAGES_KEEP: std::time::Duration = std::time::Duration::from_secs(60);

/// The paging of a backend that lists a folder whole (FTP, SFTP, SMB, WebDAV): the first page
/// lists it and keeps the listing, and the pages after it (asked with a cursor) are cut from
/// that. Kept for one folder, for [`PAGES_KEEP`], until its last page is handed out.
#[derive(Default)]
pub(crate) struct Pages(std::sync::Mutex<Option<KeptListing>>);

type KeptListing = (String, std::time::Instant, Arc<Vec<Entry>>);

impl Pages {
    pub(crate) async fn page<F, Fut>(
        &self,
        path: &str,
        cursor: Option<String>,
        list: F,
    ) -> Result<Page, RemoteError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Vec<Entry>, RemoteError>>,
    {
        let from = cursor.and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
        let kept = (from > 0)
            .then(|| {
                let g = self.0.lock().unwrap_or_else(|e| e.into_inner());
                g.as_ref()
                    .filter(|(p, at, _)| p == path && at.elapsed() < PAGES_KEEP)
                    .map(|(_, _, all)| Arc::clone(all))
            })
            .flatten();
        let all = match kept {
            Some(all) => all,
            None => {
                let all = Arc::new(list().await?);
                *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((
                    path.to_string(),
                    std::time::Instant::now(),
                    Arc::clone(&all),
                ));
                all
            }
        };
        let from = from.min(all.len());
        let to = (from + PAGE).min(all.len());
        if to >= all.len() {
            let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if g.as_ref().is_some_and(|(_, _, a)| Arc::ptr_eq(a, &all)) {
                *g = None;
            }
        }
        Ok(Page {
            entries: all[from..to].to_vec(),
            next_cursor: (to < all.len()).then(|| to.to_string()),
        })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("{0}")]
    BadPath(String),
    #[error("The source '{0}' no longer exists")]
    UnknownConnection(String),
    #[error("Sign-in failed: {0}")]
    Auth(String),
    #[error("Can't reach {0}")]
    Unreachable(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Io(String),
    /// The server (or this protocol) cannot do what was asked.
    #[error("{0}")]
    Unsupported(String),
    /// A rename would replace something already there.
    #[error("{0}")]
    Exists(String),
    /// A cloud drive's own refusals, by the code the app translates. Never worth another try right
    /// away: it would only use up the service's limits.
    #[error("{text}")]
    Cloud { code: &'static str, text: String },
    /// The server's identity (SFTP host key, FTPS certificate) is not the one the user accepted.
    #[error("Sign-in failed: {}", if *changed { "the server's key has changed since you last connected" } else { "unknown server key — accept it to connect" })]
    HostKey { fingerprint: String, changed: bool },
}

impl RemoteError {
    /// One word for what it is, with none of its text: that can name a file or a folder.
    pub fn code(&self) -> &'static str {
        match self {
            RemoteError::BadPath(_) => "bad_path",
            RemoteError::UnknownConnection(_) => "unknown_connection",
            RemoteError::Auth(_) => "auth_failed",
            RemoteError::Unreachable(_) => "not_reachable",
            RemoteError::NotFound(_) => "not_found",
            RemoteError::Io(_) => "io",
            RemoteError::Exists(_) => "exists",
            RemoteError::Unsupported(_) => "unsupported",
            RemoteError::Cloud { code, .. } => code,
            RemoteError::HostKey { .. } => "host_key",
        }
    }
}

#[allow(clippy::double_must_use)] // async_trait expands to a must_use future
#[async_trait::async_trait]
pub trait RemoteFile: Send + Sync {
    fn size(&self) -> u64;
    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError>;
    /// The session the file was opened on broke: [`RemoteFs::let_go`] for it.
    async fn let_go(&self) {}
}

#[allow(clippy::double_must_use)] // async_trait expands to a must_use future
#[async_trait::async_trait]
pub trait RemoteFs: Send + Sync {
    /// SFTP/FTP: the folder the server signed in to, as a server path.
    fn login_dir(&self) -> Option<String> {
        None
    }
    async fn list(&self, path: &str, cursor: Option<String>) -> Result<Page, RemoteError>;
    /// The person asked for the folder `path` anew: a listing kept to save requests is not used
    /// for it.
    async fn forget_listing(&self, _path: &str) {}
    /// Whether the connection can really be used from `start` (the Test button).
    async fn check(&self, start: &str) -> Result<(), RemoteError> {
        self.list(start, None).await.map(|_| ())
    }
    /// The folder `path`, or with `below` also one under it, when its last listing had lines that
    /// could not be read: files may be missing from what was listed, so a copy is not whole.
    fn unread_in(&self, _path: &str, _below: bool) -> Option<String> {
        None
    }
    /// Forgets what [`Self::unread_in`] knows of `path` and what is under it, before all of it is
    /// listed again: a folder that is gone since then is never listed, and would stay noted.
    fn forget_unread(&self, _path: &str) {}
    async fn stat(&self, path: &str) -> Result<Entry, RemoteError>;
    /// When the file was last changed (Unix seconds), asked by itself: for a listing that did not
    /// say. None when it has none; `Unsupported` from a server that never tells.
    async fn modified(&self, _path: &str) -> Result<Option<i64>, RemoteError> {
        Ok(None)
    }
    async fn open(&self, path: &str) -> Result<Arc<dyn RemoteFile>, RemoteError>;
    /// [`Self::open`] for a file a listing just gave `size` bytes to, without a question of its
    /// own about that first where the protocol can tell while it reads: for a small file that
    /// question takes as long as the read. The first read then checks it, and ends with
    /// [`not_as_listed`] when the file is another size.
    async fn open_listed(
        &self,
        path: &str,
        _size: u64,
    ) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        self.open(path).await
    }
    /// Whether a file opened on this session is still open and has connections of it.
    fn in_use(&self) -> bool {
        false
    }
    /// This session broke and a new one takes its place: closes the connections it keeps, also
    /// those of files still open on it, as soon as nothing goes over them.
    async fn let_go(&self) {}
    /// Every regular file under `path`, as (path relative to `path`, entry), capped at `limit`.
    async fn walk(&self, path: &str, limit: usize) -> Result<Vec<(String, Entry)>, RemoteError> {
        let never = std::sync::atomic::AtomicBool::new(false);
        self.walk_until(path, limit, &never).await
    }

    /// [`Self::walk`], ending with [`walk_cancelled`] between folders once `cancel` is set.
    async fn walk_until(
        &self,
        path: &str,
        limit: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<(String, Entry)>, RemoteError>;

    /// Renames a file within the server. Never replaces anything: when `to` is already there it
    /// fails with [`RemoteError::Exists`] and both stay as they were.
    async fn rename(&self, from: &str, _to: &str) -> Result<(), RemoteError> {
        Err(RemoteError::Unsupported(format!(
            "this server cannot rename {from}"
        )))
    }

    // ── Writes for save backups sent to a server (saves_server.rs) ──

    /// Creates one folder (its parent must exist). A folder already there is success; a file by
    /// that name is [`RemoteError::Exists`].
    async fn create_dir(&self, path: &str) -> Result<(), RemoteError> {
        Err(RemoteError::Unsupported(format!(
            "this server cannot create {path}"
        )))
    }

    /// Writes `data` as the file `path`, creating it or replacing one already there. Callers
    /// write under a temporary name and rename it into place.
    async fn put_bytes(&self, path: &str, _data: &[u8]) -> Result<(), RemoteError> {
        Err(RemoteError::Unsupported(format!(
            "this server cannot write {path}"
        )))
    }

    /// Writes the file `local` (on this computer) as `path`, as [`Self::put_bytes`] does, and
    /// returns the bytes sent. The servers send it a piece at a time, so a large save image is
    /// never held whole in memory; only this fallback reads it whole.
    async fn put_file(&self, path: &str, local: &std::path::Path) -> Result<u64, RemoteError> {
        let data = tokio::fs::read(local)
            .await
            .map_err(|e| local_read_error(local, &e))?;
        self.put_bytes(path, &data).await?;
        Ok(data.len() as u64)
    }

    /// Removes one file.
    async fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        Err(RemoteError::Unsupported(format!(
            "this server cannot remove {path}"
        )))
    }
}

/// A file on this computer that could not be read for [`RemoteFs::put_file`].
pub(crate) fn local_read_error(local: &std::path::Path, e: &std::io::Error) -> RemoteError {
    RemoteError::Io(format!("{}: {e}", local.display()))
}

/// How long writing a whole file of `len` bytes may take: its size at a slow 100 kB/s, at least
/// 30 s.
pub(crate) fn write_limit(len: u64) -> std::time::Duration {
    std::time::Duration::from_secs(30 + len / 100_000)
}

/// Every folder from the top down to `dir` (each made when missing): `a/b/c` makes `a`, `a/b`
/// and `a/b/c`.
pub(crate) async fn create_dir_all(fs: &dyn RemoteFs, dir: &str) -> Result<(), RemoteError> {
    let mut at = String::new();
    for part in dir.split('/').filter(|p| !p.is_empty()) {
        at.push('/');
        at.push_str(part);
        fs.create_dir(&at).await?;
    }
    Ok(())
}

/// Folders one walk goes into at most, and how deep. A server's folders are its own to invent
/// (a link back up, a share that lists itself, a hostile one that never ends): without these a
/// walk of folders that hold no files never reached the file limit and never ended.
pub(crate) const WALK_MAX_FOLDERS: usize = 50_000;
pub(crate) const WALK_MAX_DEPTH: usize = 64;

/// Counts the folders of one walk.
#[derive(Default)]
pub(crate) struct WalkBounds {
    folders: usize,
}

impl WalkBounds {
    /// Called for each folder about to be listed (`rel`: its path under the walk's start, ""
    /// for the start itself).
    pub(crate) fn enter(&mut self, rel: &str) -> Result<(), RemoteError> {
        self.folders += 1;
        if self.folders > WALK_MAX_FOLDERS {
            return Err(RemoteError::Io(format!(
                "this folder holds more than {WALK_MAX_FOLDERS} folders: pick a smaller one"
            )));
        }
        if rel.split('/').filter(|s| !s.is_empty()).count() > WALK_MAX_DEPTH {
            return Err(RemoteError::Io(format!(
                "folders more than {WALK_MAX_DEPTH} deep (a folder that leads back into itself?): \
                 {rel}"
            )));
        }
        Ok(())
    }
}

/// Refuses a copy of the folder `path`, listed just before (with `below`, every folder under it
/// too), when some of what the server listed could not be read.
pub(crate) fn listed_whole(fs: &dyn RemoteFs, path: &str, below: bool) -> Result<(), RemoteError> {
    match fs.unread_in(path, below) {
        None => Ok(()),
        Some(folder) => Err(RemoteError::Unsupported(format!(
            "part of the server's list of {folder} could not be read, so files would be missing \
             from the copy: nothing was copied. Add this server another way, for example as SMB \
             or SFTP"
        ))),
    }
}

/// A file that is not the size its folder listed: it changed, or the server listed something else, as
/// for a link. The upload sends as many bytes as were listed, so it would arrive cut short and count
/// as done. Not worth another try, so not an [`RemoteError::Io`].
pub(crate) fn not_as_listed(path: &str, now: u64, listed: u64) -> RemoteError {
    RemoteError::Unsupported(format!(
        "{path} is {now} bytes, but the server listed it as {listed}: it changed, try again"
    ))
}

/// What a walk ends with when told to stop.
pub(crate) fn walk_cancelled() -> RemoteError {
    RemoteError::Io("cancelled".to_string())
}

/// Milliseconds since the epoch.
pub(crate) fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// A fresh, empty folder for one test, under the OS temp folder.
#[cfg(test)]
pub(crate) fn test_dir(tag: &str) -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = crate::test_tmp::temp_path(format!(
        "ps4upload-sources-{tag}-{}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst),
        now_ms()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[cfg(test)]
/// An in-memory tree standing in for a server in tests. Folders are implied by file paths.
pub(crate) struct MemFs {
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    fail_reads: Arc<AtomicUsize>,
    fail_lists: AtomicUsize,
    fail_writes: AtomicUsize,
    lose_renames: AtomicUsize,
    /// What [`RemoteFs::modified`] answers, and how often it was asked. 0: it never tells; and
    /// never for a file called `none.bin`.
    pub dated: Arc<(std::sync::atomic::AtomicI64, AtomicUsize)>,
}

#[cfg(test)]
impl MemFs {
    pub fn new(files: &[(&str, &[u8])]) -> Self {
        let map = files.iter().map(|(p, b)| (normal(p), b.to_vec())).collect();
        Self {
            files: Arc::new(Mutex::new(map)),
            fail_reads: Arc::new(AtomicUsize::new(0)),
            fail_lists: AtomicUsize::new(0),
            fail_writes: AtomicUsize::new(0),
            lose_renames: AtomicUsize::new(0),
            dated: Arc::default(),
        }
    }

    /// The next `n` writes or removals fail as a dropped connection would.
    pub fn fail_next_writes(&self, n: usize) {
        self.fail_writes.store(n, Ordering::SeqCst);
    }

    /// The next rename is done, and its answer lost with the connection.
    pub fn lose_next_rename(&self) {
        self.lose_renames.store(1, Ordering::SeqCst);
    }

    /// Whether `left` still had one to use up.
    #[allow(deprecated)]
    fn takes(left: &AtomicUsize) -> bool {
        left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    /// The next `n` listings fail as a dropped connection would.
    pub fn fail_next_lists(&self, n: usize) {
        self.fail_lists.store(n, Ordering::SeqCst);
    }

    /// Adds (or replaces) files; tests sharing one server each add their own.
    pub fn add(&self, files: &[(&str, &[u8])]) {
        let mut map = self.files.lock().unwrap();
        for (p, b) in files {
            map.insert(normal(p), b.to_vec());
        }
    }

    /// The next `n` reads fail as a dropped connection would.
    pub fn fail_next_reads(&self, n: usize) {
        self.fail_reads.store(n, Ordering::SeqCst);
    }

    fn children(&self, dir: &str) -> Vec<Entry> {
        let prefix = if dir == "/" {
            "/".to_string()
        } else {
            format!("{dir}/")
        };
        let files = self.files.lock().unwrap();
        let mut out: BTreeMap<String, Entry> = BTreeMap::new();
        for (p, b) in files.range(prefix.clone()..) {
            let Some(rest) = p.strip_prefix(&prefix) else {
                break;
            };
            match rest.split_once('/') {
                Some((d, _)) => {
                    out.entry(d.to_string()).or_insert(Entry {
                        name: d.to_string(),
                        is_dir: true,
                        size: 0,
                        mtime: None,
                    });
                }
                None => {
                    out.insert(
                        rest.to_string(),
                        Entry {
                            name: rest.to_string(),
                            is_dir: false,
                            size: b.len() as u64,
                            mtime: None,
                        },
                    );
                }
            }
        }
        out.into_values().collect()
    }

    fn is_dir(&self, dir: &str) -> bool {
        dir == "/" || !self.children(dir).is_empty()
    }
}

#[cfg(test)]
fn normal(p: &str) -> String {
    let segs: Vec<&str> = p
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    format!("/{}", segs.join("/"))
}

#[cfg(test)]
struct MemFile {
    bytes: Vec<u8>,
    fail_reads: Arc<AtomicUsize>,
}

#[cfg(test)]
#[async_trait::async_trait]
impl RemoteFile for MemFile {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        #[allow(deprecated)]
        if self
            .fail_reads
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(RemoteError::Io("connection reset".into()));
        }
        let start = (offset as usize).min(self.bytes.len());
        let end = (start + len as usize).min(self.bytes.len());
        Ok(self.bytes[start..end].to_vec())
    }
}

#[cfg(test)]
#[async_trait::async_trait]
impl RemoteFs for MemFs {
    async fn modified(&self, path: &str) -> Result<Option<i64>, RemoteError> {
        self.dated.1.fetch_add(1, Ordering::SeqCst);
        match self.dated.0.load(Ordering::SeqCst) {
            0 => Err(RemoteError::Unsupported("no dates".into())),
            t => Ok(Some(t).filter(|_| !path.ends_with("/none.bin"))),
        }
    }

    fn login_dir(&self) -> Option<String> {
        Some("/home/me".into())
    }

    async fn list(&self, path: &str, cursor: Option<String>) -> Result<Page, RemoteError> {
        #[allow(deprecated)]
        if self
            .fail_lists
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(RemoteError::Io("connection reset".into()));
        }
        let dir = normal(path);
        if !self.is_dir(&dir) {
            return Err(RemoteError::NotFound(format!("{dir} not found")));
        }
        let all = self.children(&dir);
        let from = cursor.and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
        let to = (from + PAGE).min(all.len());
        Ok(Page {
            entries: all[from.min(to)..to].to_vec(),
            next_cursor: (to < all.len()).then(|| to.to_string()),
        })
    }

    async fn stat(&self, path: &str) -> Result<Entry, RemoteError> {
        let p = normal(path);
        let name = p.rsplit('/').next().unwrap_or("").to_string();
        if let Some(b) = self.files.lock().unwrap().get(&p) {
            return Ok(Entry {
                name,
                is_dir: false,
                size: b.len() as u64,
                mtime: None,
            });
        }
        if self.is_dir(&p) {
            return Ok(Entry {
                name,
                is_dir: true,
                size: 0,
                mtime: None,
            });
        }
        Err(RemoteError::NotFound(format!("{p} not found")))
    }

    async fn open(&self, path: &str) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        let p = normal(path);
        let bytes = self
            .files
            .lock()
            .unwrap()
            .get(&p)
            .cloned()
            .ok_or_else(|| RemoteError::NotFound(format!("{p} not found")))?;
        Ok(Arc::new(MemFile {
            bytes,
            fail_reads: Arc::clone(&self.fail_reads),
        }))
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let (from, to) = (normal(from), normal(to));
        let mut files = self.files.lock().unwrap();
        if files.contains_key(&to) {
            return Err(RemoteError::Exists(format!("{to} already exists")));
        }
        let bytes = files
            .remove(&from)
            .ok_or_else(|| RemoteError::NotFound(format!("{from} not found")))?;
        files.insert(to, bytes);
        if Self::takes(&self.lose_renames) {
            return Err(RemoteError::Io("connection reset".into()));
        }
        Ok(())
    }

    /// Folders are implied by the files in them: making one is always fine (unless a file has
    /// that name).
    async fn create_dir(&self, path: &str) -> Result<(), RemoteError> {
        let p = normal(path);
        if self.files.lock().unwrap().contains_key(&p) {
            return Err(RemoteError::Exists(format!("{p} is a file")));
        }
        Ok(())
    }

    async fn put_bytes(&self, path: &str, data: &[u8]) -> Result<(), RemoteError> {
        if Self::takes(&self.fail_writes) {
            return Err(RemoteError::Io("connection reset".into()));
        }
        self.files
            .lock()
            .unwrap()
            .insert(normal(path), data.to_vec());
        Ok(())
    }

    async fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        if Self::takes(&self.fail_writes) {
            return Err(RemoteError::Io("connection reset".into()));
        }
        let p = normal(path);
        self.files
            .lock()
            .unwrap()
            .remove(&p)
            .map(|_| ())
            .ok_or_else(|| RemoteError::NotFound(format!("{p} not found")))
    }

    async fn walk_until(
        &self,
        path: &str,
        limit: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<(String, Entry)>, RemoteError> {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(walk_cancelled());
        }
        let dir = normal(path);
        let prefix = if dir == "/" {
            "/".to_string()
        } else {
            format!("{dir}/")
        };
        let files = self.files.lock().unwrap();
        Ok(files
            .range(prefix.clone()..)
            .take_while(|(p, _)| p.starts_with(&prefix))
            .take(limit)
            .map(|(p, b)| {
                let rel = p[prefix.len()..].to_string();
                let name = rel.rsplit('/').next().unwrap_or("").to_string();
                (
                    rel,
                    Entry {
                        name,
                        is_dir: false,
                        size: b.len() as u64,
                        mtime: None,
                    },
                )
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_stops_at_too_many_or_too_deep_folders() {
        let mut b = WalkBounds::default();
        assert!(b.enter("").is_ok());
        assert!(b.enter(&vec!["d"; WALK_MAX_DEPTH].join("/")).is_ok());
        let deep = b.enter(&vec!["d"; WALK_MAX_DEPTH + 1].join("/"));
        assert!(matches!(deep, Err(RemoteError::Io(m)) if m.contains("deep")));
        let mut b = WalkBounds::default();
        for _ in 0..WALK_MAX_FOLDERS {
            b.enter("a").unwrap();
        }
        assert!(matches!(b.enter("a"), Err(RemoteError::Io(m)) if m.contains("folders")));
    }

    #[tokio::test]
    async fn pages_after_the_first_are_cut_from_one_listing() {
        let pages = Pages::default();
        let calls = AtomicUsize::new(0);
        let listing = || async {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok((0..450)
                .map(|i| Entry {
                    name: format!("f{i:03}"),
                    is_dir: false,
                    size: 1,
                    mtime: None,
                })
                .collect::<Vec<_>>())
        };
        let p1 = pages.page("/big", None, listing).await.unwrap();
        let p2 = pages.page("/big", p1.next_cursor, listing).await.unwrap();
        let p3 = pages.page("/big", p2.next_cursor, listing).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            (p1.entries.len(), p2.entries.len(), p3.entries.len()),
            (PAGE, PAGE, 50)
        );
        assert_eq!(p2.entries[0].name, "f200");
        assert!(p3.next_cursor.is_none());
        let again = pages.page("/big", None, listing).await.unwrap();
        pages
            .page("/other", again.next_cursor, listing)
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn memfs_meets_the_contract() {
        let fs = MemFs::new(&[("/g/a.bin", b"0123456789abcdefXYZ"), ("/g/sub/b", b"x")]);
        contract::check(&fs, "/g").await;
    }

    #[tokio::test]
    async fn memfs_can_fail_reads_for_retry_tests() {
        let fs = MemFs::new(&[("/a", b"xy")]);
        let f = fs.open("/a").await.unwrap();
        fs.fail_next_reads(1);
        assert!(f.read_at(0, 2).await.is_err());
        assert_eq!(f.read_at(0, 2).await.unwrap(), b"xy");
    }
}
