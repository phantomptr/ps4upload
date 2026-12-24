//! A package installed on one PS4, read for the installer of another (`ps4://<address><path>`,
//! Backup & Restore › Match another PS4). The PS4 keeps an installed game's whole package
//! (`/user/app/<title>/app.pkg`, its update's under `/user/patch`, its add-ons' under
//! `/user/addcont`), and only those can be named here. Reading only: nothing on that PS4 changes.
//!
//! The package is the same from the first byte to the last: before each piece its size and time
//! are looked at again, so an update installed meanwhile is an error, never a mix of two. A PS4
//! that does not answer for a moment is asked again.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt};
use ps4upload_ava1::{gen, Client};

use crate::sources::{RemoteError, RemoteFile};

const SCHEME: &str = "ps4://";
/// Pieces asked for at once.
const AT_ONCE: usize = 4;
/// How long a PS4 that does not answer is waited for, between tries.
const WAITS: [Duration; 5] = if cfg!(test) {
    [Duration::from_millis(10); 5]
} else {
    [
        Duration::from_millis(500),
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(4),
        Duration::from_secs(8),
    ]
};

/// The PS4's own storage, then extended storage.
pub const ROOTS: [&str; 3] = ["", "/mnt/ext0", "/mnt/ext1"];

/// What an installed package is, by the folder it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Game,
    Update,
    AddOn,
}

impl What {
    /// Where the PS4 keeps them, below a root.
    pub fn folder(self) -> &'static str {
        match self {
            What::Game => "/user/app",
            What::Update => "/user/patch",
            What::AddOn => "/user/addcont",
        }
    }

    /// The same as `library::Package::kind`.
    pub fn kind(self) -> &'static str {
        match self {
            What::Game => "game",
            What::Update => "update",
            What::AddOn => "addon",
        }
    }
}

/// An installed package on a PS4.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub addr: String,
    pub path: String,
    pub title_id: String,
    pub what: What,
    /// An add-on's folder.
    pub label: Option<String>,
}

pub fn is_console(src: &str) -> bool {
    src.starts_with(SCHEME)
}

pub fn link(addr: &str, path: &str) -> String {
    format!("{SCHEME}{addr}{path}")
}

/// A name the PS4 gives its own files: no separators, nothing to encode.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// `ps4://<address><path>` of an installed package. None for any other file of a PS4.
pub fn parse(src: &str) -> Option<Installed> {
    let rest = src.strip_prefix(SCHEME)?;
    let (addr, path) = rest.split_at(rest.find('/')?);
    if addr.is_empty() || !addr.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let below = ROOTS[1..]
        .iter()
        .find_map(|r| path.strip_prefix(r))
        .unwrap_or(path);
    let what = [What::Game, What::Update, What::AddOn]
        .into_iter()
        .find(|w| {
            below
                .strip_prefix(w.folder())
                .is_some_and(|r| r.starts_with('/'))
        })?;
    let names: Vec<&str> = below[what.folder().len() + 1..].split('/').collect();
    let (title, label, file) = match (what, names.as_slice()) {
        (What::Game | What::Update, [title, file]) => (title, None, file),
        (What::AddOn, [title, label, file]) => (title, Some(label.to_string()), file),
        _ => return None,
    };
    if !crate::games::title_id_ok(title)
        || !label.as_deref().is_none_or(plain)
        || !plain(file)
        || !file.to_ascii_lowercase().ends_with(".pkg")
    {
        return None;
    }
    Some(Installed {
        addr: addr.to_string(),
        path: path.to_string(),
        title_id: title.to_string(),
        what,
        label,
    })
}

/// A file on a PS4 as a package source.
pub struct ConsoleSource {
    client: Arc<Client>,
    addr: String,
    path: String,
    size: u64,
    mtime: u64,
}

impl ConsoleSource {
    pub async fn open(
        client: Arc<Client>,
        addr: &str,
        path: &str,
    ) -> Result<ConsoleSource, ava1::Ava1Error> {
        let s = client.fs_stat(addr, path).await?;
        Ok(Self::again(client, addr, path, s.size, s.mtime))
    }

    /// The one opened earlier, `size` bytes from `mtime`: nothing is asked of the PS4 until it is
    /// read, and then it has to be the same still.
    pub fn again(
        client: Arc<Client>,
        addr: &str,
        path: &str,
        size: u64,
        mtime: u64,
    ) -> ConsoleSource {
        ConsoleSource {
            client,
            addr: addr.to_string(),
            path: path.to_string(),
            size,
            mtime,
        }
    }

    pub fn link(&self) -> String {
        link(&self.addr, &self.path)
    }

    pub fn stamp(&self) -> (u64, u64) {
        (self.size, self.mtime)
    }

    /// Exactly `len` bytes at `at`.
    async fn piece(&self, at: u64, len: u64) -> Result<Vec<u8>, ava1::Ava1Error> {
        let mut out = Vec::with_capacity(len as usize);
        while (out.len() as u64) < len {
            let left = (len - out.len() as u64).min(u64::from(gen::FS_READ_MAX)) as u32;
            let from = at + out.len() as u64;
            let r = self
                .client
                .fs_read_flags(&self.addr, &self.path, from, left, gen::FSR_UNSAFE)
                .await?;
            if r.data.is_empty() {
                break;
            }
            out.extend(r.data);
        }
        Ok(out)
    }

    /// `len` bytes at `at`; Ok(None): it is not the file that was opened any more.
    async fn try_read(&self, at: u64, len: u64) -> Result<Option<Vec<u8>>, ava1::Ava1Error> {
        let step = u64::from(gen::FS_READ_MAX);
        let pieces = (0..len.div_ceil(step)).map(|i| {
            let from = i * step;
            self.piece(at + from, step.min(len - from))
        });
        let got: Vec<Vec<u8>> = futures_util::stream::iter(pieces)
            .buffered(AT_ONCE)
            .try_collect()
            .await?;
        // Looked at after the read: what was read before a change is not the old file's.
        let s = self.client.fs_stat(&self.addr, &self.path).await?;
        let out = got.concat();
        Ok(((s.size, s.mtime) == self.stamp() && out.len() as u64 == len).then_some(out))
    }
}

#[async_trait::async_trait]
impl RemoteFile for ConsoleSource {
    fn size(&self) -> u64 {
        self.size
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let len = len.min(self.size.saturating_sub(offset));
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut waits = WAITS.iter();
        loop {
            match self.try_read(offset, len).await {
                Ok(Some(b)) => return Ok(b),
                Ok(None) => {
                    return Err(RemoteError::Io(format!(
                        "{} changed on the PS4 while it was read",
                        self.path
                    )))
                }
                // The PS4 said no: asking again changes nothing.
                Err(e) if matches!(e, ava1::Ava1Error::Refused { .. }) => {
                    return Err(if crate::is_missing(&e) {
                        RemoteError::NotFound(format!("{} is no longer on the PS4", self.path))
                    } else {
                        RemoteError::Io(e.to_string())
                    })
                }
                Err(e) => match waits.next() {
                    Some(w) => tokio::time::sleep(*w).await,
                    None => return Err(RemoteError::Io(e.to_string())),
                },
            }
        }
    }
}

/// A source read as a plain file, on a blocking thread.
struct Blocking {
    file: Arc<dyn RemoteFile>,
    rt: tokio::runtime::Handle,
    at: u64,
}

impl std::io::Read for Blocking {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let got = self
            .rt
            .block_on(self.file.read_at(self.at, buf.len() as u64))
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        buf[..got.len()].copy_from_slice(&got);
        self.at += got.len() as u64;
        Ok(got.len())
    }
}

impl std::io::Seek for Blocking {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom as S;
        let at = match to {
            S::Start(n) => Some(n),
            S::Current(d) => self.at.checked_add_signed(d),
            S::End(d) => self.file.size().checked_add_signed(d),
        };
        self.at = at.ok_or_else(|| std::io::Error::other("a place before the start"))?;
        Ok(self.at)
    }
}

/// Whether any PS4 that takes homemade packages can use this one: its image opens with the keys
/// every such package has. A package from the store does not: it stays locked to the PS4 that
/// downloaded it. False too where that cannot be told (an add-on that is only a licence).
pub async fn works_anywhere(file: Arc<dyn RemoteFile>, content_id: String) -> Result<bool, String> {
    let rt = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let len = file.size();
        let mut pkg =
            ps4upload_fpkg::PkgFile::from_reader(Box::new(Blocking { file, rt, at: 0 }), len);
        ps4upload_fpkg::ps4_pkg::zero_passcode_image(&mut pkg, len, &content_id)
            .map(|r| r == Some(true))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ps4upload_ava1::test_node::TestNode;

    #[test]
    fn only_installed_packages_can_be_named() {
        let g = parse("ps4://192.0.2.1/user/app/CUSA00001/app.pkg").unwrap();
        assert_eq!((g.addr.as_str(), g.what), ("192.0.2.1", What::Game));
        assert_eq!(g.path, "/user/app/CUSA00001/app.pkg");
        let u = parse("ps4://ps4/mnt/ext0/user/patch/CUSA00001/patch.pkg").unwrap();
        assert_eq!((u.what, u.title_id.as_str()), (What::Update, "CUSA00001"));
        let a = parse("ps4://ps4/user/addcont/CUSA00001/DLC0000000000001/ac.pkg").unwrap();
        assert_eq!(a.label.as_deref(), Some("DLC0000000000001"));
        assert_eq!(parse(&link(&a.addr, &a.path)), Some(a));
        for no in [
            "/user/app/CUSA00001/app.pkg",
            "ps4:///user/app/CUSA00001/app.pkg",
            "ps4://ps4",
            "ps4://ps4/data/pkg/game.pkg",
            "ps4://ps4/user/app/CUSA00001",
            "ps4://ps4/user/app/CUSA00001/app.db",
            "ps4://ps4/user/app/CUSA00001/../x.pkg",
            "ps4://ps4/user/app/../app/x.pkg",
            "ps4://ps4/user/app/CUSA00001/.pkg",
            "ps4://ps4/user/app/CUSA00001/a/app.pkg",
            "ps4://ps4/user/appmeta/CUSA00001/app.pkg",
            "ps4://ps4/user/addcont/CUSA00001/ac.pkg",
            "ps4://ps4/user/addcont/CUSA00001/../ac.pkg",
            "ps4://ps4/user/home/10000001/savedata/a.pkg",
            "ps4://ps4/data/user/app/CUSA00001/app.pkg",
        ] {
            assert_eq!(parse(no), None, "{no}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn it_is_one_package_from_the_first_byte_to_the_last() {
        let node = TestNode::start().await;
        let path = "/user/app/CUSA00001/app.pkg";
        let whole: Vec<u8> = (0..2_000_003u32).map(|i| (i % 251) as u8).collect();
        node.put(path, whole.clone());
        let c = node.client.clone();
        let f = ConsoleSource::open(c.clone(), &node.console(), path)
            .await
            .unwrap();
        assert_eq!(f.size(), 2_000_003);
        // More than one piece, not from the start, and past the end.
        assert_eq!(
            f.read_at(1000, 1_200_000).await.unwrap(),
            whole[1000..1_201_000]
        );
        assert_eq!(f.read_at(2_000_000, 100).await.unwrap(), whole[2_000_000..]);
        assert!(f.read_at(2_000_003, 1).await.unwrap().is_empty());
        // An update took its place, as long as it was: never its bytes.
        let (size, mtime) = f.stamp();
        let old = ConsoleSource::again(c, &node.console(), path, size, mtime + 5);
        let e = old.read_at(0, 10).await.unwrap_err().to_string();
        assert!(e.contains("changed"), "{e}");
        node.put(path, b"short".to_vec());
        assert!(f.read_at(0, 10).await.is_err());
        std::fs::remove_file(node.local_path(path)).unwrap();
        assert!(matches!(
            f.read_at(0, 10).await,
            Err(RemoteError::NotFound(_))
        ));
    }
}
