//! SMB2/3 shares through [`RemoteFs`], on the pure-Rust `smb2` crate.
//!
//! One signed-in session per connection. Metadata calls (list, stat) take the session in turn;
//! an opened file owns its own reader, whose positioned reads run concurrently — a streamed
//! install keeps several in flight, as `smb_range` always did.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Mutex;

use super::store::{Connection, Secret};
use super::{Entry, Page, RemoteError, RemoteFile, RemoteFs};

type PendingClose = tokio::task::JoinHandle<Result<(), smb2::Error>>;
type PendingCloses = Arc<std::sync::Mutex<Vec<PendingClose>>>;

pub struct SmbFs {
    session: Mutex<(smb2::SmbClient, smb2::Tree)>,
    host: String,
    pending_closes: PendingCloses,
    pages: super::Pages,
}

#[derive(Serialize)]
pub struct Share {
    pub name: String,
    pub comment: String,
}

fn server_addr(host: &str, port: u16) -> String {
    let mut h = host.trim();
    for scheme in ["smb://", "cifs://", "//", "\\\\"] {
        // `get`: a host named in Chinese has no letter boundary there (#663).
        if h.get(..scheme.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
        {
            h = &h[scheme.len()..];
        }
    }
    let h = h.split(['/', '\\']).next().unwrap_or(h);
    if h.starts_with('[') {
        let end = h.find(']').map(|i| i + 1).unwrap_or(h.len());
        format!("{}:{port}", &h[..end])
    } else if h.matches(':').count() > 1 {
        format!("[{h}]:{port}")
    } else {
        format!("{}:{port}", h.split(':').next().unwrap_or(h))
    }
}

fn credentials(secret: &Secret) -> &str {
    match secret {
        Secret::Password { password } => password,
        _ => "",
    }
}

fn map_err(host: &str, e: smb2::Error) -> RemoteError {
    use smb2::ErrorKind as K;
    let msg = e.to_string();
    match e.kind() {
        K::AuthRequired | K::SigningRequired => RemoteError::Auth(msg),
        K::AccessDenied => RemoteError::Io(format!("SMB permission denied: {msg}")),
        K::NotFound | K::NotADirectory => RemoteError::NotFound(msg),
        K::ConnectionLost | K::TimedOut => RemoteError::Unreachable(format!("{host}: {msg}")),
        _ => RemoteError::Io(msg),
    }
}

/// A tree connect that failed: no share by that name says so in words (the server's own
/// "STATUS_BAD_NETWORK_NAME during TreeConnect" means nothing to most people).
fn share_err(host: &str, share: &str, e: smb2::Error) -> RemoteError {
    if e.status() == Some(smb2::types::status::NtStatus::BAD_NETWORK_NAME) {
        return RemoteError::NotFound(no_share_message(share));
    }
    map_err(host, e)
}

fn no_share_message(share: &str) -> String {
    format!("No share named '{share}' on this server (STATUS_BAD_NETWORK_NAME).")
}

/// The share-relative form the crate takes: "/games/x" → "games/x", "/" → "".
fn share_path(p: &str) -> String {
    p.trim_matches('/').to_string()
}

fn mtime(t: smb2::pack::FileTime) -> Option<i64> {
    // 100 ns ticks since 1601; zero means unknown.
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    (t.0 > EPOCH_DIFF).then(|| ((t.0 - EPOCH_DIFF) / 10_000_000) as i64)
}

async fn sign_in(
    conn: &Connection,
    secret: &Secret,
) -> Result<(smb2::SmbClient, String), RemoteError> {
    let addr = server_addr(&conn.host, conn.port);
    let client = smb2::connect(&addr, &conn.user, credentials(secret))
        .await
        .map_err(|e| match e.kind() {
            smb2::ErrorKind::Io | smb2::ErrorKind::TimedOut | smb2::ErrorKind::ConnectionLost => {
                RemoteError::Unreachable(format!("{addr}: {e}"))
            }
            smb2::ErrorKind::AccessDenied => RemoteError::Auth(e.to_string()),
            _ => map_err(&addr, e),
        })?;
    Ok((client, addr))
}

pub async fn list_shares(conn: &Connection, secret: &Secret) -> Result<Vec<Share>, RemoteError> {
    let (mut client, addr) = sign_in(conn, secret).await?;
    let shares = client.list_shares().await.map_err(|e| map_err(&addr, e))?;
    Ok(shares
        .into_iter()
        .filter(|s| !s.name.ends_with('$'))
        .map(|s| Share {
            name: s.name,
            comment: s.comment,
        })
        .collect())
}

impl SmbFs {
    pub async fn connect(conn: &Connection, secret: &Secret) -> Result<Self, RemoteError> {
        let (mut client, addr) = sign_in(conn, secret).await?;
        let share = conn.share.trim_matches(['/', '\\']);
        let tree = client
            .connect_share(share)
            .await
            .map_err(|e| share_err(&addr, share, e))?;
        ps4upload_core::clog!(Info, "sources", "remote smb: signed in to {addr}");
        Ok(Self {
            session: Mutex::new((client, tree)),
            host: addr,
            pending_closes: Arc::default(),
            pages: Default::default(),
        })
    }

    /// Opens `path`, with the session held only to take what the open needs: the crate sends for
    /// many tasks at once, and with the session held to the server's answer the files of an upload
    /// were opened one round trip after another, however many readers it had.
    async fn reader(&self, path: &str) -> Result<smb2::FileReader, RemoteError> {
        let opened = {
            let s = self.session.lock().await;
            let (client, tree) = &*s;
            client.connection_for(tree).map(|c| (c, tree.clone()))
        };
        if let Ok((conn, tree)) = opened {
            match Arc::new(tree).open_file_reader(conn, path).await {
                // Behind a link to another share: the client below follows it.
                Err(e) if e.kind() == smb2::ErrorKind::DfsReferral => {}
                r => return r.map_err(|e| map_err(&self.host, e)),
            }
        }
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        client
            .open_file_reader(tree, path)
            .await
            .map_err(|e| map_err(&self.host, e))
    }

    /// Waits for every file that is still being closed.
    async fn finish_closes(&self) -> Result<(), RemoteError> {
        self.closes(|_| true).await
    }

    /// What became of the files closed by now, without waiting for the others.
    async fn finished_closes(&self) -> Result<(), RemoteError> {
        self.closes(|close| close.is_finished()).await
    }

    async fn closes(&self, which: impl Fn(&PendingClose) -> bool) -> Result<(), RemoteError> {
        let pending: Vec<_> = {
            let mut all = self
                .pending_closes
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let (now, later) = std::mem::take(&mut *all).into_iter().partition(which);
            *all = later;
            now
        };
        let mut error = None;
        for close in pending {
            match close.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    error.get_or_insert_with(|| map_err(&self.host, e));
                }
                Err(e) => {
                    error.get_or_insert_with(|| RemoteError::Io(format!("SMB close failed: {e}")));
                }
            }
        }
        error.map_or(Ok(()), Err)
    }

    async fn entries(&self, path: &str) -> Result<Vec<Entry>, RemoteError> {
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        let mut list: Vec<Entry> = client
            .list_directory(tree, &share_path(path))
            .await
            .map_err(|e| map_err(&self.host, e))?
            .into_iter()
            .filter(|e| e.name != "." && e.name != "..")
            .map(|e| Entry {
                mtime: mtime(e.modified),
                name: e.name,
                is_dir: e.is_directory,
                size: e.size,
            })
            .collect();
        list.sort_by_key(|e| e.name.to_lowercase());
        Ok(list)
    }
}

struct SmbFile {
    reader: Option<smb2::FileReader>,
    runtime: tokio::runtime::Handle,
    pending_closes: PendingCloses,
    size: u64,
    host: String,
}

// smb2 closes a dropped FileReader on its own, but nothing can wait for that. Closing it here lets
// finish_closes wait, so a rename or delete of a game's folder doesn't meet a handle still open
// from a metadata read.
impl Drop for SmbFile {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            let close = self.runtime.spawn(async move { reader.close().await });
            self.pending_closes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(close);
        }
    }
}

#[async_trait::async_trait]
impl RemoteFile for SmbFile {
    fn size(&self) -> u64 {
        self.size
    }
    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        if offset >= self.size || len == 0 {
            return Ok(Vec::new());
        }
        let len = len.min(self.size - offset);
        self.reader
            .as_ref()
            .expect("live SMB reader")
            .read_at(offset, len)
            .await
            .map_err(|e| map_err(&self.host, e))
    }
}

#[async_trait::async_trait]
impl RemoteFs for SmbFs {
    async fn list(&self, path: &str, cursor: Option<String>) -> Result<Page, RemoteError> {
        self.pages.page(path, cursor, || self.entries(path)).await
    }

    async fn stat(&self, path: &str) -> Result<Entry, RemoteError> {
        let name = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        if share_path(path).is_empty() {
            return Ok(Entry {
                name,
                is_dir: true,
                size: 0,
                mtime: None,
            });
        }
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        let info = client
            .stat(tree, &share_path(path))
            .await
            .map_err(|e| map_err(&self.host, e))?;
        Ok(Entry {
            name,
            is_dir: info.is_directory,
            size: info.size,
            mtime: mtime(info.modified),
        })
    }

    async fn open(&self, path: &str) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        // A file already read that wouldn't close says nothing about this one.
        if let Err(e) = self.finished_closes().await {
            ps4upload_core::clog!(
                Warn,
                "sources",
                "remote smb: closing an earlier file on {} failed: {e}",
                self.host
            );
        }
        let reader = self.reader(&share_path(path)).await?;
        let size = reader.size();
        Ok(Arc::new(SmbFile {
            reader: Some(reader),
            runtime: tokio::runtime::Handle::current(),
            pending_closes: self.pending_closes.clone(),
            size,
            host: self.host.clone(),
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

    /// SMB's rename does not replace a file already there (it answers "name collision"); the
    /// target is checked first all the same.
    async fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        match self.stat(to).await {
            Ok(_) => return Err(RemoteError::Exists(format!("{to} already exists"))),
            Err(RemoteError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
        self.finish_closes().await?;
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        client
            .rename(tree, &share_path(from), &share_path(to))
            .await
            .map_err(|e| map_err(&self.host, e))
    }

    async fn create_dir(&self, path: &str) -> Result<(), RemoteError> {
        let made = {
            let mut s = self.session.lock().await;
            let (client, tree) = &mut *s;
            client.create_directory(tree, &share_path(path)).await
        };
        match made.map_err(|e| map_err(&self.host, e)) {
            Ok(()) => Ok(()),
            // Taken: fine when it is a folder.
            Err(e) => match self.stat(path).await {
                Ok(st) if st.is_dir => Ok(()),
                Ok(_) => Err(RemoteError::Exists(format!("{path} is a file"))),
                Err(_) => Err(e),
            },
        }
    }

    async fn put_bytes(&self, path: &str, data: &[u8]) -> Result<(), RemoteError> {
        self.finish_closes().await?;
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        client
            .write_file_pipelined(tree, &share_path(path), data)
            .await
            .map(|_| ())
            .map_err(|e| map_err(&self.host, e))
    }

    async fn put_file(&self, path: &str, local: &std::path::Path) -> Result<u64, RemoteError> {
        use std::io::Read;
        /// One piece read from the disk and handed to the writes.
        const PIECE: usize = 1 << 20;
        let mut file =
            std::fs::File::open(local).map_err(|e| super::local_read_error(local, &e))?;
        self.finish_closes().await?;
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        let mut next = || {
            let mut piece = vec![0u8; PIECE];
            let mut filled = 0;
            // Whole pieces: a short read is not the end of the file.
            while filled < PIECE {
                match file.read(&mut piece[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => return Some(Err(e)),
                }
            }
            piece.truncate(filled);
            (filled > 0).then_some(Ok(piece))
        };
        client
            .write_file_streamed(tree, &share_path(path), &mut next)
            .await
            .map_err(|e| map_err(&self.host, e))
    }

    async fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        self.finish_closes().await?;
        let mut s = self.session.lock().await;
        let (client, tree) = &mut *s;
        client
            .delete_file(tree, &share_path(path))
            .await
            .map_err(|e| map_err(&self.host, e))
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_denied_request_is_not_a_failed_sign_in() {
        let error = smb2::Error::Protocol {
            status: smb2::types::status::NtStatus::ACCESS_DENIED,
            command: smb2::types::Command::SetInfo,
        };
        let mapped = map_err("nas", error);
        assert!(!matches!(mapped, RemoteError::Auth(_)));
        assert!(mapped.to_string().contains("permission"));
    }

    #[test]
    fn a_server_named_in_chinese_gets_its_port() {
        assert_eq!(server_addr("群晖NAS", 445), "群晖NAS:445");
        assert_eq!(server_addr("smb://群晖", 445), "群晖:445");
    }

    #[test]
    fn a_missing_share_is_named_in_words() {
        let error = smb2::Error::Protocol {
            status: smb2::types::status::NtStatus::BAD_NETWORK_NAME,
            command: smb2::types::Command::TreeConnect,
        };
        let e = share_err("nas:445", "XXX", error);
        let msg = e.to_string();
        assert!(
            msg.starts_with("No share named 'XXX' on this server"),
            "{msg}"
        );
        // The hint still finds it, and explains where the folders go.
        assert!(crate::sources::hints::hint_for(&e)
            .unwrap()
            .contains("first folder name only"));
        let other = smb2::Error::Protocol {
            status: smb2::types::status::NtStatus::ACCESS_DENIED,
            command: smb2::types::Command::TreeConnect,
        };
        assert!(share_err("nas:445", "XXX", other)
            .to_string()
            .contains("permission"));
    }

    #[test]
    fn server_addresses_from_what_people_type() {
        assert_eq!(server_addr("nas", 445), "nas:445");
        assert_eq!(server_addr("smb://nas/games", 445), "nas:445");
        assert_eq!(server_addr("\\\\PC\\PS5PKG", 445), "PC:445");
        assert_eq!(server_addr("10.0.0.5:4450", 445), "10.0.0.5:445");
        assert_eq!(server_addr("fe80::1", 445), "[fe80::1]:445");
        assert_eq!(server_addr("[fe80::1]", 1445), "[fe80::1]:1445");
        assert_eq!(share_path("/games/ps4/"), "games/ps4");
        assert_eq!(share_path("/"), "");
    }

    /// `docker run -d -p 1445:445 dperson/samba -s "games;/share;yes;no;yes"` with a file or two
    /// in /share, then `PS4UPLOAD_SAMBA_TEST=127.0.0.1:1445 cargo test -- --ignored smb_meets`.
    #[tokio::test]
    #[ignore = "needs a Samba server; see the doc comment"]
    async fn smb_meets_the_remote_contract() {
        let Ok(addr) = std::env::var("PS4UPLOAD_SAMBA_TEST") else {
            return;
        };
        let (host, port) = addr.split_once(':').unwrap();
        let mut conn = crate::sources::store::conn("t", crate::sources::store::Protocol::Smb);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = std::env::var("PS4UPLOAD_SAMBA_USER").unwrap_or_default();
        let secret = match std::env::var("PS4UPLOAD_SAMBA_PASS") {
            Ok(password) => Secret::Password { password },
            Err(_) => Secret::None,
        };
        let fs = SmbFs::connect(&conn, &secret).await.unwrap();
        crate::sources::contract::check(&fs, "/").await;
    }
}
