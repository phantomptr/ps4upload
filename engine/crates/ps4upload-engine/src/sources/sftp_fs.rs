//! SFTP servers through [`RemoteFs`], on the pure-Rust `russh` + `russh-sftp`.
//!
//! The host key is trusted on first use: the first connection is refused with the key's
//! fingerprint for the user to accept, and a different key later is refused as changed.
//! Paths are under the login folder, as with FTP.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::StreamExt;
use russh::client;
use russh::keys::{HashAlg, PublicKeyOrCertificate};
use russh_sftp::client::{RawSftpSession, SftpSession};
use russh_sftp::protocol::SftpHandle;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, ReadBuf};

use super::ftp_fs::under;
use super::host_key;
use super::store::{Connection, Secret};
use super::{Entry, Page, RemoteError, RemoteFile, RemoteFs};

/// Longest wait for any one server step.
const STEP: Duration = Duration::from_secs(30);
/// The longest wait for one answer while others come in. russh-sftp's own is 10 s for each: files are
/// read side by side with up to 4 MiB asked for ahead of each, so on a server under about 400 KB/s
/// the last answers came later than that, and every such upload failed.
const LONGEST_ANSWER: Duration = Duration::from_secs(15 * 60);
/// Links looked up at once for what they point at (one request each).
const LINKS_AT_ONCE: usize = 16;

async fn timed<T>(
    host: &str,
    what: &str,
    fut: impl std::future::Future<Output = Result<T, RemoteError>>,
) -> Result<T, RemoteError> {
    tokio::time::timeout(STEP, fut).await.unwrap_or_else(|_| {
        Err(RemoteError::Io(format!(
            "{host}: no answer to {what} after 30 s"
        )))
    })
}

/// What the server has sent on a session so far, bytes.
#[derive(Debug, Default)]
struct Heard(AtomicU64);

/// `fut`, until the server has sent nothing at all for [`STEP`]. Its answers come one after the
/// other, so on a slow link one can wait minutes for those before it, with data coming in all the
/// time.
async fn answered<T>(
    host: &str,
    what: &str,
    heard: &Heard,
    fut: impl std::future::Future<Output = Result<T, RemoteError>>,
) -> Result<T, RemoteError> {
    let mut fut = std::pin::pin!(fut);
    let mut seen = heard.0.load(Ordering::Relaxed);
    let mut quiet = Duration::ZERO;
    let look = STEP / 10;
    loop {
        if let Ok(r) = tokio::time::timeout(look, &mut fut).await {
            return r;
        }
        let now = heard.0.load(Ordering::Relaxed);
        quiet = if now == seen {
            quiet + look
        } else {
            Duration::ZERO
        };
        seen = now;
        if quiet >= STEP {
            return Err(RemoteError::Io(format!(
                "{host}: no answer to {what} after 30 s"
            )));
        }
    }
}

/// The SFTP channel, counting what comes in.
struct Counted<S> {
    inner: S,
    heard: Arc<Heard>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = buf.filled().len() - before;
        self.heard.0.fetch_add(n as u64, Ordering::Relaxed);
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

fn sftp_config() -> russh_sftp::client::Config {
    russh_sftp::client::Config {
        request_timeout_secs: LONGEST_ANSWER.as_secs(),
        ..Default::default()
    }
}

/// Reads of one file on their way at the same time.
const READS_AHEAD: usize = 16;
/// The most asked for in one read, where the server names no limit: russh-sftp's packet less a
/// data answer's own 13 bytes.
const LARGEST_READ: u32 = 262_144 - 13;

/// A second SFTP channel on the connection, for reading. russh-sftp's `File` asks up to 4 MiB
/// ahead and doesn't know where a piece ends, so with files read in pieces of 1 to 8 MiB up to
/// twice their size came over the line. Here nothing beyond the piece is asked for.
struct Reads {
    raw: RawSftpSession,
    /// The most the server gives in one answer, as far as is known.
    most: AtomicU32,
}

impl Reads {
    async fn start(ssh: &client::Handle<Tofu>, heard: &Arc<Heard>) -> Result<Self, String> {
        let channel = ssh
            .channel_open_session()
            .await
            .map_err(|e| e.to_string())?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| e.to_string())?;
        let stream = Counted {
            inner: channel.into_stream(),
            heard: Arc::clone(heard),
        };
        let raw = RawSftpSession::new_with_config(stream, sftp_config());
        let version = raw.init().await.map_err(|e| e.to_string())?;
        let mut most = LARGEST_READ;
        if version
            .extensions
            .get("limits@openssh.com")
            .is_some_and(|v| v == "1")
        {
            let limits = raw.limits().await.map_err(|e| e.to_string())?;
            if limits.max_read_len > 0 {
                most = most.min(u32::try_from(limits.max_read_len).unwrap_or(u32::MAX));
            }
        }
        Ok(Self {
            raw,
            most: AtomicU32::new(most.max(1)),
        })
    }

    /// `[from, to)` of an open file; shorter only where the file ends.
    async fn range(
        &self,
        handle: &SftpHandle,
        from: u64,
        to: u64,
    ) -> Result<Vec<u8>, russh_sftp::client::error::Error> {
        use russh_sftp::client::error::Error;
        use russh_sftp::protocol::StatusCode;
        let mut out = Vec::new();
        while from + (out.len() as u64) < to {
            let at = from + out.len() as u64;
            let ask = (to - at).min(u64::from(self.most.load(Ordering::Relaxed))) as u32;
            match self.raw.read(handle, at, ask).await {
                Ok(d) if d.data.is_empty() => break,
                Ok(d) => {
                    // A server that gives less than was asked for: ask for that much from now on.
                    // Every server gives 32 KiB; less is one odd answer.
                    if d.data.len() < ask as usize {
                        let gives = (d.data.len() as u32).max(32 << 10);
                        self.most.fetch_min(gives, Ordering::Relaxed);
                    }
                    if out.is_empty() {
                        out = d.data;
                    } else {
                        out.extend_from_slice(&d.data);
                    }
                }
                Err(Error::Status(st)) if st.status_code == StatusCode::Eof => break,
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }
}

/// The reading channel, opened with the first read. `None` inside: the server allows only one
/// channel, and files are read through russh-sftp's `File`.
struct Reading {
    ssh: client::Handle<Tofu>,
    heard: Arc<Heard>,
    reads: tokio::sync::OnceCell<Option<Arc<Reads>>>,
}

impl Reading {
    async fn channel(&self, host: &str) -> Option<Arc<Reads>> {
        self.reads
            .get_or_init(|| async {
                let started = answered(host, "opening a channel", &self.heard, async {
                    Reads::start(&self.ssh, &self.heard)
                        .await
                        .map_err(RemoteError::Io)
                });
                match started.await {
                    Ok(r) => Some(Arc::new(r)),
                    Err(e) => {
                        ps4upload_core::clog!(
                            Info,
                            "sources",
                            "remote sftp: {host} has no second channel ({e}); reading with one"
                        );
                        None
                    }
                }
            })
            .await
            .clone()
    }
}

/// A file open for reading; closed when dropped, without waiting for the answer.
struct OpenRead {
    reads: Arc<Reads>,
    handle: SftpHandle,
    /// Where the closing runs: the file may be let go of on a thread outside of it.
    rt: tokio::runtime::Handle,
}

impl Drop for OpenRead {
    fn drop(&mut self) {
        let (reads, handle) = (Arc::clone(&self.reads), std::mem::take(&mut self.handle));
        self.rt.spawn(async move { reads.raw.close(handle).await });
    }
}

/// Accepts exactly the host key the user accepted, and records the one it was shown.
struct Tofu {
    accepted: Option<String>,
    seen: Arc<StdMutex<Option<String>>>,
}

impl client::Handler for Tofu {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fp = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                key.fingerprint(HashAlg::Sha256).to_string()
            }
            PublicKeyOrCertificate::Certificate(c) => {
                c.public_key().fingerprint(HashAlg::Sha256).to_string()
            }
        };
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(fp.clone());
        Ok(self.accepted.as_deref() == Some(fp.as_str()))
    }
}

fn addr_of(conn: &Connection) -> String {
    let h = conn
        .host
        .trim()
        .trim_start_matches("sftp://")
        .trim_start_matches("ssh://");
    let h = h.split('/').next().unwrap_or(h);
    let h = h.rsplit_once('@').map(|(_, h)| h).unwrap_or(h);
    super::ftp_fs::host_port(h, conn.port)
}

fn sftp_err(host: &str, e: russh_sftp::client::error::Error) -> RemoteError {
    let msg = e.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("no such file") || lower.contains("nosuchfile") {
        RemoteError::NotFound(msg)
    } else if lower.contains("permission") {
        // Signed in, and the server refuses this folder or file: not a failed sign-in (it was
        // shown as "Sign-in failed: Permission denied", for a folder the account may not read
        // or a backup folder it may not write). Not worth another try either, as a dropped
        // connection is.
        RemoteError::Unsupported(format!("{host}: SFTP permission denied: {msg}"))
    } else {
        RemoteError::Io(format!("{host}: {msg}"))
    }
}

pub struct SftpFs {
    host: String,
    /// What paths are under: the login folder, or "" for a connection from the server's `/`.
    home: String,
    login: String,
    sftp: Arc<SftpSession>,
    heard: Arc<Heard>,
    /// Also keeps the SSH connection open for as long as the session is in use.
    reading: Arc<Reading>,
    pages: super::Pages,
}

impl SftpFs {
    pub async fn connect(conn: &Connection, secret: &Secret) -> Result<Self, RemoteError> {
        let addr = addr_of(conn);
        let seen = Arc::new(StdMutex::new(None));
        let handler = Tofu {
            accepted: conn.host_key.clone(),
            seen: Arc::clone(&seen),
        };
        let mut config = client::Config::default();
        config.inactivity_timeout = Some(Duration::from_secs(300));
        // A session waits while a big file comes off the console: without these it ended after
        // the five minutes above, and the file was then written to nothing.
        config.keepalive_interval = Some(Duration::from_secs(60));
        // Requests are small and files are read side by side over the one connection: without this
        // each waited until the server had acknowledged the one before.
        config.nodelay = true;
        let config = Arc::new(config);
        let connected = tokio::time::timeout(STEP, client::connect(config, addr.as_str(), handler))
            .await
            .map_err(|_| RemoteError::Unreachable(format!("{addr}: no answer after 30 s")))?;
        let mut ssh = match connected {
            Ok(h) => h,
            Err(e) => {
                let shown = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
                return Err(match shown {
                    Some(fp) if conn.host_key.as_deref() != Some(fp.as_str()) => {
                        host_key::check_host_key(conn.host_key.as_deref(), &fp)
                            .err()
                            .unwrap_or_else(|| RemoteError::Io(e.to_string()))
                    }
                    _ => RemoteError::Unreachable(format!("{addr}: {e}")),
                });
            }
        };
        let user = conn.user.clone();
        let auth = timed(&addr, "sign-in", async {
            let r = match secret {
                Secret::Key { pem, passphrase } => {
                    let key = russh::keys::decode_secret_key(pem, passphrase.as_deref()).map_err(
                        |e| RemoteError::Auth(format!("the key file could not be read: {e}")),
                    )?;
                    let hash = ssh
                        .best_supported_rsa_hash()
                        .await
                        .map_err(|e| RemoteError::Io(e.to_string()))?
                        .flatten();
                    ssh.authenticate_publickey(
                        user.clone(),
                        russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                }
                Secret::Password { password } => {
                    ssh.authenticate_password(user.clone(), password.clone())
                        .await
                }
                Secret::None | Secret::Cloud { .. } => ssh.authenticate_none(user.clone()).await,
            };
            r.map_err(|e| RemoteError::Io(e.to_string()))
        })
        .await?;
        if !auth.success() {
            return Err(RemoteError::Auth(format!(
                "{addr} refused the user or password"
            )));
        }
        let heard = Arc::<Heard>::default();
        let sftp = timed(&addr, "starting SFTP", async {
            let channel = ssh
                .channel_open_session()
                .await
                .map_err(|e| RemoteError::Io(e.to_string()))?;
            channel
                .request_subsystem(true, "sftp")
                .await
                .map_err(|e| RemoteError::Io(e.to_string()))?;
            let stream = Counted {
                inner: channel.into_stream(),
                heard: Arc::clone(&heard),
            };
            SftpSession::new_with_config(stream, sftp_config())
                .await
                .map_err(|e| RemoteError::Io(format!("the server has no SFTP: {e}")))
        })
        .await?;
        let login = timed(&addr, "the login folder", async {
            sftp.canonicalize(".").await.map_err(|e| sftp_err(&addr, e))
        })
        .await
        .unwrap_or_else(|_| "/".into());
        let home = if conn.from_root {
            String::new()
        } else {
            login.clone()
        };
        ps4upload_core::clog!(Info, "sources", "remote sftp: signed in to {addr}");
        Ok(Self {
            host: addr,
            home,
            login,
            sftp: Arc::new(sftp),
            reading: Arc::new(Reading {
                ssh,
                heard: Arc::clone(&heard),
                reads: Default::default(),
            }),
            heard,
            pages: Default::default(),
        })
    }

    async fn entries(&self, path: &str) -> Result<Vec<Entry>, RemoteError> {
        let dir = under(&self.home, path);
        let host = self.host.as_str();
        let listed = answered(host, "a folder listing", &self.heard, async {
            self.sftp
                .read_dir(dir.clone())
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await?;
        let mut links: Vec<usize> = Vec::new();
        let mut out: Vec<Entry> = listed
            .filter(|e| {
                let n = e.file_name();
                n != "." && n != ".."
            })
            .enumerate()
            .map(|(i, e)| {
                let m = e.metadata();
                let is_dir = m.is_dir();
                if m.is_symlink() {
                    links.push(i);
                }
                Entry {
                    name: e.file_name(),
                    is_dir,
                    size: if is_dir { 0 } else { m.size.unwrap_or(0) },
                    mtime: m.mtime.map(i64::from),
                }
            })
            .collect();
        // A listing describes a link itself: its size is the length of the path it holds. An
        // upload planned with that sent that many bytes of the file and ended as done. A link
        // to a file is listed as its file (what opening it reads); one to a folder, or to
        // nothing, stays as listed.
        let lookups: Vec<_> = links
            .into_iter()
            .map(|i| (i, format!("{}/{}", dir.trim_end_matches('/'), out[i].name)))
            .collect();
        let found: Vec<_> = futures_util::stream::iter(lookups)
            .map(|(i, full)| async move {
                let target = answered(host, "a file lookup", &self.heard, async {
                    self.sftp
                        .metadata(full)
                        .await
                        .map_err(|e| sftp_err(host, e))
                })
                .await;
                (i, target)
            })
            .buffer_unordered(LINKS_AT_ONCE)
            .collect()
            .await;
        for (i, target) in found {
            if let Ok(m) = target {
                if !m.is_dir() {
                    out[i].size = m.size.unwrap_or(0);
                    out[i].mtime = m.mtime.map(i64::from);
                }
            }
        }
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }
}

struct SftpFile {
    sftp: Arc<SftpSession>,
    reading: Arc<Reading>,
    heard: Arc<Heard>,
    host: String,
    path: String,
    size: u64,
    /// `size` is the folder listing's, and no read has asked the server about it yet.
    listed: AtomicBool,
    /// The file as the last read left it, and where that was. A read that goes on from there keeps
    /// it instead of opening it again.
    open: StdMutex<Option<(OpenRead, u64)>>,
    /// The same on a server with one channel. There the library asks for the bytes ahead of a
    /// reader, and closing the file after every read threw nearly as many away as it brought.
    open_ahead: StdMutex<Option<(russh_sftp::client::fs::File, u64)>>,
}

impl SftpFile {
    /// Whether the file is what its folder listed.
    async fn as_listed(&self) -> Result<(), RemoteError> {
        let host = self.host.as_str();
        let m = answered(host, "a file lookup", &self.heard, async {
            self.sftp
                .metadata(self.path.clone())
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await?;
        if m.is_dir() {
            return Err(RemoteError::NotFound(format!("{} is a folder", self.path)));
        }
        match m.size.unwrap_or(0) {
            n if n == self.size => Ok(()),
            n => Err(super::not_as_listed(&self.path, n, self.size)),
        }
    }
}

#[async_trait::async_trait]
impl RemoteFile for SftpFile {
    fn size(&self) -> u64 {
        self.size
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        if offset >= self.size || len == 0 {
            return Ok(Vec::new());
        }
        if self.listed.load(Ordering::SeqCst) {
            // Asked at the same time as the read, not before it.
            let (same, read) = tokio::join!(self.as_listed(), self.read(offset, len));
            same?;
            self.listed.store(false, Ordering::SeqCst);
            return read;
        }
        self.read(offset, len).await
    }
}

impl SftpFile {
    async fn read(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        match self.reading.channel(&self.host).await {
            Some(reads) => self.read_exactly(reads, offset, len).await,
            None => self.read_ahead(offset, len).await,
        }
    }

    async fn read_exactly(
        &self,
        reads: Arc<Reads>,
        offset: u64,
        len: u64,
    ) -> Result<Vec<u8>, RemoteError> {
        use futures_util::TryStreamExt;
        use russh_sftp::protocol::{FileAttributes, OpenFlags};
        let host = self.host.as_str();
        let end = offset + len.min(self.size - offset);
        let kept = {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            open.take_if(|(_, at)| *at == offset)
        };
        let file = match kept {
            Some((file, _)) => file,
            None => {
                answered(host, "a read", &self.heard, async {
                    let h = reads
                        .raw
                        .open(self.path.clone(), OpenFlags::READ, FileAttributes::empty())
                        .await
                        .map_err(|e| sftp_err(host, e))?;
                    Ok(OpenRead {
                        reads: Arc::clone(&reads),
                        handle: h.handle,
                        rt: tokio::runtime::Handle::current(),
                    })
                })
                .await?
            }
        };
        let step = u64::from(reads.most.load(Ordering::Relaxed));
        let mut out = Vec::with_capacity((end - offset) as usize);
        {
            let mut answers = futures_util::stream::iter((offset..end).step_by(step as usize))
                .map(|at| {
                    let (reads, handle) = (&file.reads, &file.handle);
                    async move {
                        reads
                            .range(handle, at, end.min(at + step))
                            .await
                            .map(|d| (at, d))
                    }
                })
                .buffered(READS_AHEAD);
            loop {
                let next = answered(host, "a read", &self.heard, async {
                    answers.try_next().await.map_err(|e| sftp_err(host, e))
                });
                let Some((at, d)) = next.await? else { break };
                // The file is shorter than it was: what comes after a gap doesn't belong here.
                if at != offset + out.len() as u64 {
                    break;
                }
                out.extend_from_slice(&d);
            }
        }
        let at = offset + out.len() as u64;
        if at == end && at < self.size {
            *self.open.lock().unwrap_or_else(|e| e.into_inner()) = Some((file, at));
        }
        Ok(out)
    }

    /// Through russh-sftp's `File`, on the connection's one channel.
    async fn read_ahead(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let len = len.min(self.size - offset) as usize;
        let host = self.host.as_str();
        let kept = {
            let mut open = self.open_ahead.lock().unwrap_or_else(|e| e.into_inner());
            open.take_if(|(_, at)| *at == offset)
        };
        let mut f = match kept {
            Some((f, _)) => f,
            None => {
                answered(host, "a read", &self.heard, async {
                    let mut f = self
                        .sftp
                        .open(self.path.clone())
                        .await
                        .map_err(|e| sftp_err(host, e))?;
                    f.seek(std::io::SeekFrom::Start(offset))
                        .await
                        .map_err(|e| RemoteError::Io(format!("{host}: {e}")))?;
                    Ok(f)
                })
                .await?
            }
        };
        let mut out = vec![0u8; len];
        let mut got = 0;
        // The limit is on the server going quiet, per answer, not on the 4 to 8 MiB a caller asks
        // for: on a link under about 280 KB/s the whole read took longer, and always failed.
        while got < len {
            let n = answered(host, "a read", &self.heard, async {
                f.read(&mut out[got..])
                    .await
                    .map_err(|e| RemoteError::Io(format!("{host}: {e}")))
            })
            .await?;
            if n == 0 {
                break;
            }
            got += n;
        }
        out.truncate(got);
        let at = offset + got as u64;
        if got == len && at < self.size {
            *self.open_ahead.lock().unwrap_or_else(|e| e.into_inner()) = Some((f, at));
        }
        Ok(out)
    }
}

#[async_trait::async_trait]
impl RemoteFs for SftpFs {
    fn login_dir(&self) -> Option<String> {
        Some(self.login.clone())
    }

    async fn list(&self, path: &str, cursor: Option<String>) -> Result<Page, RemoteError> {
        self.pages.page(path, cursor, || self.entries(path)).await
    }

    async fn stat(&self, path: &str) -> Result<Entry, RemoteError> {
        let full = under(&self.home, path);
        let host = self.host.as_str();
        let m = answered(host, "a file lookup", &self.heard, async {
            self.sftp
                .metadata(full.clone())
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await?;
        let name = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        let is_dir = m.is_dir();
        Ok(Entry {
            name,
            is_dir,
            size: if is_dir { 0 } else { m.size.unwrap_or(0) },
            mtime: m.mtime.map(i64::from),
        })
    }

    async fn open(&self, path: &str) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        let e = self.stat(path).await?;
        if e.is_dir {
            return Err(RemoteError::NotFound(format!("{path} is a folder")));
        }
        Ok(Arc::new(SftpFile {
            sftp: Arc::clone(&self.sftp),
            reading: Arc::clone(&self.reading),
            heard: Arc::clone(&self.heard),
            host: self.host.clone(),
            path: under(&self.home, path),
            size: e.size,
            listed: AtomicBool::new(false),
            open: StdMutex::new(None),
            open_ahead: StdMutex::new(None),
        }))
    }

    async fn open_listed(&self, path: &str, size: u64) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        Ok(Arc::new(SftpFile {
            sftp: Arc::clone(&self.sftp),
            reading: Arc::clone(&self.reading),
            heard: Arc::clone(&self.heard),
            host: self.host.clone(),
            path: under(&self.home, path),
            size,
            listed: AtomicBool::new(true),
            open: StdMutex::new(None),
            open_ahead: StdMutex::new(None),
        }))
    }

    async fn walk_until(
        &self,
        path: &str,
        limit: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<(String, Entry)>, RemoteError> {
        let mut out = Vec::new();
        let mut stack = vec![String::new()];
        let mut bounds = super::WalkBounds::default();
        while let Some(rel) = stack.pop() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(super::walk_cancelled());
            }
            bounds.enter(&rel)?;
            let dir = if rel.is_empty() {
                path.to_string()
            } else {
                format!("{}/{rel}", path.trim_end_matches('/'))
            };
            for e in self.entries(&dir).await? {
                let child = if rel.is_empty() {
                    e.name.clone()
                } else {
                    format!("{rel}/{}", e.name)
                };
                if e.is_dir {
                    stack.push(child);
                } else {
                    out.push((child, e));
                    if out.len() >= limit {
                        return Ok(out);
                    }
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        match self.stat(to).await {
            Ok(_) => return Err(RemoteError::Exists(format!("{to} already exists"))),
            Err(RemoteError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
        let (src, dst) = (under(&self.home, from), under(&self.home, to));
        let host = self.host.as_str();
        let done = answered(host, "a rename", &self.heard, async {
            self.sftp
                .rename(src.clone(), dst.clone())
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await;
        match done {
            // Something took the name meanwhile, and the file is still where it was.
            Err(e)
                if !matches!(e, RemoteError::NotFound(_))
                    && self.stat(to).await.is_ok()
                    && self.stat(from).await.is_ok() =>
            {
                Err(RemoteError::Exists(format!("{to} already exists ({e})")))
            }
            other => other,
        }
    }

    async fn create_dir(&self, path: &str) -> Result<(), RemoteError> {
        let full = under(&self.home, path);
        let host = self.host.as_str();
        let made = answered(host, "making a folder", &self.heard, async {
            self.sftp
                .create_dir(full.clone())
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await;
        match made {
            Ok(()) => Ok(()),
            // SFTP v3 answers a taken name with a bare FAILURE: look to see what is there.
            Err(e) => match self.stat(path).await {
                Ok(st) if st.is_dir => Ok(()),
                Ok(_) => Err(RemoteError::Exists(format!("{path} is a file"))),
                Err(_) => Err(e),
            },
        }
    }

    async fn put_bytes(&self, path: &str, data: &[u8]) -> Result<(), RemoteError> {
        use tokio::io::AsyncWriteExt;
        let full = under(&self.home, path);
        let host = self.host.as_str();
        let mut out = answered(host, "starting an upload", &self.heard, async {
            self.sftp.create(full).await.map_err(|e| sftp_err(host, e))
        })
        .await?;
        let io = |e: std::io::Error| RemoteError::Io(format!("{host}: writing {path}: {e}"));
        // A whole file, not one step: bounded by its size at a slow 100 kB/s, at least 30 s.
        let limit = Duration::from_secs(30 + data.len() as u64 / 100_000);
        tokio::time::timeout(limit, async {
            out.write_all(data).await.map_err(io)?;
            out.shutdown().await.map_err(io)
        })
        .await
        .unwrap_or_else(|_| {
            Err(RemoteError::Io(format!(
                "{host}: writing {path} took too long"
            )))
        })
    }

    async fn put_file(&self, path: &str, local: &std::path::Path) -> Result<u64, RemoteError> {
        use tokio::io::AsyncWriteExt;
        let mut file = tokio::fs::File::open(local)
            .await
            .map_err(|e| super::local_read_error(local, &e))?;
        let len = file
            .metadata()
            .await
            .map_err(|e| super::local_read_error(local, &e))?
            .len();
        let full = under(&self.home, path);
        let host = self.host.as_str();
        let mut out = answered(host, "starting an upload", &self.heard, async {
            self.sftp.create(full).await.map_err(|e| sftp_err(host, e))
        })
        .await?;
        let io = |e: std::io::Error| RemoteError::Io(format!("{host}: writing {path}: {e}"));
        tokio::time::timeout(super::write_limit(len), async {
            let sent = tokio::io::copy(&mut file, &mut out).await.map_err(io)?;
            out.shutdown().await.map_err(io)?;
            Ok(sent)
        })
        .await
        .unwrap_or_else(|_| {
            Err(RemoteError::Io(format!(
                "{host}: writing {path} took too long"
            )))
        })
    }

    async fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        let full = under(&self.home, path);
        let host = self.host.as_str();
        answered(host, "removing a file", &self.heard, async {
            self.sftp
                .remove_file(full)
                .await
                .map_err(|e| sftp_err(host, e))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_waited_for_while_the_server_sends_and_not_when_it_is_silent() {
        let heard = Arc::<Heard>::default();
        let answer = |after: u64| async move {
            tokio::time::sleep(Duration::from_secs(after)).await;
            Ok(7)
        };
        // Others' data comes in for three minutes before this one's.
        let h = Arc::clone(&heard);
        let server = tokio::spawn(async move {
            for _ in 0..18 {
                tokio::time::sleep(Duration::from_secs(10)).await;
                h.0.fetch_add(1000, Ordering::Relaxed);
            }
        });
        assert_eq!(
            answered("s", "a read", &heard, answer(185)).await.unwrap(),
            7
        );
        server.await.unwrap();
        // Nothing at all: ended after 30 s.
        let since = tokio::time::Instant::now();
        let e = answered("s", "a read", &heard, answer(3600))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("no answer to a read"), "{e}");
        assert!(
            since.elapsed() <= STEP + Duration::from_secs(1),
            "{:?}",
            since.elapsed()
        );
    }

    #[test]
    fn a_denied_request_is_not_a_failed_sign_in() {
        let denied = russh_sftp::client::error::Error::IO("Permission denied".into());
        let mapped = sftp_err("nas:22", denied);
        assert!(!matches!(mapped, RemoteError::Auth(_)), "{mapped:?}");
        assert!(!mapped.to_string().starts_with("Sign-in failed"));
        assert!(mapped.to_string().contains("permission denied"));
        assert!(!crate::sources::pool::is_transient(&mapped));
        let gone = russh_sftp::client::error::Error::IO("No such file".into());
        assert!(matches!(sftp_err("nas:22", gone), RemoteError::NotFound(_)));
    }

    /// `docker run -d -p 2222:22 -v <dir>:/home/t/data atmoz/sftp t:t:1000`, then
    /// `PS4UPLOAD_SFTP_TEST=127.0.0.1:2222`. The first connection is refused with the host key's
    /// fingerprint; accepted, the server meets the contract; a different key is refused.
    #[tokio::test]
    #[ignore = "needs an SFTP server; see the doc comment"]
    async fn sftp_trusts_on_first_use_then_meets_the_contract() {
        let Ok(addr) = std::env::var("PS4UPLOAD_SFTP_TEST") else {
            return;
        };
        let (host, port) = addr.split_once(':').unwrap();
        let mut conn = crate::sources::store::conn("t", crate::sources::store::Protocol::Sftp);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = "t".into();
        let secret = Secret::Password {
            password: "t".into(),
        };
        let fingerprint = match SftpFs::connect(&conn, &secret).await {
            Err(RemoteError::HostKey {
                fingerprint,
                changed: false,
            }) => fingerprint,
            Err(e) => panic!("expected an unknown key, got {e}"),
            Ok(_) => panic!("an unknown host key must not be trusted"),
        };
        assert!(fingerprint.starts_with("SHA256:"));
        conn.host_key = Some(fingerprint);
        let fs = SftpFs::connect(&conn, &secret).await.unwrap();
        crate::sources::contract::check(&fs, "/data").await;
        let wrong = Secret::Password {
            password: "nope".into(),
        };
        assert!(matches!(
            SftpFs::connect(&conn, &wrong).await,
            Err(RemoteError::Auth(_))
        ));
        conn.host_key = Some("SHA256:someone-else".into());
        assert!(matches!(
            SftpFs::connect(&conn, &secret).await,
            Err(RemoteError::HostKey { changed: true, .. })
        ));
    }

    /// The server of the test above, behind a slow line or not, with a file `data/big.bin` of at least
    /// 8 MiB: `PS4UPLOAD_SFTP_BIG_TEST=127.0.0.1:2222`, and `PS4UPLOAD_SFTP_BIG_FILE` the same file
    /// here. Read as an upload does, in pieces of 4 MiB, by two readers. russh-sftp ended an answer after
    /// 10 s, so a server under about 400 KB/s failed.
    #[tokio::test]
    #[ignore = "needs an SFTP server; see the doc comment"]
    async fn a_big_file_comes_whole_and_only_once() {
        let (Ok(addr), Ok(local)) = (
            std::env::var("PS4UPLOAD_SFTP_BIG_TEST"),
            std::env::var("PS4UPLOAD_SFTP_BIG_FILE"),
        ) else {
            return;
        };
        let (host, port) = addr.split_once(':').unwrap();
        let mut conn = crate::sources::store::conn("t", crate::sources::store::Protocol::Sftp);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = "t".into();
        let secret = Secret::Password {
            password: "t".into(),
        };
        if let Err(RemoteError::HostKey { fingerprint, .. }) = SftpFs::connect(&conn, &secret).await
        {
            conn.host_key = Some(fingerprint);
        }
        let fs = SftpFs::connect(&conn, &secret).await.unwrap();
        let want = std::fs::read(local).unwrap();
        let before = fs.heard.0.load(Ordering::Relaxed);
        let t = std::time::Instant::now();
        let half = (want.len() / 2) as u64;
        let read = |from: u64, to: u64| {
            let fs = &fs;
            async move {
                let file = fs.open("/data/big.bin").await.unwrap();
                let mut out = Vec::new();
                while from + (out.len() as u64) < to {
                    let at = from + out.len() as u64;
                    let d = file.read_at(at, (to - at).min(4 << 20)).await.unwrap();
                    assert!(!d.is_empty());
                    out.extend(d);
                }
                out
            }
        };
        let (a, b) = tokio::join!(read(0, half), read(half, want.len() as u64));
        assert!([a, b].concat() == want, "other bytes than the file has");
        let came = fs.heard.0.load(Ordering::Relaxed) - before;
        eprintln!(
            "{} bytes in {:?}, {came} came over the line, second channel: {}",
            want.len(),
            t.elapsed(),
            fs.reading.reads.get().is_some_and(|r| r.is_some())
        );
        if fs.reading.reads.get().is_some_and(|r| r.is_some()) {
            assert!(
                came < want.len() as u64 * 101 / 100 + (64 << 10),
                "{came} bytes came"
            );
        }
    }

    /// A folder outside the user's home (Discord report, 2026-10-30: the start folder "No such
    /// file"). `docker run -d -p 2223:2222 -e USER_NAME=t -e USER_PASSWORD=t
    /// -e PASSWORD_ACCESS=true lscr.io/linuxserver/openssh-server` (home /config, not chrooted),
    /// with `/srv/games/sub/a.txt` ("hello\n") readable by t; then
    /// `PS4UPLOAD_SFTP_ROOT_TEST=127.0.0.1:2223`.
    #[tokio::test]
    #[ignore = "needs an SFTP server; see the doc comment"]
    async fn sftp_from_root_reaches_folders_outside_home() {
        let Ok(addr) = std::env::var("PS4UPLOAD_SFTP_ROOT_TEST") else {
            return;
        };
        let (host, port) = addr.split_once(':').unwrap();
        let mut conn = crate::sources::store::conn("t", crate::sources::store::Protocol::Sftp);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = "t".into();
        let secret = Secret::Password {
            password: "t".into(),
        };
        if let Err(RemoteError::HostKey { fingerprint, .. }) = SftpFs::connect(&conn, &secret).await
        {
            conn.host_key = Some(fingerprint);
        }

        // Saved before 9.11: paths are under the login folder, so /srv is out of reach.
        let old = SftpFs::connect(&conn, &secret).await.unwrap();
        assert_eq!(old.login_dir().as_deref(), Some("/config"));
        assert!(matches!(
            old.list("/srv/games", None).await,
            Err(RemoteError::NotFound(_))
        ));

        conn.from_root = true;
        let fs = SftpFs::connect(&conn, &secret).await.unwrap();
        assert_eq!(fs.login_dir().as_deref(), Some("/config"));
        let names: Vec<String> = fs
            .list("/srv/games", None)
            .await
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(names.contains(&"sub".to_string()), "{names:?}");
        assert_eq!(fs.stat("/srv/games/sub/a.txt").await.unwrap().size, 6);
        let f = fs.open("/srv/games/sub/a.txt").await.unwrap();
        assert_eq!(f.read_at(0, 6).await.unwrap(), b"hello\n");
        // The login folder is still where it was, now by its own path.
        assert!(fs.list("/config", None).await.is_ok());
    }
}
