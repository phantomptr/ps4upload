//! Tar archives as AVA1 sources: `.tar`, `.tar.gz`/`.tgz`, `.tar.xz`/`.txz`,
//! `.tar.zst`/`.tzst`, `.tar.bz2`/`.tbz2`/`.tbz`. After ps5upload-core's `tar_archive.rs` and
//! ps5upload-ava1's `tar_source.rs`, essentials only (no lone `.zst`).
//!
//! The name says it is a tar; the first bytes say how it is compressed, so a `.tgz` that is
//! really zstd (or a plain tar) still opens. Decoders: gzip `flate2`, xz `lzma-rust2`, bzip2
//! `bzip2` (pure Rust), zstd the `zstd` crate with its window capped ([`super::zstd_cap`]).
//!
//! A plain `.tar` is listed by seeking from header to header, and its files are byte ranges of
//! it: the upload reads them like a folder, and a retry sends only what the PS4 lacks. A
//! compressed tar has no index: it is decoded once to list it (kept in memory for the next
//! open of the same file) and again as it is sent; a retry decodes from the start and drops
//! what the PS4 already has.
//!
//! Entries: files and folders are unpacked. Links, devices and FIFOs are left out and counted.
//! A GNU sparse file is refused. Names follow the same rules as every archive
//! ([`super::safe_path`]): `..` or an absolute name refuses the archive. A path that appears
//! twice keeps its last copy, which is what extracting the tar leaves on disk.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use ava1::manifest::{Entry, Manifest};
use ava1::seq::{EntrySink, Keep, Restart, SeqSource};
use ava1::source::{FileStamp, ReadAt, Source, SourceMeta};

use super::{fault, fault_of, safe_path, OpenOptions, DAMAGED, UNSAFE, UNSUPPORTED};
use crate::gen;

/// Names that make a file a tar (lower case).
pub const TAR_SUFFIXES: [&str; 10] = [
    ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.zst", ".tzst", ".tar.bz2", ".tbz2", ".tbz",
];

/// How a tar's bytes are compressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    None,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
}

/// The codec the first bytes name (a plain tar otherwise).
pub fn sniff(head: &[u8]) -> Codec {
    if head.starts_with(&[0x1f, 0x8b]) {
        Codec::Gzip
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Codec::Xz
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Codec::Zstd
    } else if head.starts_with(b"BZh") {
        Codec::Bzip2
    } else {
        Codec::None
    }
}

fn damaged(msg: impl Into<String>) -> io::Error {
    fault(DAMAGED, msg)
}

/// A read error of the tar stream in the user's terms: a broken or cut-short stream is a
/// damaged archive; a disk error stays as it is.
fn read_error(e: io::Error) -> io::Error {
    if fault_of(&e).is_some() || e.kind() == io::ErrorKind::Interrupted {
        return e;
    }
    let msg = e.to_string();
    if msg.contains("memory limit") || msg.contains("dictionary") {
        return fault(
            UNSUPPORTED,
            format!("this .tar.xz needs more memory to unpack than this device allows ({msg})"),
        );
    }
    match e.kind() {
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::InvalidData
        | io::ErrorKind::InvalidInput
        | io::ErrorKind::Other => damaged(format!(
            "the tar is damaged or incomplete ({msg}): check that it downloaded whole"
        )),
        _ => e,
    }
}

/// A `Read` that words its errors with [`read_error`].
struct Worded<R>(R);

impl<R: Read> Read for Worded<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(read_error)
    }
}

/// The decoded tar stream of `path`.
fn decoded(path: &Path, codec: Codec) -> io::Result<Box<dyn Read + Send>> {
    let f = BufReader::with_capacity(256 << 10, File::open(path)?);
    Ok(match codec {
        Codec::None => Box::new(f),
        Codec::Gzip => Box::new(Worded(flate2::read::MultiGzDecoder::new(f))),
        Codec::Xz => {
            let limit_kb = u32::try_from((1u64 << super::zstd_cap::max_window_log()) >> 10)
                .unwrap_or(u32::MAX);
            Box::new(Worded(lzma_rust2::XzReader::new_mem_limit(
                f, true, limit_kb,
            )))
        }
        Codec::Zstd => Box::new(super::zstd_cap::Worded(
            super::zstd_cap::decoder(f).map_err(read_error)?,
        )),
        Codec::Bzip2 => Box::new(Worded(bzip2::read::MultiBzDecoder::new(f))),
    })
}

/// One file of the tar (its last copy).
#[derive(Debug, Clone)]
struct TarFile {
    path: String,
    size: u64,
    mtime: u64,
    /// Where its bytes start in a plain tar.
    offset: u64,
    /// Its place among all the stream's entries: a pass delivers it there.
    ordinal: u64,
}

/// What a tar holds, before exclusions.
#[derive(Debug)]
struct Layout {
    codec: Codec,
    files: Vec<TarFile>,
    dirs: Vec<String>,
    /// Links, devices and FIFOs: left out.
    others: u64,
}

/// A layout per (path, size, mtime): a compressed tar is decoded whole to list it, so the check
/// and the upload of one archive list it once.
type Cache = Mutex<Vec<((PathBuf, u64, Option<std::time::SystemTime>), Arc<Layout>)>>;

fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(Mutex::default)
}

fn cache_key(path: &Path) -> io::Result<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let m = std::fs::metadata(path)?;
    Ok((path.to_path_buf(), m.len(), m.modified().ok()))
}

fn layout(path: &Path, opts: &OpenOptions) -> io::Result<Arc<Layout>> {
    let key = cache_key(path)?;
    {
        let c = cache().lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, l)) = c.iter().find(|(k, _)| *k == key) {
            return Ok(l.clone());
        }
    }
    let l = Arc::new(list(path, opts)?);
    let mut c = cache().lock().unwrap_or_else(|p| p.into_inner());
    c.retain(|(k, _)| *k != key);
    c.push((key, l.clone()));
    if c.len() > 4 {
        c.remove(0);
    }
    Ok(l)
}

fn list(path: &Path, opts: &OpenOptions) -> io::Result<Layout> {
    list_up_to(path, opts, ava1::manifest::MAX_ENTRIES)
}

/// [`list`], refusing a tar of more than `most` entries as soon as it has read that many. An
/// upload holds no more than [`ava1::manifest::MAX_ENTRIES`], and a small compressed tar can
/// name any number of them: each was kept in memory until the whole stream had been read.
fn list_up_to(path: &Path, opts: &OpenOptions, most: usize) -> io::Result<Layout> {
    let mut head = [0u8; 6];
    let n = File::open(path)?.read(&mut head)?;
    let codec = sniff(&head[..n]);
    let mut files: Vec<TarFile> = Vec::new();
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    let mut others = 0u64;
    let mut visit = |ordinal: u64, e: &tar::Entry<'_, Box<dyn ReadSeek>>| -> io::Result<()> {
        let kind = e.header().entry_type();
        let raw = String::from_utf8_lossy(&e.path_bytes()).into_owned();
        if kind.is_pax_global_extensions() || kind.is_pax_local_extensions() {
            return Ok(());
        }
        if raw.split('/').all(|s| s.is_empty() || s == ".") && kind.is_dir() {
            return Ok(()); // `./` itself
        }
        let Some(rel) = safe_path(&raw, false) else {
            return Err(fault(
                UNSAFE,
                format!("{raw:?} would land outside the chosen folder"),
            ));
        };
        if kind.is_gnu_sparse() {
            return Err(fault(
                UNSUPPORTED,
                format!("{rel} is a sparse file, which this app cannot unpack: pack the tar again without --sparse"),
            ));
        }
        if files.len() + dirs.len() >= most {
            return Err(fault(
                UNSUPPORTED,
                format!("the tar holds more than {most} files and folders, more than one upload can carry"),
            ));
        }
        if kind.is_dir() {
            dirs.insert(rel);
        } else if kind.is_file() || kind == tar::EntryType::Continuous {
            files.push(TarFile {
                path: rel,
                size: e.size(),
                mtime: e.header().mtime().unwrap_or(0),
                offset: e.raw_file_position(),
                ordinal,
            });
        } else {
            others += 1;
        }
        Ok(())
    };
    if codec == Codec::None {
        // Plain: from header to header, never reading file data.
        let f: Box<dyn ReadSeek> = Box::new(BufReader::new(File::open(path)?));
        let mut ar = tar::Archive::new(f);
        for (i, e) in ar.entries_with_seek().map_err(read_error)?.enumerate() {
            if opts.stopped() {
                return Err(super::listing_stopped());
            }
            let e = e.map_err(read_error)?;
            visit(i as u64, &e)?;
        }
    } else {
        let f: Box<dyn ReadSeek> = Box::new(NoSeek(decoded(path, codec)?));
        let mut ar = tar::Archive::new(f);
        let mut buf = vec![0u8; 256 << 10];
        for (i, e) in ar.entries().map_err(read_error)?.enumerate() {
            if opts.stopped() {
                return Err(super::listing_stopped());
            }
            let mut e = e.map_err(read_error)?;
            visit(i as u64, &e)?;
            // Read past the data here, polling the stop, rather than inside the next header.
            loop {
                if opts.stopped() {
                    return Err(super::listing_stopped());
                }
                if e.read(&mut buf).map_err(read_error)? == 0 {
                    break;
                }
            }
        }
    }
    // A path seen twice keeps its last copy.
    let mut last: HashMap<String, usize> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        last.insert(f.path.clone(), i);
    }
    let files = files
        .into_iter()
        .enumerate()
        .filter(|(i, f)| last.get(&f.path) == Some(i))
        .map(|(_, f)| f)
        .collect();
    Ok(Layout {
        codec,
        files,
        dirs: dirs.into_iter().collect(),
        others,
    })
}

/// `tar::Archive` takes one reader type for both walks; a decoder never seeks.
trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

struct NoSeek(Box<dyn Read + Send>);

impl Read for NoSeek {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for NoSeek {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

pub struct TarSource {
    path: PathBuf,
    codec: Codec,
    /// The files sent, by path.
    files: BTreeMap<String, TarFile>,
    /// Every folder the manifest holds.
    dirs: BTreeSet<String>,
    /// The ordinals a pass delivers, with their paths.
    deliver: HashMap<u64, String>,
    skipped: AtomicU64,
}

impl TarSource {
    /// Lists the tar; also answers how many files it leaves out (exclusions, links, devices).
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<(Manifest, Self, u64)> {
        let l = layout(path, opts)?;
        let mut left_out = l.others;
        let mut files = BTreeMap::new();
        for f in &l.files {
            if opts.excluded(&f.path) {
                left_out += 1;
                continue;
            }
            files.insert(f.path.clone(), f.clone());
        }
        let entries: Vec<Entry> = files
            .values()
            .map(|f| Entry {
                kind: gen::ENTRY_FILE,
                mode: 0o644,
                size: f.size,
                mtime: f.mtime,
                path: f.path.clone(),
                root: None,
            })
            .collect();
        let dirs = opts.kept_dirs(l.dirs.clone(), &entries);
        let manifest = super::manifest_of(dirs, entries)?;
        let dirs = manifest
            .entries
            .iter()
            .filter(|e| e.kind == gen::ENTRY_DIR)
            .map(|e| e.path.clone())
            .collect();
        let deliver = files
            .values()
            .map(|f| (f.ordinal, f.path.clone()))
            .collect();
        Ok((
            manifest,
            Self {
                path: path.to_owned(),
                codec: l.codec,
                files,
                dirs,
                deliver,
                skipped: AtomicU64::new(0),
            },
            left_out,
        ))
    }

    /// A compressed tar is read forward only; a plain one is random access.
    pub fn sequential(&self) -> bool {
        self.codec != Codec::None
    }
}

/// One file of a plain tar: a byte range of the archive.
struct Range {
    file: File,
    start: u64,
    size: u64,
}

impl ReadAt for Range {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if off >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let want = (buf.len() as u64).min(self.size - off) as usize;
        self.file.seek(SeekFrom::Start(self.start + off))?;
        self.file
            .read_exact(&mut buf[..want])
            .map_err(|e| match e.kind() {
                io::ErrorKind::UnexpectedEof => {
                    damaged("the tar ends inside a file: the archive is incomplete")
                }
                _ => e,
            })?;
        Ok(want)
    }

    /// The whole archive's: a tar that is still being written gives a mix without any error. The
    /// sender compares `mtime` with the entry's own time after a resume, and the archive's is
    /// another: it goes into `size`, which is only compared with an earlier stamp's.
    fn stamp(&mut self) -> Option<FileStamp> {
        let m = self.file.metadata().ok()?;
        let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(FileStamp {
            size: m.len() ^ t.as_secs().rotate_left(40),
            mtime: 0,
            nanos: t.subsec_nanos(),
        })
    }
}

impl Source for TarSource {
    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadAt>> {
        let f = self
            .files
            .get(rel)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, rel.to_owned()))?;
        Ok(Box::new(Range {
            file: File::open(&self.path)?,
            start: f.offset,
            size: f.size,
        }))
    }

    fn list(&self, rel: &str) -> io::Result<Vec<(String, SourceMeta)>> {
        if !rel.is_empty() && !self.dirs.contains(rel) {
            return Err(io::Error::new(io::ErrorKind::NotFound, rel.to_owned()));
        }
        let prefix = if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}/")
        };
        let mut out = BTreeMap::new();
        for d in &self.dirs {
            if let Some(rest) = d.strip_prefix(&prefix).filter(|r| !r.contains('/')) {
                out.insert(
                    rest.to_owned(),
                    SourceMeta {
                        is_dir: true,
                        mode: 0o755,
                        ..SourceMeta::default()
                    },
                );
            }
        }
        for (p, f) in &self.files {
            if let Some(rest) = p.strip_prefix(&prefix).filter(|r| !r.contains('/')) {
                out.insert(rest.to_owned(), meta(f));
            }
        }
        Ok(out.into_iter().collect())
    }

    fn stat(&self, rel: &str) -> io::Result<SourceMeta> {
        if let Some(f) = self.files.get(rel) {
            return Ok(meta(f));
        }
        if rel.is_empty() || self.dirs.contains(rel) {
            return Ok(SourceMeta {
                is_dir: true,
                mode: 0o755,
                ..SourceMeta::default()
            });
        }
        Err(io::Error::new(io::ErrorKind::NotFound, rel.to_owned()))
    }
}

fn meta(f: &TarFile) -> SourceMeta {
    SourceMeta {
        size: f.size,
        mtime: f.mtime,
        mode: 0o644,
        is_dir: false,
    }
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

impl SeqSource for TarSource {
    fn pass(
        &self,
        _restart: Restart,
        want: &mut dyn FnMut(&str, u64) -> Keep,
        sink: &mut dyn EntrySink,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let f: Box<dyn ReadSeek> = Box::new(NoSeek(decoded(&self.path, self.codec)?));
        let mut ar = tar::Archive::new(f);
        let mut buf = vec![0u8; 256 << 10];
        for (i, e) in ar.entries().map_err(read_error)?.enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(stopped());
            }
            let mut e = e.map_err(read_error)?;
            let deliver = self.deliver.get(&(i as u64));
            let keep = match deliver {
                Some(p) => want(p, self.files[p].size),
                None => Keep::Skip,
            };
            let path = deliver.filter(|_| !matches!(keep, Keep::Skip));
            if let Some(p) = path {
                sink.begin(p)?;
            }
            let mut total = 0u64;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(stopped());
                }
                let n = e.read(&mut buf).map_err(read_error)?;
                if n == 0 {
                    break;
                }
                total += n as u64;
                if path.is_some() {
                    sink.data(&buf[..n])?;
                } else {
                    self.skipped.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
            if let Some(p) = path {
                if total != self.files[p].size {
                    return Err(damaged(format!(
                        "{p} ended after {total} of {} bytes: the tar is incomplete or damaged",
                        self.files[p].size
                    )));
                }
                sink.end()?;
            }
        }
        Ok(())
    }

    /// A stream cannot start midway: every retry decodes from the beginning.
    fn restart_for(&self, _file_id: u32) -> Restart {
        Restart::START
    }

    fn bytes_skipped(&self) -> u64 {
        self.skipped.load(Ordering::Relaxed)
    }
}

/// Writes a tar of `(name, bytes)` files (a name ending in `/` is a folder), compressed with
/// `codec`. Names are written raw, so a test can make an unsafe one.
#[cfg(test)]
pub(crate) fn write_tar(path: &Path, entries: &[(&str, &[u8])], codec: Codec) {
    use std::io::Write;
    let mut b = tar::Builder::new(Vec::new());
    for (name, body) in entries {
        let mut h = tar::Header::new_gnu();
        let raw = name.as_bytes();
        h.as_gnu_mut().unwrap().name[..raw.len()].copy_from_slice(raw);
        if name.ends_with('/') {
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
        } else {
            h.set_entry_type(tar::EntryType::Regular);
            h.set_size(body.len() as u64);
        }
        h.set_mode(0o644);
        h.set_mtime(1_700_000_000);
        h.set_cksum();
        b.append(&h, *body).unwrap();
    }
    let plain = b.into_inner().unwrap();
    let out = match codec {
        Codec::None => plain,
        Codec::Gzip => {
            let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            w.write_all(&plain).unwrap();
            w.finish().unwrap()
        }
        Codec::Xz => {
            let mut w =
                lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::default()).unwrap();
            w.write_all(&plain).unwrap();
            w.finish().unwrap()
        }
        Codec::Zstd => zstd::stream::encode_all(&plain[..], 3).unwrap(),
        Codec::Bzip2 => {
            let mut w = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
            w.write_all(&plain).unwrap();
            w.finish().unwrap()
        }
    };
    std::fs::write(path, out).unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::Scratch;
    use super::*;

    #[derive(Default)]
    struct Collect {
        files: Vec<(String, Vec<u8>)>,
    }

    impl EntrySink for Collect {
        fn begin(&mut self, path: &str) -> io::Result<()> {
            self.files.push((path.to_string(), Vec::new()));
            Ok(())
        }
        fn data(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.files.last_mut().unwrap().1.extend_from_slice(bytes);
            Ok(())
        }
        fn end(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 17 % 251) as u8).collect()
    }

    #[test]
    fn a_plain_tar_that_is_written_to_is_noticed() {
        let s = Scratch::new("tar-stamp");
        let p = s.0.join("a.tar");
        write_tar(&p, &[("a.bin", b"hello")], Codec::None);
        // Through the wrapper an upload reads it with.
        let opened = super::super::open(&p, None, &OpenOptions::default()).unwrap();
        let mut r = opened.source.open("a.bin").unwrap();
        let was = r.stamp().expect("a plain tar can say");
        assert_eq!(r.stamp(), Some(was));
        assert_eq!(was.mtime, 0, "never taken for the entry's own time");
        let f = File::options().append(true).open(&p).unwrap();
        f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(5))
            .unwrap();
        assert_ne!(r.stamp(), Some(was));
    }

    #[test]
    fn a_tar_of_more_entries_than_an_upload_carries_is_refused_while_it_is_read() {
        for codec in [Codec::None, Codec::Gzip] {
            let s = Scratch::new("tar-many");
            let p = s.0.join("many.tar");
            write_tar(
                &p,
                &[("d/", b""), ("d/a", b"1"), ("d/b", b"2"), ("d/c", b"3")],
                codec,
            );
            let opts = OpenOptions::default();
            assert_eq!(list_up_to(&p, &opts, 4).unwrap().files.len(), 3);
            let e = list_up_to(&p, &opts, 3).expect_err("refused");
            assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSUPPORTED), "{e}");
        }
    }

    fn read_all(src: &TarSource, rel: &str) -> Vec<u8> {
        let size = src.stat(rel).unwrap().size as usize;
        let mut r = Source::open(src, rel).unwrap();
        let mut out = vec![0u8; size];
        let mut at = 0;
        while at < size {
            at += r.read_at(at as u64, &mut out[at..]).unwrap();
        }
        out
    }

    const NAMES: [(&str, Codec); 5] = [
        ("g.tar", Codec::None),
        ("g.tar.gz", Codec::Gzip),
        ("g.tar.xz", Codec::Xz),
        ("g.tar.zst", Codec::Zstd),
        ("g.tar.bz2", Codec::Bzip2),
    ];

    #[test]
    fn every_codec_lists_and_unpacks() {
        let big = data(300_000);
        for (name, codec) in NAMES {
            let s = Scratch::new("tar");
            let p = s.0.join(name);
            write_tar(
                &p,
                &[
                    ("Game/", b""),
                    ("Game/eboot.bin", &big),
                    ("Game/sce_sys/param.sfo", b"sfo"),
                    ("Game/eboot.bin", b"newer copy"),
                ],
                codec,
            );
            assert_eq!(
                super::super::Format::of(&p),
                Some(super::super::Format::Tar)
            );
            let (m, src, left) = TarSource::open(&p, &OpenOptions::default()).unwrap();
            assert_eq!(left, 0);
            assert_eq!(src.sequential(), codec != Codec::None, "{name}");
            let paths: Vec<_> = m.entries.iter().map(|e| e.path.as_str()).collect();
            assert_eq!(
                paths,
                [
                    "Game",
                    "Game/eboot.bin",
                    "Game/sce_sys",
                    "Game/sce_sys/param.sfo"
                ],
                "{name}"
            );
            let got: Vec<(String, Vec<u8>)> = if src.sequential() {
                let mut c = Collect::default();
                src.pass(
                    Restart::START,
                    &mut |_, _| Keep::All,
                    &mut c,
                    &AtomicBool::new(false),
                )
                .unwrap();
                c.files.sort();
                c.files
            } else {
                vec![
                    ("Game/eboot.bin".into(), read_all(&src, "Game/eboot.bin")),
                    (
                        "Game/sce_sys/param.sfo".into(),
                        read_all(&src, "Game/sce_sys/param.sfo"),
                    ),
                ]
            };
            // The last copy of a path wins.
            assert_eq!(
                got,
                [
                    ("Game/eboot.bin".to_string(), b"newer copy".to_vec()),
                    ("Game/sce_sys/param.sfo".to_string(), b"sfo".to_vec())
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn a_tgz_that_is_really_zstd_still_opens() {
        let s = Scratch::new("tar-sniff");
        let p = s.0.join("g.tgz");
        write_tar(&p, &[("a.txt", b"a")], Codec::Zstd);
        let (m, _, _) = TarSource::open(&p, &OpenOptions::default()).unwrap();
        assert_eq!(m.files(), 1);
    }

    #[test]
    fn refuses_entries_that_leave_the_folder() {
        for bad in ["../evil.txt", "a/../../evil.txt", "/etc/passwd"] {
            for codec in [Codec::None, Codec::Gzip] {
                let s = Scratch::new("tar-bad");
                let p = s.0.join("bad.tar");
                write_tar(&p, &[("ok.txt", b"ok"), (bad, b"x")], codec);
                let e = TarSource::open(&p, &OpenOptions::default())
                    .err()
                    .expect(bad);
                assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSAFE), "{bad}: {e}");
            }
        }
    }

    #[test]
    fn links_are_left_out_and_counted_and_exclusions_apply() {
        let s = Scratch::new("tar-links");
        let p = s.0.join("l.tar.gz");
        let mut b = tar::Builder::new(Vec::new());
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        b.append_link(&mut h, "link", "target").unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(3);
        b.append_data(&mut h, "a/keep.bin", &b"abc"[..]).unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        b.append_data(&mut h, "a/.DS_Store", &b"x"[..]).unwrap();
        let plain = b.into_inner().unwrap();
        let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut w, &plain).unwrap();
        std::fs::write(&p, w.finish().unwrap()).unwrap();
        let opts = OpenOptions {
            excludes: vec![".DS_Store".into()],
            ..OpenOptions::default()
        };
        let (m, src, left) = TarSource::open(&p, &opts).unwrap();
        assert_eq!((m.files(), left), (1, 2));
        let mut c = Collect::default();
        src.pass(
            Restart::START,
            &mut |_, _| Keep::All,
            &mut c,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(c.files, [("a/keep.bin".to_string(), b"abc".to_vec())]);
    }

    #[test]
    fn a_cut_short_tar_is_damaged() {
        for (name, codec) in NAMES {
            let s = Scratch::new("tar-short");
            let p = s.0.join(name);
            write_tar(&p, &[("a.bin", &data(200_000))], codec);
            let bytes = std::fs::read(&p).unwrap();
            std::fs::write(&p, &bytes[..bytes.len() / 2]).unwrap();
            let outcome = TarSource::open(&p, &OpenOptions::default()).and_then(|(_, src, _)| {
                if src.sequential() {
                    src.pass(
                        Restart::START,
                        &mut |_, _| Keep::All,
                        &mut Collect::default(),
                        &AtomicBool::new(false),
                    )
                } else {
                    let mut r = Source::open(&src, "a.bin")?;
                    let mut buf = vec![0u8; 200_000];
                    let mut at = 0;
                    while at < buf.len() {
                        at += r.read_at(at as u64, &mut buf[at..])?;
                    }
                    Ok(())
                }
            });
            let e = outcome.expect_err(name);
            assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{name}: {e}");
        }
    }

    #[test]
    fn a_listing_can_be_stopped() {
        let s = Scratch::new("tar-stop");
        let p = s.0.join("s.tar.gz");
        write_tar(&p, &[("a.bin", &data(100_000))], Codec::Gzip);
        let opts = OpenOptions {
            cancel: Some(Arc::new(AtomicBool::new(true))),
            ..OpenOptions::default()
        };
        let e = TarSource::open(&p, &opts).err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }
}
