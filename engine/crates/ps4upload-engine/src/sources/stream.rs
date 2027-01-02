//! A file or folder on a saved source sent straight to a PS4: the bytes are read from the server
//! and go out as an ordinary upload job as they arrive, so nothing is copied to this computer
//! first (`POST /api/transfers` with a `remote://` src). Resume, pause, cancel and the read-back
//! are the upload's own: the same job id again sends only what the PS4 does not hold yet.
//!
//! A read the network interrupted is tried again with a new sign-in ([`super::pool::retrying`]);
//! a server that stays away ends the upload as [`SERVER`], and a retry goes on from there.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ava1::send::Progress;
use ava1::source::{ReadAt, Source, SourceMeta};
use ps4upload_ava1::upload::{upload_from, Tuning, UploadError, Uploaded, NAMES_MADE_UP};
use ps4upload_ava1::Client;
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::pool::{self, Remote};
use super::store::Protocol;
use super::{api, path, Entry, RemoteError, RemoteFile, WalkBounds};

/// The most one read from the server asks for; what a reader did not ask for yet is kept for its
/// next read.
const READ: usize = 4 << 20;

/// Files up to this size are opened by their listing's word ([`super::RemoteFs::open_listed`]). The
/// bigger ones do not notice one more question.
const SMALL_FILE: u64 = 1 << 20;

/// The server could not be read: it is away, or the file is.
pub const SERVER: &str = "source_server";

fn fail(reason: &'static str, message: impl Into<String>) -> UploadError {
    UploadError {
        reason,
        message: message.into(),
        source: None,
    }
}

/// A folder on a saved source as an AVA1 sender's source.
struct Server {
    remote: Arc<Remote>,
    connection: String,
    /// The folder on the server, without a slash at its end.
    root: String,
    /// The server is SMB: names it made up end the walk.
    smb: bool,
    rt: Handle,
    /// Bumped by `close`: what was opened before it fails at once.
    epoch: watch::Sender<u64>,
    cancel: Arc<AtomicBool>,
    bounds: Mutex<WalkBounds>,
    /// The first failure, for the upload's own words.
    fault: Mutex<Option<(&'static str, String)>>,
    /// Each file's size as it was listed: what the upload is planned with.
    sizes: Mutex<HashMap<String, u64>>,
}

impl Server {
    fn listed(&self, rel: &str, m: &SourceMeta) {
        if !m.is_dir {
            let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
            sizes.insert(rel.to_string(), m.size);
        }
    }

    fn full(&self, rel: &str) -> String {
        match (self.root.as_str(), rel) {
            ("", "") => "/".to_string(),
            (root, "") => root.to_string(),
            (root, rel) => format!("{root}/{rel}"),
        }
    }

    fn note(&self, reason: &'static str, message: String) -> io::Error {
        self.fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| (reason, message.clone()));
        io::Error::other(message)
    }

    /// Runs a server call from a reader thread; `close` ends it.
    fn block<T>(
        &self,
        epoch: u64,
        call: impl std::future::Future<Output = Result<T, RemoteError>>,
    ) -> io::Result<T> {
        let mut closed = self.epoch.subscribe();
        let done = self.rt.block_on(async {
            tokio::select! {
                r = call => Some(r),
                _ = closed.wait_for(|e| *e != epoch) => None,
            }
        });
        match done {
            Some(Ok(v)) => Ok(v),
            Some(Err(e)) if !self.cancel.load(Ordering::Relaxed) => {
                Err(self.note(SERVER, api::error_with_hint(&e)))
            }
            _ => Err(io::Error::other("stopped")),
        }
    }

    fn now(&self) -> u64 {
        *self.epoch.borrow()
    }

    /// The dates a listing of `dir` left out, asked for one by one: an upload that goes on later
    /// knows by its date that a file is still the same, and would join two of one size otherwise.
    /// Only for files that are sent in pieces. A server that never tells is not asked again.
    async fn dates(
        fs: &dyn super::RemoteFs,
        dir: &str,
        entries: &mut [Entry],
        cancel: &AtomicBool,
    ) -> Result<(), RemoteError> {
        for e in entries {
            if e.is_dir || e.mtime.is_some() || e.size <= SMALL_FILE {
                continue;
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let at = format!("{}/{}", dir.trim_end_matches('/'), e.name);
            match fs.modified(&at).await {
                Ok(t) => e.mtime = t,
                Err(RemoteError::Unsupported(_)) => break,
                // As if the list itself had broken off: without its date the file would start over.
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn meta(e: &Entry) -> SourceMeta {
        SourceMeta {
            size: if e.is_dir { 0 } else { e.size },
            mtime: e.mtime.unwrap_or(0).max(0) as u64,
            mode: if e.is_dir { 0o755 } else { 0o644 },
            is_dir: e.is_dir,
        }
    }
}

fn join_rel(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_string()
    } else {
        format!("{rel}/{name}")
    }
}

/// The trait object the sender holds.
struct Shared(Arc<Server>);

impl Source for Shared {
    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadAt>> {
        let s = &self.0;
        let at = s.full(rel);
        let epoch = s.now();
        let listed = s
            .sizes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(rel)
            .copied();
        let small = listed.filter(|n| (1..=SMALL_FILE).contains(n));
        let file = s.block(epoch, async {
            s.remote
                .pool
                .with_fs(&s.remote.store, &s.connection, |fs| {
                    let at = at.clone();
                    async move {
                        match small {
                            Some(size) => fs.open_listed(&at, size).await,
                            None => fs.open(&at).await,
                        }
                    }
                })
                .await
        })?;
        if let Some(listed) = listed.filter(|n| *n != file.size()) {
            let e = super::not_as_listed(rel, file.size(), listed);
            return Err(s.note(SERVER, e.to_string()));
        }
        let file = pool::retrying(
            s.remote.pool.clone(),
            s.remote.store.clone(),
            s.connection.clone(),
            at,
            file,
            pool::Backoff::standard(),
        );
        Ok(Box::new(Reader {
            server: s.clone(),
            file,
            epoch,
            held: (0, Vec::new()),
            ahead: None,
        }))
    }

    fn list(&self, rel: &str) -> io::Result<Vec<(String, SourceMeta)>> {
        let s = &self.0;
        s.bounds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enter(rel)
            .map_err(|e| s.note(SERVER, e.to_string()))?;
        let (at, epoch, cancel) = (s.full(rel), s.now(), &*s.cancel);
        let mut out: Vec<(String, SourceMeta)> = Vec::new();
        let mut cursor = None;
        loop {
            if s.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::other("stopped"));
            }
            let page = s.block(epoch, async {
                s.remote
                    .pool
                    .with_fs(&s.remote.store, &s.connection, |fs| {
                        let (at, cursor) = (at.clone(), cursor.clone());
                        async move {
                            let mut page = fs.list(&at, cursor).await?;
                            super::listed_whole(&*fs, &at, false)?;
                            Server::dates(&*fs, &at, &mut page.entries, cancel).await?;
                            Ok(page)
                        }
                    })
                    .await
            })?;
            for e in &page.entries {
                path::join("", &e.name).map_err(|e| s.note(SERVER, e.to_string()))?;
                let m = Server::meta(e);
                s.listed(&join_rel(rel, &e.name), &m);
                out.push((e.name.clone(), m));
            }
            match page.next_cursor {
                Some(next) if cursor.as_ref() != Some(&next) => cursor = Some(next),
                _ => break,
            }
        }
        if s.smb {
            let names = out.iter().map(|(n, _)| n.as_str());
            if let Some(m) = ps4upload_ava1::upload::names_made_up(names, &at) {
                return Err(s.note(NAMES_MADE_UP, m));
            }
        }
        Ok(out)
    }

    fn stat(&self, rel: &str) -> io::Result<SourceMeta> {
        let s = &self.0;
        let (at, cancel) = (s.full(rel), &*s.cancel);
        let e = s.block(s.now(), async {
            s.remote
                .pool
                .with_fs(&s.remote.store, &s.connection, |fs| {
                    let at = at.clone();
                    async move {
                        let mut e = fs.stat(&at).await?;
                        let dir = at
                            .trim_end_matches('/')
                            .rsplit_once('/')
                            .map_or("", |d| d.0);
                        Server::dates(&*fs, dir, std::slice::from_mut(&mut e), cancel).await?;
                        Ok(e)
                    }
                })
                .await
        })?;
        let m = Server::meta(&e);
        s.listed(rel, &m);
        Ok(m)
    }

    fn close(&self) {
        self.0.epoch.send_modify(|e| *e += 1);
    }
}

struct Reader {
    server: Arc<Server>,
    file: Arc<dyn RemoteFile>,
    epoch: u64,
    /// What the last read brought: where it starts, and the bytes.
    held: (u64, Vec<u8>),
    /// The piece after it, read while the PS4 takes `held`.
    ahead: Option<Ahead>,
}

/// A read on its way, stopped when nobody wants it any more.
struct Ahead {
    from: u64,
    task: tokio::task::JoinHandle<Result<Vec<u8>, RemoteError>>,
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ReadAt for Reader {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        let size = self.file.size();
        if buf.is_empty() || off >= size {
            return Ok(0);
        }
        let held_end = self.held.0 + self.held.1.len() as u64;
        if off < self.held.0 || off >= held_end {
            let piece = READ.max(buf.len()) as u64;
            let got = match self.ahead.take().filter(|a| a.from == off) {
                Some(mut a) => self.server.block(self.epoch, async {
                    (&mut a.task)
                        .await
                        .unwrap_or_else(|e| Err(RemoteError::Io(e.to_string())))
                })?,
                None => self
                    .server
                    .block(self.epoch, self.file.read_at(off, piece.min(size - off)))?,
            };
            if got.is_empty() {
                let m = format!("a file on the server ended at {off} of {size} bytes");
                return Err(self.server.note(SERVER, m));
            }
            // Read front to back: the next piece is asked for now, not when this one is used up.
            let next = off + got.len() as u64;
            if off == held_end && next < size {
                let file = self.file.clone();
                let want = piece.min(size - next);
                self.ahead = Some(Ahead {
                    from: next,
                    task: self
                        .server
                        .rt
                        .spawn(async move { file.read_at(next, want).await }),
                });
            }
            self.held = (off, got);
        }
        let (start, bytes) = &self.held;
        let from = &bytes[(off - start) as usize..];
        let n = from.len().min(buf.len());
        buf[..n].copy_from_slice(&from[..n]);
        Ok(n)
    }
}

/// Sends `src` (`remote://<source>/<file or folder>`) into the PS4 folder `dest_dir` as upload
/// job `job_id`. `progress` and `cancel` are the caller's; reuse `job_id` to resume.
#[allow(clippy::too_many_arguments)]
pub async fn send(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    src: &str,
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    let wrong = |e: RemoteError| fail(SERVER, api::error_with_hint(&e));
    let at = path::parse(src).map_err(wrong)?;
    let remote = pool::global().map_err(wrong)?;
    let is_dir = api::stat(src).await.map_err(wrong)?.is_dir;
    let (parent, name) = at.path.rsplit_once('/').unwrap_or(("", &at.path));
    if name.is_empty() {
        return Err(fail(SERVER, "pick a file or a folder on the server"));
    }
    let smb = remote
        .store
        .get(&at.connection_id)
        .is_some_and(|(c, _)| c.protocol == Protocol::Smb);
    let server = Arc::new(Server {
        remote,
        connection: at.connection_id.clone(),
        root: if is_dir { at.path.as_str() } else { parent }.to_string(),
        smb,
        rt: Handle::current(),
        epoch: watch::Sender::new(0),
        cancel: cancel.clone(),
        bounds: Mutex::default(),
        fault: Mutex::default(),
        sizes: Mutex::default(),
    });
    let source: Arc<dyn Source> = Arc::new(Shared(server.clone()));
    upload_from(
        client,
        console,
        job_id,
        source,
        (name, is_dir),
        dest_dir,
        progress,
        cancel.clone(),
        tuning,
    )
    .await
    .map_err(|e| {
        let fault = server.fault.lock().unwrap_or_else(|e| e.into_inner());
        match &*fault {
            _ if cancel.load(Ordering::Relaxed) => fail("cancelled", "cancelled"),
            Some((reason, m)) if e.reason == "source" => {
                fail(reason, format!("reading from the server: {m}"))
            }
            _ => e,
        }
    })
}

/// The folder `root` of a saved source, as an upload reads it.
#[cfg(test)]
pub(super) fn source(remote: Arc<Remote>, connection: String, root: &str) -> Arc<dyn Source> {
    Arc::new(Shared(Arc::new(Server {
        remote,
        connection,
        root: root.into(),
        smb: false,
        rt: Handle::current(),
        epoch: watch::Sender::new(0),
        cancel: Arc::default(),
        bounds: Mutex::default(),
        fault: Mutex::default(),
        sizes: Mutex::default(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::store::{conn, Secret};
    use crate::sources::MemFs;

    /// A server whose list gives no dates is asked for those of the files that go in pieces, for a
    /// folder and for one file; one that can't tell is asked once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_date_the_list_leaves_out_is_asked_for() {
        let big = vec![7u8; SMALL_FILE as usize + 1];
        for (date, asks) in [(1_700_000_000i64, 4), (0, 2)] {
            let mem = MemFs::new(&[
                ("/g/a.bin", &big),
                ("/g/none.bin", &big),
                ("/g/z.bin", &big),
                ("/g/small", b"x"),
            ]);
            let dated = mem.dated.clone();
            dated.0.store(date, Ordering::SeqCst);
            let remote = pool::testing::remote_with(mem, None);
            let nas = remote
                .store
                .add(conn("NAS", Protocol::Ftp), Secret::None)
                .unwrap();
            let source = source(remote, nas.conn.id, "/g");
            let (all, one) =
                tokio::task::spawn_blocking(move || (source.list(""), source.stat("a.bin")))
                    .await
                    .unwrap();
            for (name, m) in all.unwrap() {
                let none = ["small", "none.bin"].contains(&name.as_str());
                let want = if none { 0 } else { date as u64 };
                assert_eq!(m.mtime, want, "{name}");
            }
            assert_eq!(one.unwrap().mtime, date as u64);
            assert_eq!(dated.1.load(Ordering::SeqCst), asks);
        }
    }

    /// The bytes come out as they are on the server, front to back in any size and after a jump,
    /// with the next piece read before it is asked for.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_reads_the_same_with_the_next_piece_on_its_way() {
        let big: Vec<u8> = (0..(9u32 << 20)).map(|i| (i % 253) as u8).collect();
        let mem = MemFs::new(&[("/g/big.bin", big.as_slice())]);
        let remote = pool::testing::remote_with(mem, None);
        let connection = remote
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let source = source(remote, connection, "/g");
        tokio::task::spawn_blocking(move || {
            let mut f = source.open("big.bin").unwrap();
            let mut buf = vec![0u8; 700_001];
            let mut got = Vec::new();
            loop {
                let n = f.read_at(got.len() as u64, &mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            assert!(got == big, "{} bytes", got.len());
            for at in [8_000_000usize, 5, 4 << 20] {
                let n = f.read_at(at as u64, &mut buf[..100]).unwrap();
                assert_eq!(buf[..n], big[at..at + n]);
            }
        })
        .await
        .unwrap();
    }
}
