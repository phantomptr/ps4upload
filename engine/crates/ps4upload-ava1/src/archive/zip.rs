//! A zip archive as an AVA1 source. Entry reads inflate on demand (stored and deflate entries;
//! other methods and encrypted entries are refused when the archive is opened).
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use ava1::manifest::{Entry, Manifest};
use ava1::source::{ReadAt, Source, SourceMeta};

use super::{fault, safe_path, DAMAGED, ENCRYPTED, UNSAFE, UNSUPPORTED};
use crate::gen;

/// Where one entry's bytes live in the archive file, found once at open.
#[derive(Clone, Copy)]
struct Located {
    stored: bool,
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
    pub fn open(path: &Path) -> io::Result<(Manifest, Self)> {
        let f = std::fs::File::open(path)?;
        let mut zip = ::zip::ZipArchive::new(BufReader::new(f)).map_err(invalid_zip)?;
        let mut files = BTreeMap::new();
        let mut dirs = BTreeSet::new();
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
            let stored = match entry.compression() {
                ::zip::CompressionMethod::Stored => true,
                ::zip::CompressionMethod::Deflated => false,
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
                        stored,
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
        let manifest = super::manifest_of(dirs.iter().cloned(), entries)?;
        // Every folder the manifest holds, for `list`/`stat`.
        let dirs = manifest
            .entries
            .iter()
            .filter(|e| e.kind == gen::ENTRY_DIR)
            .map(|e| e.path.clone())
            .collect();
        Ok((
            manifest,
            Self {
                path: path.to_owned(),
                files,
                dirs,
            },
        ))
    }

    fn open_entry(&self, rel: &str) -> io::Result<EntryReader> {
        let (at, meta) = self
            .files
            .get(rel)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, rel.to_owned()))?;
        if at.stored && at.compressed != meta.size {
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
            backward: 0,
            crc: flate2::Crc::new(),
            tracking: true,
            verified: false,
        })
    }
}

/// Backward reads one entry reader tolerates. The sender walks a file front to back, so a
/// backward read means a resend; each one re-inflates from the entry's start.
const MAX_BACKWARD_RESTARTS: u32 = 3;

/// One open entry. Reads are sequential in practice, so the inflater is kept between calls and
/// only restarted when a read goes backwards.
struct EntryReader {
    /// The archive, opened once; each pass seeks it (a stored entry and an inflater never
    /// share one reader).
    file: std::fs::File,
    at: Located,
    size: u64,
    inflater: Option<flate2::read::DeflateDecoder<io::Take<BufReader<std::fs::File>>>>,
    /// Uncompressed offset the inflater (or a stored entry's front-to-back pass) is at.
    pos: u64,
    backward: u32,
    /// CRC-32 of the bytes from offset 0 up to `pos`; meaningful only while `tracking`.
    crc: flate2::Crc,
    tracking: bool,
    /// The entry's CRC-32 has been checked over all of it.
    verified: bool,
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
    fn file_at(&self, off: u64) -> io::Result<BufReader<std::fs::File>> {
        let mut f = BufReader::with_capacity(256 << 10, self.file.try_clone()?);
        f.seek(SeekFrom::Start(off))?;
        Ok(f)
    }

    fn start(&mut self) -> io::Result<()> {
        let raw = self.file_at(self.at.data_start)?.take(self.at.compressed);
        self.inflater = Some(flate2::read::DeflateDecoder::new(raw));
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
        if self.at.stored {
            if !self.verified && !(self.tracking && off == self.pos) {
                // Not the next piece of a front-to-back pass (a resume sends only what the
                // PS4 lacks): check the whole entry once before any byte of it is sent.
                self.verify_whole_stored()?;
            }
            self.file.seek(SeekFrom::Start(self.at.data_start + off))?;
            self.file
                .read_exact(&mut buf[..want])
                .map_err(|e| match e.kind() {
                    io::ErrorKind::UnexpectedEof => short(),
                    _ => e,
                })?;
            if !self.verified {
                self.crc.update(&buf[..want]);
                self.pos += want as u64;
                self.verify_at_end()?;
            }
            return Ok(want);
        }
        if self.inflater.is_some() && off < self.pos {
            self.backward += 1;
            if self.backward > MAX_BACKWARD_RESTARTS {
                return Err(io::Error::other(format!(
                    "a zip entry was re-read too often ({} backward reads)",
                    self.backward
                )));
            }
            self.start()?;
        } else if self.inflater.is_none() {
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
            self.verified = true;
        }
        Ok(())
    }

    fn verify_whole_stored(&mut self) -> io::Result<()> {
        let mut f = self.file_at(self.at.data_start)?.take(self.size);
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
        self.verified = true;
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
            self.tracking = false;
        }
        r
    }
}

impl Source for ZipSource {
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
        let (m, src) = ZipSource::open(&p).unwrap();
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
            let e = ZipSource::open(&p).err().expect(bad);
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
        let (_, src) = ZipSource::open(&p).unwrap();
        let e = read_all(&src, "a.txt", body.len() as u64).unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }

    #[test]
    fn a_file_that_is_not_a_zip_is_damaged() {
        let s = Scratch::new("zip-junk");
        let p = s.0.join("junk.zip");
        std::fs::write(&p, b"this is not a zip at all").unwrap();
        let e = ZipSource::open(&p).err().unwrap();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }
}
