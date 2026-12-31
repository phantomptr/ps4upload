//! An archive on this computer (`.zip`, `.7z`, `.rar`, a tar) as an AVA1 source: its files are
//! extracted here while they stream to the PS4, so they land already unpacked in the chosen
//! folder and the archive itself never travels. After ps5upload-ava1's `zip_source.rs`,
//! `seq.rs` and `rar_source.rs`, essentials only.
//!
//! - **zip**: a random-access [`ava1::source::Source`]; each entry inflates on demand
//!   ([`zip::ZipSource`]).
//! - **7z**: a forward-only [`ava1::seq::SeqSource`], one block at a time
//!   ([`sevenz::SevenzSource`]).
//! - **rar**: a forward-only source decoded by the separate `ps4upload-unrar` program over pipes
//!   ([`rar::RarSource`], [`rar_helper`]); UnRAR is never linked into the engine
//!   (LICENSES/UnRAR-exception.md). Phones have no such program: a `.rar` there says so.
//! - **tar** (`.tar`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2` and their short forms): a plain
//!   `.tar` is random access (its files are byte ranges of it); a compressed one is forward-only
//!   ([`tar::TarSource`]).
//!
//! Exclusions ([`excludes`]): files whose paths match the person's patterns are left out (not
//! in the manifest, skipped or decoded and dropped in a pass); an allow-list (`!*.pkg`) keeps
//! only what matches.
//!
//! Path safety: every entry name goes through [`safe_path`]. A name that climbs out (`..`), is
//! absolute (`/x`, `C:\x`, `\\server\x`) or holds a NUL refuses the whole archive before anything
//! is sent, so nothing is ever written outside the chosen folder. The manifest's own
//! `check_path` runs on top, and the helper checks every path again on the PS4.

pub mod excludes;
pub mod rar;
pub mod rar_helper;
pub mod rar_password;
pub mod sevenz;
pub mod tar;
pub mod time;
pub mod zip;
pub(crate) mod zstd_cap;

use std::io;
use std::path::Path;
use std::sync::Arc;

use ava1::manifest::Manifest;
use ava1::seq::SeqSource;
use ava1::source::Source;

/// The archive formats an upload can extract on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Zip,
    SevenZ,
    Rar,
    /// A tar, plain or compressed (gzip, xz, zstd, bzip2: told by its first bytes).
    Tar,
}

impl Format {
    /// By the file's extension (any case). A multi-part `.rar` is named by its first part
    /// (`name.part1.rar`, or `name.rar` of a `.r00` set).
    pub fn of(path: &Path) -> Option<Format> {
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if tar::TAR_SUFFIXES.iter().any(|s| name.ends_with(s)) {
            return Some(Format::Tar);
        }
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "zip" => Some(Format::Zip),
            "7z" => Some(Format::SevenZ),
            "rar" => Some(Format::Rar),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Rar => "rar",
            Format::Tar => "tar",
        }
    }
}

/// Why an archive cannot be uploaded. Carried inside an `io::Error` (`InvalidData`) so it
/// survives the sender's error chain; the upload turns its `reason` into the transfer's reason.
/// Terminal: retrying the same bytes cannot help.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Fault {
    /// `archive_damaged`, `archive_unsafe`, `archive_encrypted`, `archive_unsupported`,
    /// `archive_password_required`, `archive_password_wrong`, `archive_part_missing` or
    /// `archive_rar_missing`.
    pub reason: &'static str,
    pub message: String,
}

pub const DAMAGED: &str = "archive_damaged";
pub const UNSAFE: &str = "archive_unsafe";
pub const ENCRYPTED: &str = "archive_encrypted";
pub const UNSUPPORTED: &str = "archive_unsupported";
pub const PASSWORD_REQUIRED: &str = "archive_password_required";
pub const PASSWORD_WRONG: &str = "archive_password_wrong";
pub const PART_MISSING: &str = "archive_part_missing";
pub const RAR_MISSING: &str = "archive_rar_missing";
pub const EMPTY: &str = "archive_empty";

/// What `open` needs beyond the path.
#[derive(Clone, Default)]
pub struct OpenOptions {
    /// A `.rar`'s password. Never logged.
    pub password: Option<String>,
    /// Patterns of files to leave out ([`excludes`]).
    pub excludes: Vec<String>,
    /// Stops a long listing (a compressed tar is decoded whole to list it).
    pub cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl OpenOptions {
    pub(crate) fn stopped(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub(crate) fn excluded(&self, rel: &str) -> bool {
        !self.excludes.is_empty() && excludes::is_excluded_strings(Path::new(rel), &self.excludes)
    }

    /// The archive's own folders that stay: not excluded, and under an allow-list only those
    /// that hold a kept file (or that a chosen entry keeps).
    pub(crate) fn kept_dirs(
        &self,
        dirs: Vec<String>,
        files: &[ava1::manifest::Entry],
    ) -> Vec<String> {
        if self.excludes.is_empty() {
            return dirs;
        }
        let picks = excludes::picks_some(&self.excludes);
        dirs.into_iter()
            .filter(|d| {
                if picks {
                    files.iter().any(|f| f.path.starts_with(&format!("{d}/")))
                        || excludes::keeps_empty_dir(d, &self.excludes)
                } else {
                    !self.excluded(d)
                }
            })
            .collect()
    }
}

/// A listing that was stopped.
pub(crate) fn listing_stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

/// A [`Fault`] as an `io::Error`.
pub fn fault(reason: &'static str, message: impl Into<String>) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        Fault {
            reason,
            message: message.into(),
        },
    )
}

/// The [`Fault`] inside an error chain, if any.
pub fn fault_of<'a>(e: &'a (dyn std::error::Error + 'static)) -> Option<&'a Fault> {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(c) = cur {
        if let Some(f) = c.downcast_ref::<Fault>() {
            return Some(f);
        }
        if let Some(io) = c.downcast_ref::<io::Error>() {
            if let Some(f) = io.get_ref().and_then(|i| i.downcast_ref::<Fault>()) {
                return Some(f);
            }
        }
        cur = c.source();
    }
    None
}

/// An entry name as a safe path relative to the chosen folder ('/'-separated), or `None` when
/// it is unsafe: a `..` part, an absolute name (`/x`, `\x`, `C:x`), a NUL, or nothing left.
/// `.` parts and doubled separators are dropped. `backslash_separates`: 7z and RAR archives made
/// on Windows use `\` between folders (a zip never does: there it refuses the name).
pub fn safe_path(name: &str, backslash_separates: bool) -> Option<String> {
    let name = if backslash_separates {
        name.replace('\\', "/")
    } else {
        name.to_string()
    };
    if name.starts_with('/') || name.contains('\0') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in name.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains('\\') {
            return None;
        }
        parts.push(seg);
    }
    // A drive (`C:`) in front is absolute on Windows.
    let first = parts.first()?;
    let b = first.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return None;
    }
    Some(parts.join("/"))
}

/// The folders every file path needs (`a/b/c.txt` needs `a` and `a/b`).
pub(crate) fn parents_of<'a>(files: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for p in files {
        let parts: Vec<&str> = p.split('/').collect();
        let mut acc = String::new();
        for c in &parts[..parts.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(c);
            out.insert(acc.clone());
        }
    }
    out.into_iter().collect()
}

/// A manifest from its folders and files, in [`ava1::manifest::walk`]'s order, every path
/// checked; refuses a path that is both a file and a folder, or two files with one path.
pub(crate) fn manifest_of(
    dirs: impl IntoIterator<Item = String>,
    files: Vec<ava1::manifest::Entry>,
) -> io::Result<Manifest> {
    use crate::gen;
    let mut seen = std::collections::BTreeSet::new();
    for f in &files {
        if !seen.insert(f.path.clone()) {
            return Err(fault(
                UNSUPPORTED,
                format!("two entries of the archive name the same file: {}", f.path),
            ));
        }
    }
    let mut dir_set: std::collections::BTreeSet<String> = dirs.into_iter().collect();
    dir_set.extend(parents_of(files.iter().map(|f| &f.path)));
    if let Some(both) = files.iter().find(|f| dir_set.contains(&f.path)) {
        return Err(fault(
            UNSUPPORTED,
            format!("{} is both a file and a folder in the archive", both.path),
        ));
    }
    let mut entries: Vec<ava1::manifest::Entry> = dir_set
        .into_iter()
        .map(|d| ava1::manifest::Entry {
            kind: gen::ENTRY_DIR,
            mode: 0o755,
            size: 0,
            mtime: 0,
            path: d,
            root: None,
        })
        .chain(files)
        .collect();
    entries.sort_by(|a, b| a.path.split('/').cmp(b.path.split('/')));
    for e in &entries {
        ava1::manifest::check_path(&e.path)
            .map_err(|x| fault(UNSAFE, format!("{}: {x}", e.path)))?;
    }
    if !entries.iter().any(|e| e.kind == gen::ENTRY_FILE) {
        return Err(fault(
            EMPTY,
            "nothing to upload: the archive holds no files, or every file was left out",
        ));
    }
    Ok(Manifest { entries })
}

/// An opened archive, ready to send: what it holds, and how to read it.
pub struct Opened {
    pub format: Format,
    pub manifest: Manifest,
    /// The random-access source (a zip), or a stand-in that is never read when `seq` is set.
    pub source: Arc<dyn Source>,
    /// The forward-only source (7z, rar).
    pub seq: Option<Arc<dyn SeqSource>>,
    /// Files not sent: left out by the exclusions, and links or devices a tar holds.
    pub left_out: u64,
    /// The first [`Fault`] a read of this archive hit. The sender words a read error again on
    /// its way out (`"<path>: <error>"`), which drops the typed [`Fault`]; this keeps it.
    pub faults: Faults,
}

/// The first [`Fault`] seen by the reads of one archive.
#[derive(Clone, Default)]
pub struct Faults(Arc<std::sync::Mutex<Option<Fault>>>);

impl Faults {
    fn note<T>(&self, r: io::Result<T>) -> io::Result<T> {
        if let Err(e) = &r {
            if let Some(f) = fault_of(e) {
                let mut slot = self.0.lock().unwrap_or_else(|p| p.into_inner());
                slot.get_or_insert_with(|| f.clone());
            }
        }
        r
    }

    /// The first fault, if any read hit one.
    pub fn first(&self) -> Option<Fault> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

/// A [`Source`] that notes the faults its reads hit.
struct Noted {
    inner: Arc<dyn Source>,
    faults: Faults,
}

struct NotedRead {
    inner: Box<dyn ava1::source::ReadAt>,
    faults: Faults,
}

impl ava1::source::ReadAt for NotedRead {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.faults.note(self.inner.read_at(off, buf))
    }
    fn stamp(&mut self) -> Option<ava1::source::FileStamp> {
        self.inner.stamp()
    }
}

impl Source for Noted {
    fn open(&self, rel: &str) -> io::Result<Box<dyn ava1::source::ReadAt>> {
        let inner = self.faults.note(self.inner.open(rel))?;
        Ok(Box::new(NotedRead {
            inner,
            faults: self.faults.clone(),
        }))
    }
    fn list(&self, rel: &str) -> io::Result<Vec<(String, ava1::source::SourceMeta)>> {
        self.inner.list(rel)
    }
    fn stat(&self, rel: &str) -> io::Result<ava1::source::SourceMeta> {
        self.inner.stat(rel)
    }
    fn can_reread(&self) -> bool {
        self.inner.can_reread()
    }
    fn close(&self) {
        self.inner.close()
    }
}

/// A [`SeqSource`] that notes the faults its passes hit.
struct NotedSeq {
    inner: Arc<dyn SeqSource>,
    faults: Faults,
}

impl SeqSource for NotedSeq {
    fn pass(
        &self,
        restart: ava1::seq::Restart,
        want: &mut dyn FnMut(&str, u64) -> ava1::seq::Keep,
        sink: &mut dyn ava1::seq::EntrySink,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> io::Result<()> {
        self.faults
            .note(self.inner.pass(restart, want, sink, cancel))
    }
    fn restart_for(&self, file_id: u32) -> ava1::seq::Restart {
        self.inner.restart_for(file_id)
    }
    fn close(&self) {
        self.inner.close()
    }
    fn bytes_skipped(&self) -> u64 {
        self.inner.bytes_skipped()
    }
    fn bytes_to_skip(
        &self,
        restart: ava1::seq::Restart,
        want: &mut dyn FnMut(&str, u64) -> ava1::seq::Keep,
    ) -> Option<u64> {
        self.inner.bytes_to_skip(restart, want)
    }
}

/// Opens `path` as `format` (its extension when `None`) and lists it: reads headers only, never
/// file data. Blocking (a `.rar` starts the helper program): call it off the async runtime.
pub fn open(path: &Path, format: Option<Format>, opts: &OpenOptions) -> io::Result<Opened> {
    let format = match format.or_else(|| Format::of(path)) {
        Some(f) => f,
        None => {
            return Err(fault(
                UNSUPPORTED,
                format!("{} is not a .zip, .7z, .rar or tar", path.display()),
            ))
        }
    };
    type Sources = (Manifest, Arc<dyn Source>, Option<Arc<dyn SeqSource>>, u64);
    let (manifest, source, seq, left_out): Sources = match format {
        Format::Zip => {
            let (m, src, left) = zip::ZipSource::open(path, opts)?;
            (m, Arc::new(src), None, left)
        }
        Format::SevenZ => {
            let (m, src, left) = sevenz::SevenzSource::open(path, opts)?;
            (m, Arc::new(NoSource), Some(Arc::new(src)), left)
        }
        Format::Rar => {
            let (m, src, left) = rar::RarSource::open(path, opts)?;
            (m, Arc::new(NoSource), Some(Arc::new(src)), left)
        }
        Format::Tar => {
            let (m, src, left) = tar::TarSource::open(path, opts)?;
            let src = Arc::new(src);
            if src.sequential() {
                (m, Arc::new(NoSource), Some(src as Arc<dyn SeqSource>), left)
            } else {
                (m, src as Arc<dyn Source>, None, left)
            }
        }
    };
    let faults = Faults::default();
    Ok(Opened {
        format,
        manifest,
        source: Arc::new(Noted {
            inner: source,
            faults: faults.clone(),
        }),
        seq: seq.map(|inner| {
            Arc::new(NotedSeq {
                inner,
                faults: faults.clone(),
            }) as Arc<dyn SeqSource>
        }),
        left_out,
        faults,
    })
}

/// `SendOptions.seq` replaces the readers, so the sender's `Source` is never read; it only has
/// to exist.
pub struct NoSource;

impl Source for NoSource {
    fn open(&self, rel: &str) -> io::Result<Box<dyn ava1::source::ReadAt>> {
        Err(io::Error::other(format!(
            "{rel}: a forward-only archive has no random access"
        )))
    }
    fn list(&self, _rel: &str) -> io::Result<Vec<(String, ava1::source::SourceMeta)>> {
        Ok(Vec::new())
    }
    fn stat(&self, rel: &str) -> io::Result<ava1::source::SourceMeta> {
        Err(io::Error::other(format!("{rel}: no random access")))
    }
}

/// Test scratch files, removed when dropped.
#[cfg(test)]
pub(crate) struct Scratch(pub std::path::PathBuf);

#[cfg(test)]
impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "p4a-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Scratch(p)
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_by_extension() {
        assert_eq!(Format::of(Path::new("/a/Game.ZIP")), Some(Format::Zip));
        assert_eq!(Format::of(Path::new("g.7z")), Some(Format::SevenZ));
        assert_eq!(Format::of(Path::new("g.part1.rar")), Some(Format::Rar));
        assert_eq!(Format::of(Path::new("g.tar")), Some(Format::Tar));
        assert_eq!(Format::of(Path::new("g.TAR.GZ")), Some(Format::Tar));
        assert_eq!(Format::of(Path::new("g.tzst")), Some(Format::Tar));
        assert_eq!(Format::of(Path::new("g.gz")), None);
        assert_eq!(Format::of(Path::new("noext")), None);
    }

    #[test]
    fn safe_paths_stay_inside_the_folder() {
        assert_eq!(safe_path("a/b.txt", false).as_deref(), Some("a/b.txt"));
        assert_eq!(safe_path("./a//b.txt", false).as_deref(), Some("a/b.txt"));
        assert_eq!(safe_path("a\\b.txt", true).as_deref(), Some("a/b.txt"));
        for bad in [
            "../x",
            "a/../../x",
            "a/..",
            "/etc/passwd",
            "C:/Windows/x",
            "c:x",
            "a\0b",
            "",
            ".",
            "./",
        ] {
            assert_eq!(safe_path(bad, false), None, "{bad:?}");
        }
        // A zip never separates with `\`: such a name is refused, not split.
        assert_eq!(safe_path("a\\..\\x", false), None);
        assert_eq!(safe_path("..\\x", true), None);
        assert_eq!(safe_path("\\\\server\\share\\x", true), None);
        assert_eq!(safe_path("C:\\x", true), None);
    }

    #[test]
    fn a_fault_is_found_inside_an_io_error() {
        let e = fault(UNSAFE, "x");
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSAFE));
        let plain = io::Error::other("disk");
        assert!(fault_of(&plain).is_none());
    }

    #[test]
    fn an_unknown_extension_is_refused() {
        let e = open(Path::new("/nowhere/x.gz"), None, &OpenOptions::default())
            .err()
            .expect("refused");
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSUPPORTED));
    }
}
