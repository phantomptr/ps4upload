//! SFTP servers through [`RemoteFs`], on the pure-Rust `russh` + `russh-sftp`.
//!
//! The host key is trusted on first use: the first connection is refused with the key's
//! fingerprint for the user to accept, and a different key later is refused as changed.
//! Paths are under the login folder, as with FTP.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use futures_util::StreamExt;
use russh::client;
use russh::keys::{HashAlg, PublicKeyOrCertificate};
use russh_sftp::client::SftpSession;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::ftp_fs::under;
use super::host_key;
use super::store::{Connection, Secret};
use super::{Entry, Page, RemoteError, RemoteFile, RemoteFs};

/// Longest wait for any one server step.
const STEP: Duration = Duration::from_secs(30);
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
    /// Keeps the SSH connection open for as long as the session is in use.
    _ssh: client::Handle<Tofu>,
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
                Secret::None => ssh.authenticate_none(user.clone()).await,
            };
            r.map_err(|e| RemoteError::Io(e.to_string()))
        })
        .await?;
        if !auth.success() {
            return Err(RemoteError::Auth(format!(
                "{addr} refused the user or password"
            )));
        }
        let sftp = timed(&addr, "starting SFTP", async {
            let channel = ssh
                .channel_open_session()
                .await
                .map_err(|e| RemoteError::Io(e.to_string()))?;
            channel
                .request_subsystem(true, "sftp")
                .await
                .map_err(|e| RemoteError::Io(e.to_string()))?;
            SftpSession::new(channel.into_stream())
                .await
                .map_err(|e| RemoteError::Io(format!("the server has no SFTP: {e}")))
        })
        .await?;
        let login = sftp.canonicalize(".").await.unwrap_or_else(|_| "/".into());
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
            _ssh: ssh,
            pages: Default::default(),
        })
    }

    async fn entries(&self, path: &str) -> Result<Vec<Entry>, RemoteError> {
        let dir = under(&self.home, path);
        let host = self.host.as_str();
        let listed = timed(host, "a folder listing", async {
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
                let target = timed(host, "a file lookup", async {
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
    host: String,
    path: String,
    size: u64,
    /// `size` is the folder listing's, and no read has asked the server about it yet.
    listed: AtomicBool,
    /// The file as the last read left it, and where that was. A read that goes on from there keeps
    /// it: the library asks for the bytes ahead of a reader, and closing the file after every
    /// read threw nearly as many away as it brought.
    open: StdMutex<Option<(russh_sftp::client::fs::File, u64)>>,
}

impl SftpFile {
    /// Whether the file is what its folder listed.
    async fn as_listed(&self) -> Result<(), RemoteError> {
        let host = self.host.as_str();
        let m = timed(host, "a file lookup", async {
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
        let len = len.min(self.size - offset) as usize;
        let host = self.host.as_str();
        let kept = {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            open.take_if(|(_, at)| *at == offset)
        };
        let mut f = match kept {
            Some((f, _)) => f,
            None => {
                timed(host, "a read", async {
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
            let n = timed(host, "a read", async {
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
            *self.open.lock().unwrap_or_else(|e| e.into_inner()) = Some((f, at));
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
        let m = timed(host, "a file lookup", async {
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
            host: self.host.clone(),
            path: under(&self.home, path),
            size: e.size,
            listed: AtomicBool::new(false),
            open: StdMutex::new(None),
        }))
    }

    async fn open_listed(&self, path: &str, size: u64) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        Ok(Arc::new(SftpFile {
            sftp: Arc::clone(&self.sftp),
            host: self.host.clone(),
            path: under(&self.home, path),
            size,
            listed: AtomicBool::new(true),
            open: StdMutex::new(None),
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
        let done = timed(host, "a rename", async {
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
        let made = timed(host, "making a folder", async {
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
        let mut out = timed(host, "starting an upload", async {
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
        let mut out = timed(host, "starting an upload", async {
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
        timed(host, "removing a file", async {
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
