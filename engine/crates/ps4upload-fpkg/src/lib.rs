//! PS4 fake packages: read one back as its files, merge a game with its update, and write a game
//! as a PS4 fake package the console's installer takes.
//!
//! Vendored from PS5Upload's `ps5upload-fpkg` crate (github.com/phantomptr/ps5upload, the same
//! author and licence; taken at `3ff1c0a14`), trimmed to the PS4 parts: the PS5 image and package
//! writers, the asset packs and every native library are left out. The few `ps5upload-pkg`
//! helpers it used (`param.sfo` values, package kinds, versions) are in [`sfo`] and [`kind`].
//! Each module keeps its credits: the PS4 format follows fthdgn-gh/Alembic (GPL-3.0-or-later)
//! and maxton/LibOrbisPkg (LGPL-3.0), as the module headers say. The built-in key values in
//! [`keys`] (no code) were taken from SvenGDK/LibProsperoPKG (GPL-3.0), whose packages also
//! served as the reference the license entries and entry digests were checked against.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub mod addon_ids;
pub mod cnt;
pub mod crypto;
pub mod durable;
pub mod keys;
pub mod kind;
pub mod languages;
pub mod license;
pub mod pfs_source;
pub mod ps4_app_pkg;
pub mod ps4_merge;
pub mod ps4_pkg;
pub mod ps4_pkg_write;
pub mod ps4_trophy;
pub mod sfo;
pub mod source;
pub mod space;
pub mod workshop;
pub mod xts;

/// The most a reader reserves up front for a buffer whose length comes from an image's own
/// records (it still grows to the real size): a damaged image cannot make us reserve gigabytes.
pub const PREALLOC_CAP: usize = 8 << 20;

/// How much to reserve up front for a `len` read from an image's records: `len`, at most
/// [`PREALLOC_CAP`].
pub fn prealloc(len: usize) -> usize {
    len.min(PREALLOC_CAP)
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Format(String),
    /// The caller asked to stop.
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

pub(crate) fn be64(b: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(b[at..at + 8].try_into().unwrap())
}

pub(crate) fn format_err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Format(msg.into()))
}

/// Bytes that can be read at any offset: a file, or a view into one.
pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// A package or image, read by offset.
pub struct PkgFile {
    file: Box<dyn ReadSeek>,
    len: u64,
}

impl PkgFile {
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self::from_reader(Box::new(file), len))
    }

    /// Any seekable bytes of known length.
    pub fn from_reader(file: Box<dyn ReadSeek>, len: u64) -> Self {
        Self { file, len }
    }

    /// The reader this was made from, back.
    pub fn into_reader(self) -> Box<dyn ReadSeek> {
        self.file
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Exactly `len` bytes at `off`, or an error if the file is shorter.
    pub fn read_at(&mut self, off: u64, len: usize) -> Result<Vec<u8>> {
        let end = off.checked_add(len as u64);
        if end.is_none_or(|e| e > self.len) {
            return format_err(format!(
                "read of {len} bytes at {off:#x} past end {:#x}",
                self.len
            ));
        }
        self.file.seek(SeekFrom::Start(off))?;
        let mut buf = vec![0u8; len];
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }
}

#[cfg(test)]
mod prealloc_tests {
    use super::*;

    #[test]
    fn reserves_the_length_up_to_the_cap() {
        assert_eq!(prealloc(0), 0);
        assert_eq!(prealloc(4096), 4096);
        assert_eq!(prealloc(PREALLOC_CAP), PREALLOC_CAP);
        assert_eq!(prealloc(usize::MAX), PREALLOC_CAP);
    }
}

// Test scratch paths removed when the test process exits.
#[cfg(test)]
#[path = "../../../test-support/test_tmp.rs"]
mod test_tmp;
