//! A zip archive as an AVA1 source. Entry reads inflate on demand (stored, deflate and zstd
//! entries; other methods and encrypted entries are refused when the archive is opened).
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ava1::manifest::{Entry, Manifest};
use ava1::source::{ReadAt, Source, SourceMeta};

use super::{fault, safe_path, OpenOptions, DAMAGED, ENCRYPTED, UNSAFE, UNSUPPORTED};
use crate::gen;

/// How an entry's bytes are packed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Stored,
    Deflate,
    /// zstd (method 93), decoded with the window capped ([`super::zstd_cap`]).
    Zstd,
}

/// zip's method number for zstd.
pub const ZIP_METHOD_ZSTD: u16 = 93;

/// Where one entry's bytes live in the archive file, found once at open.
#[derive(Clone, Copy)]
struct Located {
    method: Method,
    data_start: u64,
    compressed: u64,
    /// The central directory's CRC-32 of the decompressed bytes.
    crc: u32,
}

fn damaged(msg: impl Into<String>) -> io::Error {
    fault(DAMAGED, msg)
}

pub struct ZipSource {
    path: PathBuf,
    files: BTreeMap<String, (Located, SourceMeta)>,
    dirs: BTreeSet<String>,
    /// Stored entries (by where their data starts) whose CRC-32 was checked over all of them. A
    /// block that arrived damaged is read through a new reader once its file is finished: that
    /// reader must not check a whole 200 GB entry again for 1 MiB of it.
    checked: Checked,
    /// See [`quick_to_reread`].
    can_reread: bool,
}

type Checked = Arc<Mutex<BTreeSet<u64>>>;

/// The largest compressed entry a damaged block of is read again on its own. Getting back to a
/// block means inflating from the entry's start with nothing to send meanwhile, and the PS4 ends a
/// job that sends nothing for 36 s: this much passes in time at 60 MB/s. With a larger entry in the
/// archive a damaged file is sent again from its start instead, which sends all the while.
const REREAD_COMPRESSED_MAX: u64 = 2 << 30;

fn quick_to_reread(method: Method, size: u64) -> bool {
    method == Method::Stored || size <= REREAD_COMPRESSED_MAX
}

/// An entry's name: its raw bytes when they are UTF-8 (most tools write UTF-8 without saying
/// so), else the zip crate's reading of them (CP437).
fn entry_name(raw: &[u8], decoded: &str) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => decoded.to_string(),
    }
}

/// A zip library error as an `io::Error`: its own I/O errors keep their kind (a read that
/// failed is not a bad archive); everything else is a damaged archive.
fn invalid_zip(e: ::zip::result::ZipError) -> io::Error {
    match e {
        ::zip::result::ZipError::Io(io) => io,
        other => damaged(format!("the zip archive is damaged: {other}")),
    }
}

impl ZipSource {
    /// Lists the archive; also answers how many files the exclusions left out.
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<(Manifest, Self, u64)> {
        let f = std::fs::File::open(path)?;
        let mut zip = ::zip::ZipArchive::new(BufReader::new(f)).map_err(invalid_zip)?;
        let mut files = BTreeMap::new();
        let mut dirs = BTreeSet::new();
        let mut left_out = 0u64;
        for i in 0..zip.len() {
            let entry = zip.by_index_raw(i).map_err(invalid_zip)?;
            let decoded = entry
                .name()
                .map(|n| n.into_owned())
                .unwrap_or_else(|_| String::from_utf8_lossy(entry.name_raw()).into_owned());
            let full = entry_name(entry.name_raw(), &decoded);
            // A folder entry that names only the root (`/`, `./`) carries nothing.
            if entry.is_dir() && full.split('/').all(|s| s.is_empty() || s == ".") {
                continue;
            }
            let Some(name) = safe_path(&full, false) else {
                return Err(fault(
                    UNSAFE,
                    format!("{full:?} would land outside the chosen folder"),
                ));
            };
            if entry.is_dir() {
                dirs.insert(name);
                continue;
            }
            if opts.excluded(&name) {
                left_out += 1;
                continue;
            }
            let method = match entry.compression() {
                ::zip::CompressionMethod::Stored => Method::Stored,
                ::zip::CompressionMethod::Deflated => Method::Deflate,
                // The zip crate is built without its zstd feature: the raw stream is decoded here.
                m if m == ::zip::CompressionMethod::ZSTD => Method::Zstd,
                other => {
                    return Err(fault(
                        UNSUPPORTED,
                        format!("{name}: compressed with {other:?}, which this app cannot read"),
                    ))
                }
            };
            if entry.encrypted() {
                return Err(fault(
                    ENCRYPTED,
                    format!("{name}: password-protected zip files are not supported"),
                ));
            }
            let data_start = entry
                .data_start()
                .ok_or_else(|| damaged(format!("{name}: no data offset")))?;
            if files.contains_key(&name) {
                return Err(fault(
                    UNSUPPORTED,
                    format!("two entries of the archive name the same file: {name}"),
                ));
            }
            let mtime = entry
                .last_modified()
                .map(|t| {
                    super::time::civil_to_unix(
                        t.year().into(),
                        t.month().into(),
                        t.day().into(),
                        t.hour().into(),
                        t.minute().into(),
                        t.second().into(),
                    )
                })
                .unwrap_or(0);
            files.insert(
                name,
                (
                    Located {
                        method,
                        data_start,
                        compressed: entry.compressed_size(),
                        crc: entry.crc32(),
                    },
                    SourceMeta {
                        size: entry.size(),
                        mtime,
                        mode: 0o644,
                        is_dir: false,
                    },
                ),
            );
        }
        let entries: Vec<Entry> = files
            .iter()
            .map(|(p, (_, m))| Entry {
                kind: gen::ENTRY_FILE,
                mode: m.mode,
                size: m.size,
                mtime: m.mtime,
                path: p.clone(),
                root: None,
            })
            .collect();
        let dirs = opts.kept_dirs(dirs.into_iter().collect(), &entries);
        let manifest = super::manifest_of(dirs, entries)?;
        // Every folder the manifest holds, for `list`/`stat`.
        let dirs = manifest
            .entries
            .iter()
            .filter(|e| e.kind == gen::ENTRY_DIR)
            .map(|e| e.path.clone())
            .collect();
        let can_reread = files
            .values()
            .all(|(at, m)| quick_to_reread(at.method, m.size));
        Ok((
            manifest,
            Self {
                can_reread,
                path: path.to_owned(),
                files,
                dirs,
                checked: Arc::default(),
            },
            left_out,
        ))
    }

    fn open_entry(&self, rel: &str) -> io::Result<EntryReader> {
        let (at, meta) = self
            .files
            .get(rel)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, rel.to_owned()))?;
        if at.method == Method::Stored && at.compressed != meta.size {
            return Err(damaged(format!(
                "{rel}: a stored entry of {} bytes is {} bytes in the archive",
                meta.size, at.compressed
            )));
        }
        Ok(EntryReader {
            file: std::fs::File::open(&self.path)?,
            at: *at,
            size: meta.size,
            inflater: None,
            pos: 0,
            again: None,
            backward: 0,
            crc: flate2::Crc::new(),
            tracking: true,
            verified: false,
            checked: self.checked.clone(),
        })
    }
}

/// A part of the archive, read at its own place: a cloned file handle shares the original's
/// position, and two inflaters read one entry at the same time.
struct Placed {
    file: std::fs::File,
    at: u64,
    left: u64,
}

impl Read for Placed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.left.min(buf.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        #[cfg(unix)]
        let got = std::os::unix::fs::FileExt::read_at(&self.file, &mut buf[..n], self.at)?;
        #[cfg(windows)]
        let got = std::os::windows::fs::FileExt::seek_read(&self.file, &mut buf[..n], self.at)?;
        self.at += got as u64;
        self.left -= got as u64;
        Ok(got)
    }
}

/// How often one entry reader starts over to read something a second time. The sender walks a
/// file front to back and goes back only for a block that arrived damaged; each start inflates
/// from the entry's beginning, so without a bound a large entry could take hours.
const MAX_BACKWARD_RESTARTS: u32 = 256;

/// One open entry. Reads are sequential in practice, so the inflater is kept between calls. A
/// read behind it (a block that arrived damaged is sent again) goes through a second inflater:
/// the first keeps its place and its running CRC.
struct EntryReader {
    /// The archive, opened once.
    file: std::fs::File,
    at: Located,
    size: u64,
    inflater: Option<Box<dyn Read + Send>>,
    /// Uncompressed offset the inflater (or a stored entry's front-to-back pass) is at.
    pos: u64,
    /// The second inflater and the uncompressed offset it is at: for reads before `pos`.
    again: Option<(Box<dyn Read + Send>, u64)>,
    /// Starts of the second inflater.
    backward: u32,
    /// CRC-32 of the bytes from offset 0 up to `pos`; meaningful only while `tracking`.
    crc: flate2::Crc,
    tracking: bool,
    /// The entry's CRC-32 has been checked over all of it.
    verified: bool,
    /// The source's list of checked entries.
    checked: Checked,
}

/// A damaged deflate stream is a damaged archive; any other read failure is an ordinary I/O
/// error.
fn inflate_error(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::InvalidData && super::fault_of(&e).is_none() {
        damaged(format!("a zip entry is damaged: {e}"))
    } else {
        e
    }
}

fn short() -> io::Error {
    damaged("a zip entry ends before its declared size: the archive is incomplete or damaged")
}

impl EntryReader {
    /// The entry's bytes as they are in the archive.
    fn raw(&self) -> io::Result<BufReader<Placed>> {
        let part = Placed {
            file: self.file.try_clone()?,
            at: self.at.data_start,
            left: self.at.compressed,
        };
        Ok(BufReader::with_capacity(256 << 10, part))
    }

    /// A new inflater at the entry's start.
    fn inflate(&self) -> io::Result<Box<dyn Read + Send>> {
        let raw = self.raw()?;
        Ok(if self.at.method == Method::Zstd {
            Box::new(super::zstd_cap::Worded(super::zstd_cap::decoder(raw)?))
        } else {
            Box::new(flate2::read::DeflateDecoder::new(raw))
        })
    }

    /// Reads bytes the entry's pass is already past, leaving that pass where it is.
    fn read_behind(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        let (mut dec, mut at) = match self.again.take() {
            Some((dec, at)) if at <= off => (dec, at),
            _ => {
                self.backward += 1;
                if self.backward > MAX_BACKWARD_RESTARTS {
                    return Err(io::Error::other(format!(
                        "a zip entry was re-read too often ({} backward reads)",
                        self.backward
                    )));
                }
                (self.inflate()?, 0)
            }
        };
        let mut scratch = [0u8; 16 << 10];
        while at < off {
            let n = (off - at).min(scratch.len() as u64) as usize;
            let got = dec.read(&mut scratch[..n]).map_err(inflate_error)?;
            if got == 0 {
                return Err(short());
            }
            at += got as u64;
        }
        dec.read_exact(buf).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => short(),
            _ => inflate_error(e),
        })?;
        self.again = Some((dec, at + buf.len() as u64));
        Ok(buf.len())
    }

    fn read_stored(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.file.seek(SeekFrom::Start(self.at.data_start + off))?;
        self.file.read_exact(buf).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => short(),
            _ => e,
        })?;
        Ok(buf.len())
    }

    /// Notes for the source's later readers that all of this stored entry was checked.
    fn note_checked(&mut self) {
        self.verified = true;
        if self.at.method == Method::Stored {
            let mut checked = self.checked.lock().unwrap_or_else(|e| e.into_inner());
            checked.insert(self.at.data_start);
        }
    }

    fn start(&mut self) -> io::Result<()> {
        self.inflater = Some(self.inflate()?);
        self.pos = 0;
        self.crc = flate2::Crc::new();
        self.tracking = true;
        Ok(())
    }

    fn read_inner(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || off >= self.size {
            return Ok(0);
        }
        let want = (buf.len() as u64).min(self.size - off) as usize;
        if self.at.method == Method::Stored {
            if !self.verified && self.tracking && off + want as u64 <= self.pos {
                // Read before, and in the running CRC already: a block that arrived damaged is
                // sent again, and the pass goes on where it was.
                return self.read_stored(off, &mut buf[..want]);
            }
            if !self.verified && !(self.tracking && off == self.pos) {
                // Not the next piece of a front-to-back pass (a resume sends only what the
                // PS4 lacks): check the whole entry once before any byte of it is sent.
                self.verify_whole_stored()?;
            }
            self.read_stored(off, &mut buf[..want])?;
            if !self.verified {
                self.crc.update(&buf[..want]);
                self.pos += want as u64;
                self.verify_at_end()?;
            }
            return Ok(want);
        }
        if self.inflater.is_some() && off < self.pos {
            return self.read_behind(off, &mut buf[..want]);
        }
        if self.inflater.is_none() {
            self.start()?;
        }
        let dec = self.inflater.as_mut().expect("started above");
        let mut scratch = [0u8; 16 << 10];
        while self.pos < off {
            let n = (off - self.pos).min(scratch.len() as u64) as usize;
            let got = dec.read(&mut scratch[..n]).map_err(inflate_error)?;
            if got == 0 {
                return Err(short());
            }
            self.crc.update(&scratch[..got]);
            self.pos += got as u64;
        }
        // Fill the buffer: a deflate stream yields short reads, and the sender takes a short
        // read for the end of the file.
        let mut filled = 0;
        while filled < want {
            let got = dec.read(&mut buf[filled..want]).map_err(inflate_error)?;
            if got == 0 {
                return Err(short());
            }
            self.crc.update(&buf[filled..filled + got]);
            filled += got;
        }
        self.pos += filled as u64;
        self.verify_at_end()?;
        Ok(filled)
    }

    /// Once a full pass has been read, its CRC must equal the directory's.
    fn verify_at_end(&mut self) -> io::Result<()> {
        if self.tracking && self.pos == self.size && !self.verified {
            let got = self.crc.sum();
            if got != self.at.crc {
                return Err(damaged(format!(
                    "a zip entry fails its check (CRC-32 {:08x}, expected {:08x})",
                    got, self.at.crc
                )));
            }
            self.note_checked();
        }
        Ok(())
    }

    fn verify_whole_stored(&mut self) -> io::Result<()> {
        let known = {
            let checked = self.checked.lock().unwrap_or_else(|e| e.into_inner());
            checked.contains(&self.at.data_start)
        };
        if known {
            (self.verified, self.tracking) = (true, false);
            return Ok(());
        }
        let mut f = self.raw()?;
        let mut crc = flate2::Crc::new();
        let mut chunk = vec![0u8; 256 << 10];
        let mut left = self.size;
        while left > 0 {
            let n = f.read(&mut chunk)?;
            if n == 0 {
                return Err(short());
            }
            crc.update(&chunk[..n]);
            left -= n as u64;
        }
        if crc.sum() != self.at.crc {
            return Err(damaged(format!(
                "a zip entry fails its check (CRC-32 {:08x}, expected {:08x})",
                crc.sum(),
                self.at.crc
            )));
        }
        self.note_checked();
        self.tracking = false;
        Ok(())
    }
}

impl ReadAt for EntryReader {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        let r = self.read_inner(off, buf);
        if r.is_err() {
            // A failed read leaves the decoder at an unknown spot: start over next time.
            self.inflater = None;
            self.again = None;
            self.tracking = false;
        }
        r
    }
}

impl Source for ZipSource {
    fn can_reread(&self) -> bool {
        self.can_reread
    }

    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadAt>> {
        Ok(Box::new(self.open_entry(rel)?))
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
            if let Some(rest) = d.strip_prefix(&prefix) {
                if !rest.contains('/') {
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
        }
        for (p, (_, meta)) in &self.files {
            if let Some(rest) = p.strip_prefix(&prefix) {
                if !rest.contains('/') {
                    out.insert(rest.to_owned(), *meta);
                }
            }
        }
        Ok(out.into_iter().collect())
    }

    fn stat(&self, rel: &str) -> io::Result<SourceMeta> {
        if let Some((_, meta)) = self.files.get(rel) {
            return Ok(*meta);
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

/// Writes a zip of `(name, bytes, deflate?)` entries; a name ending in `/` is a folder.
#[cfg(test)]
pub(crate) fn write_zip(path: &Path, entries: &[(&str, &[u8], bool)]) {
    use std::io::Write;
    let mut w = ::zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, body, deflate) in entries {
        let opts = ::zip::write::SimpleFileOptions::default().compression_method(if *deflate {
            ::zip::CompressionMethod::Deflated
        } else {
            ::zip::CompressionMethod::Stored
        });
        if name.ends_with('/') {
            w.add_directory(*name, opts).unwrap();
        } else {
            w.start_file(*name, opts).unwrap();
            w.write_all(body).unwrap();
        }
    }
    w.finish().unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::{fault_of, Scratch};
    use super::*;

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    fn read_all(src: &ZipSource, rel: &str, size: u64) -> io::Result<Vec<u8>> {
        let mut r = src.open(rel)?;
        let mut out = vec![0u8; size as usize];
        let mut at = 0;
        while at < out.len() {
            let n = r.read_at(at as u64, &mut out[at..(at + 70_000).min(size as usize)])?;
            assert!(n > 0);
            at += n;
        }
        Ok(out)
    }

    /// The first block again, while the pass is further on: the pass keeps its place.
    #[test]
    fn the_first_block_of_a_stored_entry_can_be_read_again_mid_pass() {
        let s = Scratch::new("zip-again");
        let p = s.0.join("g.zip");
        let want = data(3000);
        write_zip(&p, &[("a.bin", &want, false)]);
        let (_, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        let mut r = src.open_entry("a.bin").unwrap();
        let mut b = vec![0u8; 1000];
        for off in [0u64, 1000, 0, 2000] {
            assert_eq!(r.read_at(off, &mut b).unwrap(), 1000);
            assert_eq!(b, want[off as usize..off as usize + 1000]);
            assert_eq!(r.verified, off == 2000, "at {off}: the pass goes on");
        }
    }

    #[test]
    fn a_block_of_a_very_large_compressed_entry_is_not_read_again_on_its_own() {
        for m in [Method::Deflate, Method::Zstd] {
            assert!(quick_to_reread(m, 2 << 30));
            assert!(!quick_to_reread(m, (2 << 30) + 1));
        }
        assert!(quick_to_reread(Method::Stored, 200 << 30));
        let s = Scratch::new("zip-reread");
        let p = s.0.join("g.zip");
        write_zip(&p, &[("a.bin", b"a", true)]);
        let (_, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        assert!(src.can_reread());
    }

    #[test]
    fn lists_and_reads_stored_and_deflated_entries() {
        let s = Scratch::new("zip");
        let p = s.0.join("g.zip");
        let big = data(300_000);
        write_zip(
            &p,
            &[
                ("Game/", b"", false),
                ("Game/eboot.bin", &big, true),
                ("Game/sce_sys/param.sfo", b"sfo", false),
                ("Empty/", b"", false),
                ("top.txt", b"top", true),
            ],
        );
        let (m, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        let paths: Vec<_> = m.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "Empty",
                "Game",
                "Game/eboot.bin",
                "Game/sce_sys",
                "Game/sce_sys/param.sfo",
                "top.txt"
            ]
        );
        assert_eq!(m.files(), 3);
        assert_eq!(m.bytes(), 300_000 + 3 + 3);
        assert_eq!(read_all(&src, "Game/eboot.bin", 300_000).unwrap(), big);
        assert_eq!(read_all(&src, "top.txt", 3).unwrap(), b"top");
        // A read from the middle (a resume) still comes out right, checked.
        let mut r = src.open("Game/eboot.bin").unwrap();
        let mut buf = vec![0u8; 1000];
        assert_eq!(r.read_at(250_000, &mut buf).unwrap(), 1000);
        assert_eq!(buf, big[250_000..251_000]);
        assert!(src.stat("Game/sce_sys").unwrap().is_dir);
        assert_eq!(src.list("Game").unwrap().len(), 2);
    }

    #[test]
    fn refuses_entries_that_leave_the_folder() {
        for bad in ["../evil.txt", "a/../../evil.txt", "/etc/passwd", "C:/x.txt"] {
            let s = Scratch::new("zip-bad");
            let p = s.0.join("bad.zip");
            write_zip(&p, &[("ok.txt", b"ok", false), (bad, b"x", false)]);
            let e = ZipSource::open(&p, &OpenOptions::default())
                .err()
                .expect(bad);
            assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSAFE), "{bad}: {e}");
        }
    }

    #[test]
    fn a_corrupted_entry_fails_its_check() {
        let s = Scratch::new("zip-crc");
        let p = s.0.join("c.zip");
        let body = b"hello hello hello hello".to_vec();
        write_zip(&p, &[("a.txt", &body, false)]);
        let mut bytes = std::fs::read(&p).unwrap();
        let at = bytes.windows(5).position(|w| w == b"hello").unwrap();
        bytes[at] = b'j';
        std::fs::write(&p, &bytes).unwrap();
        let (_, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        let e = read_all(&src, "a.txt", body.len() as u64).unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }

    #[test]
    fn a_file_that_is_not_a_zip_is_damaged() {
        let s = Scratch::new("zip-junk");
        let p = s.0.join("junk.zip");
        std::fs::write(&p, b"this is not a zip at all").unwrap();
        let e = ZipSource::open(&p, &OpenOptions::default()).err().unwrap();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }

    /// A zip of one entry packed with zstd (method 93), written by hand: the zip crate here is
    /// built without zstd.
    fn write_zstd_zip(path: &Path, name: &str, body: &[u8]) {
        let packed = zstd::stream::encode_all(body, 3).unwrap();
        let crc = {
            let mut c = flate2::Crc::new();
            c.update(body);
            c.sum()
        };
        let mut out = Vec::new();
        let common = |out: &mut Vec<u8>| {
            out.extend_from_slice(&63u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&ZIP_METHOD_ZSTD.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // time
            out.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra
        };
        out.extend_from_slice(b"PK\x03\x04");
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        let cd_at = out.len() as u32;
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&63u16.to_le_bytes()); // version made by
        common(&mut out);
        out.extend_from_slice(&[0u8; 6]); // comment len, disk, internal attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name.as_bytes());
        let cd_len = out.len() as u32 - cd_at;
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn a_zstd_entry_reads_back_checked() {
        let s = Scratch::new("zip-zstd");
        let p = s.0.join("z.zip");
        let body = data(500_000);
        write_zstd_zip(&p, "big.bin", &body);
        let (m, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        assert_eq!(m.bytes(), 500_000);
        assert_eq!(read_all(&src, "big.bin", 500_000).unwrap(), body);
        // A damaged zstd stream is a damaged archive.
        let mut bytes = std::fs::read(&p).unwrap();
        let mid = 30 + "big.bin".len() + 40;
        for b in &mut bytes[mid..mid + 16] {
            *b ^= 0x5a;
        }
        std::fs::write(&p, &bytes).unwrap();
        let (_, src, _) = ZipSource::open(&p, &OpenOptions::default()).unwrap();
        let e = read_all(&src, "big.bin", 500_000).unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }

    #[test]
    fn exclusions_leave_files_and_their_folders_out() {
        let s = Scratch::new("zip-ex");
        let p = s.0.join("g.zip");
        write_zip(
            &p,
            &[
                ("Game/eboot.bin", b"eboot", false),
                ("Game/.DS_Store", b"x", false),
                ("Extras/", b"", false),
                ("Extras/readme.txt", b"r", false),
                ("Pkgs/a.pkg", b"pkg", false),
            ],
        );
        let opts = OpenOptions {
            excludes: vec![".DS_Store".into()],
            ..OpenOptions::default()
        };
        let (m, _, left) = ZipSource::open(&p, &opts).unwrap();
        assert_eq!(left, 1);
        assert!(!m.entries.iter().any(|e| e.path.ends_with(".DS_Store")));
        assert_eq!(m.files(), 3);
        // An allow-list keeps only what matches, and no empty folders.
        let opts = OpenOptions {
            excludes: vec!["!*.pkg".into()],
            ..OpenOptions::default()
        };
        let (m, _, left) = ZipSource::open(&p, &opts).unwrap();
        let paths: Vec<_> = m.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["Pkgs", "Pkgs/a.pkg"]);
        assert_eq!(left, 3);
        // Leaving everything out is said plainly.
        let opts = OpenOptions {
            excludes: vec!["*".into()],
            ..OpenOptions::default()
        };
        let e = ZipSource::open(&p, &opts).err().unwrap();
        assert_eq!(
            fault_of(&e).map(|f| f.reason),
            Some(super::super::EMPTY),
            "{e}"
        );
    }
}
