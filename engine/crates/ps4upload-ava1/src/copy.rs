//! Copying a file or folder from one PS4 to another, through this computer: the bytes are read
//! from the first PS4 with `fs.read` and sent to the second as an ordinary upload job, as they
//! arrive. Nothing is kept on this computer's disk.
//!
//! - The helpers need nothing new: the first PS4 only answers reads, the second takes an upload.
//!   So resume, read-back, pacing and cancel are [`crate::upload`]'s: the same job id again sends
//!   only what the second PS4 does not hold yet.
//! - Symbolic links below a folder are left out (the helper reports them as links): they could
//!   point anywhere on the PS4.
//! - A read that fails because the network hiccuped is tried again with a backoff; a PS4 that
//!   stays away ends the copy with a reason that says which of the two it was
//!   ([`FROM_GONE`], [`TO_GONE`]).

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ava1::manifest::{self, Manifest};
use ava1::send::Progress;
use ava1::source::{ReadAt, Source, SourceMeta};
use ava1::Ava1Error;
use tokio::runtime::Handle;
use tokio::sync::{watch, Semaphore};

use crate::client::{self, classify, Client};
use crate::gen;
use crate::upload::{fail, join_remote, send, Job, Tuning, UploadError, Uploaded, MAX_LOST};

/// The PS4 copied from stopped answering (off, asleep, its helper ended, not paired).
pub const FROM_GONE: &str = "copy_from_gone";
/// The PS4 copied from refused a read, or the file changed or went away.
pub const FROM_UNREADABLE: &str = "copy_from_unreadable";
/// The PS4 copied to stopped answering.
pub const TO_GONE: &str = "copy_to_gone";

/// Reads out at once: the helper serves 8 calls of one session together, and the app's own
/// screens need some of them.
const READS: usize = 4;
/// `fs.list` pages of one folder at most (a million entries).
const MAX_PAGES: usize = 4096;

/// What a path on a PS4 holds.
#[derive(Debug, Clone)]
pub struct Contents {
    pub is_dir: bool,
    pub manifest: Manifest,
    /// Symbolic links left out.
    pub links: u64,
}

/// A folder on a PS4 as an AVA1 sender's source.
struct Ps4Source {
    client: Arc<Client>,
    console: String,
    root: String,
    rt: Handle,
    /// Bumped by `close`: what was opened before it fails at once, what is opened later (the
    /// job's next attempt) works.
    epoch: watch::Sender<u64>,
    cancel: Arc<AtomicBool>,
    reads: Semaphore,
    backoff: Duration,
    links: AtomicU64,
    /// The first failure, for the copy's own words.
    fault: Mutex<Option<(&'static str, String)>>,
}

impl Ps4Source {
    fn full(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.root.clone()
        } else {
            join_remote(&self.root, rel)
        }
    }

    fn stopped(&self, epoch: u64) -> bool {
        self.cancel.load(Ordering::Relaxed) || *self.epoch.borrow() != epoch
    }

    fn note(&self, reason: &'static str, message: &str) {
        self.fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| (reason, message.to_string()));
    }

    /// Runs `call` until it answers: a network hiccup or a busy helper is waited out.
    async fn retrying<T, F>(&self, epoch: u64, call: impl Fn() -> F) -> io::Result<T>
    where
        F: Future<Output = Result<T, Ava1Error>>,
    {
        let mut wait = self.backoff;
        let mut lost = 0u32;
        loop {
            if self.stopped(epoch) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let e = match call().await {
                Ok(v) => return Ok(v),
                Err(e) => e,
            };
            let f = classify(&e);
            let busy = matches!(&e, Ava1Error::Refused { code, .. } if *code == gen::ERR_BUSY);
            if (busy || f.reason == client::UNREACHABLE) && lost < MAX_LOST {
                lost += 1;
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                continue;
            }
            if self.stopped(epoch) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let reason = if matches!(f.reason, client::REFUSED | client::UNSUPPORTED) {
                FROM_UNREADABLE
            } else {
                FROM_GONE
            };
            self.note(reason, &f.message);
            return Err(io::Error::other(f.message));
        }
    }

    /// Runs a call from a reader thread; `close` ends it. Interrupted reads are told apart from
    /// real ones by their kind, but the sender retries that kind itself: hence `Other`.
    fn block<T, F>(&self, epoch: u64, call: impl Fn() -> F) -> io::Result<T>
    where
        F: Future<Output = Result<T, Ava1Error>>,
    {
        let mut closed = self.epoch.subscribe();
        self.rt
            .block_on(async {
                tokio::select! {
                    r = self.retrying(epoch, call) => r,
                    _ = closed.wait_for(|e| *e != epoch) => Err(io::ErrorKind::Interrupted.into()),
                }
            })
            .map_err(|e| match e.kind() {
                io::ErrorKind::Interrupted => io::Error::other("stopped"),
                _ => e,
            })
    }

    fn meta(kind: u8, size: u64, mtime: u64, mode: Option<u32>) -> SourceMeta {
        let is_dir = kind == gen::ENTRY_DIR;
        SourceMeta {
            size: if is_dir { 0 } else { size },
            mtime,
            mode: mode.unwrap_or(if is_dir { 0o755 } else { 0o644 }) & 0o7777,
            is_dir,
        }
    }
}

/// The trait object the sender holds.
struct Shared(Arc<Ps4Source>);

impl Source for Shared {
    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadAt>> {
        Ok(Box::new(Reader {
            path: self.0.full(rel),
            epoch: *self.0.epoch.borrow(),
            src: self.0.clone(),
        }))
    }

    fn list(&self, rel: &str) -> io::Result<Vec<(String, SourceMeta)>> {
        let s = &self.0;
        let epoch = *s.epoch.borrow();
        let path = s.full(rel);
        let mut out = Vec::new();
        let mut seen = 0u32;
        for _ in 0..MAX_PAGES {
            let page = s.block(epoch, || s.client.fs_list(&s.console, &path, seen, 0))?;
            let n = page.entries.len() as u32;
            seen += n;
            for e in page.entries {
                match e.kind {
                    gen::ENTRY_FILE | gen::ENTRY_DIR => out.push((
                        e.name,
                        Ps4Source::meta(e.kind, e.size, e.mtime.unwrap_or(0), e.mode),
                    )),
                    gen::ENTRY_LINK => {
                        s.links.fetch_add(1, Ordering::Relaxed);
                    }
                    // There, but the PS4 can't say what it is (a failing drive): asked once more, and a
                    // copy that would be without it ends.
                    gen::ENTRY_UNKNOWN => {
                        let at = format!("{}/{}", path.trim_end_matches('/'), e.name);
                        match s.block(epoch, || s.client.fs_stat(&s.console, &at)) {
                            Ok(st) if st.kind == gen::ENTRY_FILE || st.kind == gen::ENTRY_DIR => {
                                let m = Ps4Source::meta(st.kind, st.size, st.mtime, Some(st.mode));
                                out.push((e.name, m));
                            }
                            Ok(_) => {}
                            Err(e) => return Err(e),
                        }
                    }
                    // A socket or a device: nothing to copy.
                    _ => {}
                }
            }
            if page.more == 0 {
                return Ok(out);
            }
            if n == 0 {
                break;
            }
        }
        let m = format!("{path} could not be listed whole");
        s.note(FROM_UNREADABLE, &m);
        Err(io::Error::other(m))
    }

    fn stat(&self, rel: &str) -> io::Result<SourceMeta> {
        let s = &self.0;
        let path = s.full(rel);
        let st = s.block(*s.epoch.borrow(), || s.client.fs_stat(&s.console, &path))?;
        if !matches!(st.kind, gen::ENTRY_FILE | gen::ENTRY_DIR) {
            let m = format!("{path} is not a file or a folder");
            s.note(FROM_UNREADABLE, &m);
            return Err(io::Error::other(m));
        }
        Ok(Ps4Source::meta(st.kind, st.size, st.mtime, Some(st.mode)))
    }

    fn close(&self) {
        self.0.epoch.send_modify(|e| *e += 1);
    }
}

struct Reader {
    src: Arc<Ps4Source>,
    path: String,
    epoch: u64,
}

impl ReadAt for Reader {
    /// Fills `buf` with several reads at once, so a large file is not held to one round trip per
    /// 256 KiB. Answers what came back in one piece from `off` (all of it, short of the file's
    /// end).
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let (s, path) = (&self.src, &self.path);
        let ask: Vec<(u64, u32)> = (0..buf.len())
            .step_by(gen::FS_READ_MAX as usize)
            .take(READS)
            .map(|at| {
                let len = (buf.len() - at).min(gen::FS_READ_MAX as usize);
                (off + at as u64, len as u32)
            })
            .collect();
        let got: Vec<Vec<u8>> = s.block(self.epoch, || {
            let (s, path, ask) = (s.clone(), path.clone(), ask.clone());
            async move {
                let mut set = tokio::task::JoinSet::new();
                for (i, (at, len)) in ask.into_iter().enumerate() {
                    let (s, path) = (s.clone(), path.clone());
                    set.spawn(async move {
                        let _turn = s.reads.acquire().await;
                        let r = s.client.fs_read(&s.console, &path, at, len).await;
                        (i, r)
                    });
                }
                let mut out = vec![Vec::new(); set.len()];
                while let Some(done) = set.join_next().await {
                    let (i, r) = done.map_err(|e| Ava1Error::Io(io::Error::other(e)))?;
                    out[i] = r?.data;
                }
                Ok(out)
            }
        })?;
        let mut n = 0;
        for (piece, &(_, len)) in got.iter().zip(&ask) {
            let k = piece.len().min(len as usize);
            buf[n..n + k].copy_from_slice(&piece[..k]);
            n += k;
            if k < len as usize {
                break;
            }
        }
        Ok(n)
    }
}

fn source(
    client: Arc<Client>,
    console: &str,
    root: &str,
    cancel: Arc<AtomicBool>,
    backoff: Duration,
) -> Arc<Ps4Source> {
    Arc::new(Ps4Source {
        client,
        console: console.to_string(),
        root: root.to_string(),
        rt: Handle::current(),
        epoch: watch::Sender::new(0),
        cancel,
        reads: Semaphore::new(READS),
        backoff,
        links: AtomicU64::new(0),
        fault: Mutex::default(),
    })
}

/// Why a read of the first PS4 failed, as the copy's reason.
fn source_fault(s: &Ps4Source, e: &dyn std::fmt::Display) -> UploadError {
    if s.cancel.load(Ordering::Relaxed) {
        return fail("cancelled", "cancelled");
    }
    match s.fault.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some((reason, m)) => fail(reason, format!("the PS4 copied from: {m}")),
        None => fail(FROM_UNREADABLE, format!("the PS4 copied from: {e}")),
    }
}

/// What copying `path` (a file or a folder on the PS4 `console`) would move.
pub async fn contents(
    client: Arc<Client>,
    console: &str,
    path: &str,
    cancel: Arc<AtomicBool>,
) -> Result<Contents, UploadError> {
    read_contents(client, console, path, cancel, BACKOFF)
        .await
        .map(|(c, _)| c)
}

const BACKOFF: Duration = Duration::from_millis(250);

/// [`contents`] and the source its manifest is read from.
async fn read_contents(
    client: Arc<Client>,
    console: &str,
    path: &str,
    cancel: Arc<AtomicBool>,
    backoff: Duration,
) -> Result<(Contents, Arc<Ps4Source>), UploadError> {
    let path = path.trim_end_matches('/');
    let Some((dir, name)) = path.rsplit_once('/').filter(|(_, n)| !n.is_empty()) else {
        return Err(fail(FROM_UNREADABLE, "a PS4 path names a file or a folder"));
    };
    let name = name.to_string();
    let (parent, whole) = (
        if dir.is_empty() { "/" } else { dir }.to_string(),
        path.to_string(),
    );
    let at = |root: &str| source(client.clone(), console, root, cancel.clone(), backoff);
    let (in_dir, in_parent) = (at(&whole), at(&parent));
    let read = tokio::task::spawn_blocking(move || {
        let (d, p) = (Shared(in_dir.clone()), Shared(in_parent.clone()));
        let is_dir = match d.stat("") {
            Ok(m) => m.is_dir,
            Err(e) => return Err(source_fault(&in_dir, &e)),
        };
        let (s, made) = if is_dir {
            let m = manifest::walk(&d, &|_: &str| false);
            (in_dir, m)
        } else {
            let m = manifest::single(&p, &name);
            (in_parent, m)
        };
        match made {
            Ok(manifest) => Ok((
                Contents {
                    is_dir,
                    manifest,
                    links: s.links.load(Ordering::Relaxed),
                },
                s,
            )),
            Err(e) => Err(source_fault(&s, &e)),
        }
    });
    read.await
        .map_err(|e| fail(FROM_UNREADABLE, format!("reading the folder stopped: {e}")))?
}

/// The second PS4's failures, told apart from the first's.
fn to_fault(e: UploadError) -> UploadError {
    let gone = [
        client::UNREACHABLE,
        client::HELPER_NOT_RUNNING,
        client::NOT_PAIRED,
        client::WRONG_CONSOLE,
    ];
    if gone.contains(&e.reason) {
        fail(TO_GONE, format!("the PS4 copied to: {}", e.message))
    } else {
        e
    }
}

/// Copies `path` on the PS4 `from` (read with `from_client`) into the folder `dest_dir` of the
/// PS4 `to` as upload job `job_id`. `ready` is told what will move before anything is sent, and
/// may refuse it. `progress` and `cancel` are the caller's; reuse `job_id` to resume.
#[allow(clippy::too_many_arguments)]
pub async fn copy_between<R, F>(
    from_client: Arc<Client>,
    from: &str,
    path: &str,
    client: &Client,
    to: &str,
    job_id: [u8; 16],
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
    ready: R,
) -> Result<Uploaded, UploadError>
where
    R: FnOnce(Contents) -> F,
    F: Future<Output = Result<(), UploadError>>,
{
    let (c, src) = read_contents(
        from_client.clone(),
        from,
        path,
        cancel.clone(),
        tuning.backoff.unwrap_or(BACKOFF),
    )
    .await?;
    ready(c.clone()).await?;
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let manifest = Arc::new(c.manifest);
    let job = Job {
        manifest: manifest.clone(),
        source: Arc::new(Shared(src.clone())),
        seq: None,
        root: join_remote(dest_dir, name),
        flags: if c.is_dir { 0 } else { gen::JF_SINGLE_FILE },
    };
    let up = send(client, to, job_id, job, progress, cancel.clone(), tuning)
        .await
        .map_err(|e| match &e.source {
            Some(io) => source_fault(&src, io),
            None => to_fault(e),
        })?;
    // Written to while it was read: part old, part new, or cut where it ended at the start. (A
    // PS4 that went off by now gave all its bytes: nothing to say.)
    let backoff = tuning.backoff.unwrap_or(BACKOFF);
    if let Ok((now, _)) = read_contents(from_client, from, path, cancel, backoff).await {
        if files_of(&now.manifest) != files_of(&manifest) {
            return Err(fail(
                FROM_UNREADABLE,
                "the PS4 copied from: the files changed while they were copied; copy them again",
            ));
        }
    }
    Ok(up)
}

/// What tells whether a file changed: its path, size and time.
fn files_of(m: &Manifest) -> Vec<(&str, u64, u64)> {
    m.entries
        .iter()
        .filter(|e| e.kind == gen::ENTRY_FILE)
        .map(|e| (e.path.as_str(), e.size, e.mtime))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_node::TestNode;

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 13 % 251) as u8).collect()
    }

    fn quick() -> Tuning {
        Tuning {
            backoff: Some(Duration::from_millis(5)),
            ..Tuning::default()
        }
    }

    async fn copy(
        a: &TestNode,
        b: &TestNode,
        path: &str,
        dest: &str,
        job: [u8; 16],
        cancel: Arc<AtomicBool>,
        tuning: &Tuning,
    ) -> Result<Uploaded, UploadError> {
        copy_between(
            a.client.clone(),
            &a.console(),
            path,
            &b.client,
            &b.console(),
            job,
            dest,
            Arc::default(),
            cancel,
            tuning,
            |_| async { Ok(()) },
        )
        .await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_and_a_folder_copy_from_one_ps4_to_the_other() {
        let (a, b) = (TestNode::start().await, TestNode::start().await);
        // Larger than several reads at once, and not a whole number of them.
        let big = data(5_300_001);
        a.put("/data/pkg/game.pkg", big.clone());
        let up = copy(
            &a,
            &b,
            "/data/pkg/game.pkg",
            "/data/in",
            [1; 16],
            Arc::default(),
            &quick(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/in/game.pkg");
        assert_eq!(b.file("/data/in/game.pkg"), Some(big));

        a.put("/data/Game/eboot.bin", data(300_000));
        a.put("/data/Game/sce_sys/param.sfo", b"sfo".to_vec());
        a.put("/data/Game/empty.txt", Vec::new());
        std::fs::create_dir_all(a.local_path("/data/Game/nothing")).unwrap();
        let up = copy(
            &a,
            &b,
            "/data/Game/",
            "/data",
            [2; 16],
            Arc::default(),
            &quick(),
        )
        .await
        .unwrap();
        assert_eq!((up.dest.as_str(), up.files), ("/data/Game", 3));
        assert_eq!(b.file("/data/Game/eboot.bin"), Some(data(300_000)));
        assert_eq!(
            b.file("/data/Game/sce_sys/param.sfo"),
            Some(b"sfo".to_vec())
        );
        assert_eq!(b.file("/data/Game/empty.txt"), Some(Vec::new()));
        assert!(b.local_path("/data/Game/nothing").is_dir());
        // The first PS4 keeps its files.
        assert!(a.file("/data/Game/eboot.bin").is_some());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn links_in_a_folder_are_left_out_and_counted() {
        let a = TestNode::start().await;
        a.put("/data/Game/a.bin", data(10));
        std::os::unix::fs::symlink("/etc/hosts", a.local_path("/data/Game/link")).unwrap();
        let c = contents(a.client.clone(), &a.console(), "/data/Game", Arc::default())
            .await
            .unwrap();
        assert_eq!((c.manifest.files(), c.links, c.is_dir), (1, 1, true));
    }

    /// A file the PS4 can't look at is not left out without a word.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_damaged_file_in_a_folder_ends_the_copy() {
        let a = TestNode::start().await;
        a.put("/data/Game/a.bin", data(10));
        a.put("/data/Game/b.bin", data(10));
        a.damage("/data/Game/b.bin");
        let e = contents(a.client.clone(), &a.console(), "/data/Game", Arc::default())
            .await
            .unwrap_err();
        assert!(
            e.message.contains("b.bin") || e.reason == FROM_UNREADABLE,
            "{e}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_source_that_is_not_there_says_so() {
        let (a, b) = (TestNode::start().await, TestNode::start().await);
        let e = copy(
            &a,
            &b,
            "/data/nope.pkg",
            "/data",
            [3; 16],
            Arc::default(),
            &quick(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, FROM_UNREADABLE, "{e}");
        // Nothing made on the other PS4.
        assert!(!b.local_path("/data/nope.pkg").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn it_says_which_ps4_went_away() {
        let b = TestNode::start().await;
        let a = TestNode::start().await;
        a.put("/data/x.bin", data(1000));
        // A client for a PS4 where nothing answers.
        let gone = Arc::new(a.stranger("gone").with_port(1));
        let e = copy_between(
            gone.clone(),
            "127.0.0.1",
            "/data/x.bin",
            &b.client,
            &b.console(),
            [4; 16],
            "/data",
            Arc::default(),
            Arc::default(),
            &quick(),
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, FROM_GONE, "{e}");
        let e = copy_between(
            a.client.clone(),
            &a.console(),
            "/data/x.bin",
            &gone,
            "127.0.0.1",
            [5; 16],
            "/data",
            Arc::default(),
            Arc::default(),
            &quick(),
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, TO_GONE, "{e}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_refusal_before_the_start_sends_nothing() {
        let (a, b) = (TestNode::start().await, TestNode::start().await);
        a.put("/data/x.bin", data(1000));
        let e = copy_between(
            a.client.clone(),
            &a.console(),
            "/data/x.bin",
            &b.client,
            &b.console(),
            [6; 16],
            "/data",
            Arc::default(),
            Arc::default(),
            &quick(),
            |c| async move {
                assert_eq!(c.manifest.bytes(), 1000);
                Err(fail("no_room", "no"))
            },
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, "no_room");
        assert_eq!(b.file("/data/x.bin"), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_that_grows_while_it_is_copied_is_no_success() {
        let (a, b) = (TestNode::start().await, TestNode::start().await);
        a.put("/data/log.bin", data(300_000));
        let e = copy_between(
            a.client.clone(),
            &a.console(),
            "/data/log.bin",
            &b.client,
            &b.console(),
            [8; 16],
            "/data",
            Arc::default(),
            Arc::default(),
            &quick(),
            |_| async {
                a.put("/data/log.bin", data(400_000));
                Ok(())
            },
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, FROM_UNREADABLE, "{e}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_cancelled_copy_goes_on_from_where_it_stopped() {
        let (a, b) = (TestNode::start().await, TestNode::start().await);
        let big = data(12 << 20);
        a.put("/data/big.bin", big.clone());
        let slow = Tuning {
            bandwidth_cap: Some(4 << 20),
            ..quick()
        };
        let cancel: Arc<AtomicBool> = Arc::default();
        let progress: Arc<Progress> = Arc::default();
        let (c, p) = (cancel.clone(), progress.clone());
        tokio::spawn(async move {
            while p.bytes_durable.load(Ordering::Relaxed) < 1 << 20 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            c.store(true, Ordering::Relaxed);
        });
        let e = copy_between(
            a.client.clone(),
            &a.console(),
            "/data/big.bin",
            &b.client,
            &b.console(),
            [7; 16],
            "/data",
            progress,
            cancel,
            &slow,
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, "cancelled");
        assert_eq!(b.file("/data/big.bin"), None);
        let up = copy(
            &a,
            &b,
            "/data/big.bin",
            "/data",
            [7; 16],
            Arc::default(),
            &quick(),
        )
        .await
        .unwrap();
        assert!(up.sent < big.len() as u64, "{up:?}");
        assert_eq!(b.file("/data/big.bin"), Some(big));
    }
}
