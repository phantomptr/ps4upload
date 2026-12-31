//! A `.7z` archive as a forward-only AVA1 source (SPEC.md §17): one decode pass per block
//! ("folder"), in the archive's order. Resume restarts at the block of the earliest file the PS4
//! still lacks and decodes-and-discards what it already has before that file. Single-threaded
//! LZMA/LZMA2 decode keeps memory at one window.
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ava1::manifest::{Entry, Manifest};
use ava1::seq::{EntrySink, Keep, Restart, SeqSource};
use sevenz_rust2::{Archive, BlockDecoder, Error as SzError, Password};

use super::{fault, fault_of, safe_path, OpenOptions, DAMAGED, ENCRYPTED, UNSAFE, UNSUPPORTED};
use crate::gen;

/// 7z AES coder method id.
const AES_ID: [u8; 4] = [0x06, 0xF1, 0x07, 0x01];

fn damaged(msg: impl Into<String>) -> io::Error {
    fault(DAMAGED, msg)
}

fn map_open_error(e: SzError) -> io::Error {
    match e {
        SzError::Io(e, _) | SzError::FileOpen(e, _)
            if matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) =>
        {
            damaged(format!(
                "the 7z file is damaged or cut short ({e}): the archive is incomplete or damaged"
            ))
        }
        SzError::Io(e, _) | SzError::FileOpen(e, _) => e,
        SzError::PasswordRequired | SzError::MaybeBadPassword(_) => fault(
            ENCRYPTED,
            "password-protected 7z files are not supported: extract it first",
        ),
        SzError::UnsupportedVersion { .. }
        | SzError::ExternalUnsupported
        | SzError::UnsupportedCompressionMethod(_)
        | SzError::Unsupported(_)
        | SzError::MaxMemLimited { .. } => fault(
            UNSUPPORTED,
            format!("this 7z file uses something this app cannot read: {e}"),
        ),
        other => damaged(format!("the 7z file is damaged: {other}")),
    }
}

/// 7z coder method ids whose decoder holds a dictionary in memory.
const LZMA_ID: [u8; 3] = [0x03, 0x01, 0x01];
const LZMA2_ID: [u8; 1] = [0x21];

/// The dictionary a coder's decoder allocates, in bytes (`None`: not LZMA/LZMA2, or properties
/// the decoder refuses itself).
fn dictionary_of(method: &[u8], props: &[u8]) -> Option<u64> {
    if method == LZMA2_ID {
        let bits = u32::from(*props.first()?);
        return match bits {
            40 => Some(0xFFFF_FFFF),
            b if b < 40 => Some(u64::from(2 | (b & 1)) << (b / 2 + 11)),
            _ => None,
        };
    }
    if method == LZMA_ID {
        let d = props.get(1..5)?;
        return Some(u64::from(u32::from_le_bytes([d[0], d[1], d[2], d[3]])));
    }
    None
}

/// Refuses an archive whose decoder would hold more than `1 << max_log` bytes: the dictionary is
/// allocated whole when a block is opened, and the archive's header names any size up to 4 GiB.
/// The same limit as a zstd window ([`super::zstd_cap`]): 2 GiB on a computer, 128 MiB on a phone.
fn check_dictionaries(archive: &Archive, max_log: u32) -> io::Result<()> {
    let cap = 1u64 << max_log;
    let largest = archive
        .blocks
        .iter()
        .flat_map(|b| b.coders.iter())
        .filter_map(|c| dictionary_of(c.encoder_method_id(), c.properties()))
        .max()
        .unwrap_or(0);
    if largest > cap {
        return Err(fault(
            UNSUPPORTED,
            format!(
                "this 7z file was packed with a {} MiB dictionary, more than the {} MiB this \
                 device allows: pack it again with a smaller dictionary, or extract it on a \
                 computer",
                largest.div_ceil(1 << 20),
                cap >> 20
            ),
        ));
    }
    Ok(())
}

/// Messages the LZMA decoder raises as plain `ErrorKind::Other` when the compressed stream is
/// damaged or cut short: corruption, not a disk that stopped answering.
const DECODER_CORRUPTION: &[&str] = &[
    "dist overflow",
    "corrupt",
    "end reached",
    "not properly terminated",
];

fn read_error(e: io::Error) -> io::Error {
    if fault_of(&e).is_some() {
        return e;
    }
    let text = e.to_string();
    let bad = matches!(
        e.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
    ) || e
        .get_ref()
        .and_then(|i| i.downcast_ref::<SzError>())
        .is_some_and(|s| matches!(s, SzError::ChecksumVerificationFailed))
        || DECODER_CORRUPTION.iter().any(|m| text.contains(m));
    if bad {
        damaged(format!(
            "a 7z entry is damaged ({e}): the archive is incomplete or damaged"
        ))
    } else {
        e
    }
}

/// The first failed read of the archive file during a pass. The LZMA decoder turns a failed read
/// into "dist overflow", exactly like a damaged archive; with this, the read error wins (a disk
/// hiccup is worth a retry, a damaged archive is not).
#[derive(Clone, Default)]
struct ReadFailure(Arc<Mutex<Option<(io::ErrorKind, String)>>>);

impl ReadFailure {
    fn explain(&self, e: io::Error) -> io::Error {
        let seen = self.0.lock().unwrap_or_else(|p| p.into_inner()).take();
        match (seen, fault_of(&e).map(|f| f.reason)) {
            (Some((kind, why)), Some(DAMAGED)) => {
                io::Error::new(kind, format!("reading the archive failed: {why}"))
            }
            _ => e,
        }
    }
}

/// The archive file, noting the first read error for [`ReadFailure`].
struct Tapped {
    file: File,
    failure: ReadFailure,
}

impl Read for Tapped {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let r = self.file.read(buf);
        if let Err(e) = &r {
            if e.kind() != io::ErrorKind::Interrupted {
                let mut seen = self.failure.0.lock().unwrap_or_else(|p| p.into_inner());
                seen.get_or_insert_with(|| (e.kind(), e.to_string()));
            }
        }
        r
    }
}

impl Seek for Tapped {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

/// One file of a block, in decode order.
struct Member {
    /// The archive's own name, checked against the decoder's entry (a drifted walk must fail,
    /// never write bytes under another path).
    raw: String,
    /// `None` for a file the exclusions leave out: decoded and dropped when its block is.
    path: Option<String>,
    size: u64,
}

pub struct SevenzSource {
    path: PathBuf,
    archive: Archive,
    /// Per block: its files in decode order.
    blocks: Vec<Vec<Member>>,
    /// Files without a stream (empty files).
    empties: Vec<String>,
    /// Restart point (the block) per manifest entry; `u64::MAX` for entries needing no decode.
    restarts: Vec<u64>,
    skipped: AtomicU64,
}

impl SevenzSource {
    /// Lists the archive; also answers how many files the exclusions left out.
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<(Manifest, Self, u64)> {
        let mut f = BufReader::new(File::open(path)?);
        let archive = Archive::read(&mut f, &Password::empty()).map_err(map_open_error)?;
        if archive
            .blocks
            .iter()
            .any(|b| b.coders.iter().any(|c| c.encoder_method_id() == AES_ID))
        {
            return Err(fault(
                ENCRYPTED,
                "password-protected 7z files are not supported: extract it first",
            ));
        }
        check_dictionaries(&archive, super::zstd_cap::max_window_log())?;
        let mut blocks: Vec<Vec<Member>> = (0..archive.blocks.len()).map(|_| Vec::new()).collect();
        let mut empties = Vec::new();
        let mut dirs = Vec::new();
        let mut files: Vec<(Entry, Option<usize>)> = Vec::new();
        let mut left_out = 0u64;
        for (fi, e) in archive.files.iter().enumerate() {
            let block = archive
                .stream_map
                .file_block_index
                .get(fi)
                .copied()
                .flatten();
            if block.is_some() && !e.has_stream() {
                // A folder or empty file between the files of one block: the decoder's walk
                // covers fewer entries than the block spans and would drop the last files.
                return Err(fault(
                    UNSUPPORTED,
                    "this 7z file's layout is not supported (a block has folders or empty files \
                     between its files): pack it again or extract it first",
                ));
            }
            let Some(rel) = safe_path(e.name(), true) else {
                return Err(fault(
                    UNSAFE,
                    format!("{:?} would land outside the chosen folder", e.name()),
                ));
            };
            if e.is_directory() {
                dirs.push(rel);
                continue;
            }
            let size = e.size();
            let excluded = opts.excluded(&rel);
            match block {
                Some(b) => blocks[b].push(Member {
                    raw: e.name().to_string(),
                    path: (!excluded).then(|| rel.clone()),
                    size,
                }),
                None if !excluded => empties.push(rel.clone()),
                None => {}
            }
            if excluded {
                left_out += 1;
                continue;
            }
            let mtime = if e.has_last_modified_date {
                super::time::nt_to_unix(u64::from(e.last_modified_date()))
            } else {
                0
            };
            files.push((
                Entry {
                    kind: gen::ENTRY_FILE,
                    mode: 0o644,
                    size,
                    mtime,
                    path: rel,
                    root: None,
                },
                block,
            ));
        }
        let block_of: std::collections::HashMap<String, Option<usize>> =
            files.iter().map(|(e, b)| (e.path.clone(), *b)).collect();
        let entries: Vec<Entry> = files.into_iter().map(|(e, _)| e).collect();
        let dirs = opts.kept_dirs(dirs, &entries);
        let manifest = super::manifest_of(dirs, entries)?;
        let restarts = manifest
            .entries
            .iter()
            .map(|e| match block_of.get(&e.path) {
                Some(Some(b)) if e.kind == gen::ENTRY_FILE => *b as u64,
                _ => u64::MAX,
            })
            .collect();
        Ok((
            manifest,
            Self {
                path: path.to_owned(),
                archive,
                blocks,
                empties,
                restarts,
                skipped: AtomicU64::new(0),
            },
            left_out,
        ))
    }

    fn feed(
        &self,
        member: &Member,
        keep: &Keep,
        rd: &mut dyn Read,
        sink: &mut dyn EntrySink,
        cancel: &AtomicBool,
        buf: &mut [u8],
    ) -> io::Result<()> {
        let skipping = matches!(keep, Keep::Skip) || member.path.is_none();
        if let (false, Some(p)) = (skipping, &member.path) {
            sink.begin(p)?;
        }
        let mut total = 0u64;
        loop {
            // At most one buffer (256 KiB) of input between polls, skipping included.
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
            }
            let n = loop {
                match rd.read(buf) {
                    Ok(n) => break n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(read_error(e)),
                }
            };
            if n == 0 {
                break;
            }
            total += n as u64;
            if skipping {
                self.skipped.fetch_add(n as u64, Ordering::Relaxed);
            } else {
                sink.data(&buf[..n])?;
            }
        }
        if total != member.size {
            return Err(damaged(format!(
                "{} ended after {total} of {} bytes: the archive is incomplete or damaged",
                member.raw, member.size
            )));
        }
        if !skipping {
            sink.end()?;
        }
        Ok(())
    }
}

fn map_pass_error(e: SzError) -> io::Error {
    match e {
        SzError::Io(e, _) | SzError::FileOpen(e, _) => read_error(e),
        SzError::ChecksumVerificationFailed => {
            damaged("a 7z entry fails its check: the archive is incomplete or damaged")
        }
        other => map_open_error(other),
    }
}

impl SeqSource for SevenzSource {
    fn pass(
        &self,
        restart: Restart,
        want: &mut dyn FnMut(&str, u64) -> Keep,
        sink: &mut dyn EntrySink,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let stopped = || io::Error::new(io::ErrorKind::Interrupted, "stopped");
        let failure = ReadFailure::default();
        let mut src = BufReader::with_capacity(
            256 << 10,
            Tapped {
                file: File::open(&self.path)?,
                failure: failure.clone(),
            },
        );
        let pw = Password::empty();
        let mut buf = vec![0u8; 256 << 10];
        let first = usize::try_from(restart.0).unwrap_or(usize::MAX);
        for b in first..self.blocks.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(stopped());
            }
            let members = &self.blocks[b];
            let keeps: Vec<Keep> = members
                .iter()
                .map(|m| match &m.path {
                    Some(p) => want(p, m.size),
                    None => Keep::Skip,
                })
                .collect();
            let Some(last) = keeps.iter().rposition(|k| !matches!(k, Keep::Skip)) else {
                continue; // nothing wanted: the block is never opened
            };
            let dec = BlockDecoder::new(1, b, &self.archive, &pw, &mut src);
            let mut j = 0usize;
            let mut failed: Option<io::Error> = None;
            let mut reached_last = false;
            let res = dec.for_each_entries(&mut |entry, rd| {
                if !entry.has_stream() {
                    return Ok(true);
                }
                let i = j;
                j += 1;
                let (Some(m), Some(k)) = (members.get(i), keeps.get(i)) else {
                    failed = Some(damaged("a 7z block holds more files than its header lists"));
                    return Ok(false);
                };
                if entry.name() != m.raw {
                    failed = Some(damaged(format!(
                        "the 7z decoder gave {:?} where the header lists {:?}",
                        entry.name(),
                        m.raw
                    )));
                    return Ok(false);
                }
                if let Err(e) = self.feed(m, k, rd, sink, cancel, &mut buf) {
                    failed = Some(e);
                    return Ok(false);
                }
                // Nothing wanted after `last`: do not decode the rest of the block.
                reached_last = i >= last;
                Ok(i < last)
            });
            if let Some(e) = failed {
                return Err(failure.explain(e));
            }
            if let Err(e) = res {
                return Err(failure.explain(map_pass_error(e)));
            }
            if !reached_last {
                return Err(damaged(format!(
                    "a 7z block gave {j} of its {} files: the archive is incomplete or damaged",
                    members.len()
                )));
            }
        }
        for p in &self.empties {
            if cancel.load(Ordering::Relaxed) {
                return Err(stopped());
            }
            if !matches!(want(p, 0), Keep::Skip) {
                sink.begin(p)?;
                sink.end()?;
            }
        }
        Ok(())
    }

    fn restart_for(&self, file_id: u32) -> Restart {
        Restart(self.restarts.get(file_id as usize).copied().unwrap_or(0))
    }

    fn bytes_skipped(&self) -> u64 {
        self.skipped.load(Ordering::Relaxed)
    }

    fn bytes_to_skip(
        &self,
        restart: Restart,
        want: &mut dyn FnMut(&str, u64) -> Keep,
    ) -> Option<u64> {
        let first = usize::try_from(restart.0).unwrap_or(usize::MAX);
        let mut n = 0u64;
        for members in self.blocks.iter().skip(first) {
            let skips: Vec<bool> = members
                .iter()
                .map(|m| match &m.path {
                    Some(p) => matches!(want(p, m.size), Keep::Skip),
                    None => true,
                })
                .collect();
            let Some(last) = skips.iter().rposition(|s| !s) else {
                continue;
            };
            n = members[..=last]
                .iter()
                .zip(&skips)
                .filter(|(_, s)| **s)
                .fold(n, |n, (m, _)| n.saturating_add(m.size));
        }
        Some(n)
    }
}

/// Writes a `.7z` of `(name, bytes)` files (one solid block) with the crate's writer.
#[cfg(test)]
pub(crate) fn write_7z(path: &Path, files: &[(&str, &[u8])]) {
    let mut w = sevenz_rust2::ArchiveWriter::create(path).unwrap();
    for (name, body) in files {
        let entry = sevenz_rust2::ArchiveEntry::new_file(name);
        w.push_archive_entry(entry, Some(*body)).unwrap();
    }
    w.finish().unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::Scratch;
    use super::*;

    /// Collects what a pass delivers.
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
        (0..len).map(|i| (i * 13 % 251) as u8).collect()
    }

    #[test]
    fn lists_and_decodes_every_file() {
        let s = Scratch::new("7z");
        let p = s.0.join("g.7z");
        let big = data(200_000);
        write_7z(
            &p,
            &[("Game/eboot.bin", &big), ("Game/sce_sys/param.sfo", b"sfo")],
        );
        let (m, src, _) = SevenzSource::open(&p, &OpenOptions::default()).unwrap();
        let paths: Vec<_> = m.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "Game",
                "Game/eboot.bin",
                "Game/sce_sys",
                "Game/sce_sys/param.sfo"
            ]
        );
        let mut got = Collect::default();
        src.pass(
            Restart::START,
            &mut |_, _| Keep::All,
            &mut got,
            &AtomicBool::new(false),
        )
        .unwrap();
        got.files.sort();
        assert_eq!(
            got.files,
            [
                ("Game/eboot.bin".to_string(), big),
                ("Game/sce_sys/param.sfo".to_string(), b"sfo".to_vec())
            ]
        );
        // A resume that wants only the second file decodes and drops the first.
        let mut got = Collect::default();
        src.pass(
            Restart::START,
            &mut |p, _| {
                if p.ends_with("param.sfo") {
                    Keep::All
                } else {
                    Keep::Skip
                }
            },
            &mut got,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(got.files.len(), 1);
    }

    #[test]
    fn refuses_entries_that_leave_the_folder() {
        for bad in [
            "../evil.txt",
            "a\\..\\..\\evil.txt",
            "/etc/passwd",
            "C:\\x.txt",
        ] {
            let s = Scratch::new("7z-bad");
            let p = s.0.join("bad.7z");
            write_7z(&p, &[("ok.txt", b"ok"), (bad, b"x")]);
            let e = SevenzSource::open(&p, &OpenOptions::default())
                .err()
                .expect(bad);
            assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSAFE), "{bad}: {e}");
        }
    }

    #[test]
    fn a_dictionary_over_the_limit_is_refused_before_it_is_allocated() {
        // LZMA2's one property byte: 2 or 3 times a power of two, 40 for 4 GiB less one.
        assert_eq!(dictionary_of(&LZMA2_ID, &[0]), Some(4096));
        assert_eq!(dictionary_of(&LZMA2_ID, &[24]), Some(16 << 20));
        assert_eq!(dictionary_of(&LZMA2_ID, &[39]), Some(3 << 30));
        assert_eq!(dictionary_of(&LZMA2_ID, &[40]), Some(0xFFFF_FFFF));
        assert_eq!(dictionary_of(&LZMA2_ID, &[41]), None);
        assert_eq!(dictionary_of(&LZMA2_ID, &[]), None);
        // LZMA: a little-endian size after the first byte.
        assert_eq!(
            dictionary_of(&LZMA_ID, &[0x5d, 0, 0, 0, 0x40]),
            Some(1 << 30)
        );
        assert_eq!(dictionary_of(&LZMA_ID, &[0x5d, 0]), None);
        assert_eq!(dictionary_of(&[0x00], &[]), None);

        let s = Scratch::new("7z-dict");
        let p = s.0.join("a.7z");
        write_7z(&p, &[("a.bin", &data(10_000))]);
        let mut f = BufReader::new(File::open(&p).unwrap());
        let archive = Archive::read(&mut f, &Password::empty()).unwrap();
        // What this archive's own header asks for, to the byte.
        let asks = archive
            .blocks
            .iter()
            .flat_map(|b| b.coders.iter())
            .filter_map(|c| dictionary_of(c.encoder_method_id(), c.properties()))
            .max()
            .expect("an LZMA2 block");
        assert!(asks.is_power_of_two() || (asks / 3).is_power_of_two());
        let log = 63 - asks.leading_zeros();
        assert!(check_dictionaries(&archive, log + 1).is_ok());
        let e = check_dictionaries(&archive, log - 1).expect_err("refused");
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSUPPORTED), "{e}");
        assert!(e.to_string().contains("dictionary"), "{e}");
    }

    /// A `.7z` that is only a header: `header` as it stands, with good checksums.
    fn only_a_header(path: &Path, header: &[u8]) {
        let crc = |b: &[u8]| {
            !b.iter().fold(!0u32, |c, &x| {
                (0..8).fold(c ^ u32::from(x), |c, _| {
                    (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
                })
            })
        };
        let mut start = vec![0u8; 8]; // where the header is: right behind the start header
        start.extend((header.len() as u64).to_le_bytes());
        start.extend(crc(header).to_le_bytes());
        let mut file = vec![b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, 0, 4];
        file.extend(crc(&start).to_le_bytes());
        file.extend(start);
        file.extend(header);
        std::fs::write(path, file).unwrap();
    }

    /// Why opening an archive that is only `header` fails.
    fn refusal(header: &[u8]) -> String {
        let s = Scratch::new("7z-crafted");
        let p = s.0.join("crafted.7z");
        only_a_header(&p, header);
        let opened = SevenzSource::open(&p, &OpenOptions::default());
        opened.err().expect("refused").to_string()
    }

    /// A compressed header whose one LZMA2 coder has this dictionary, unpacking to `size`.
    fn compressed_header(dictionary: u8, size: &[u8]) -> Vec<u8> {
        let head = [
            0x17, 0x06, 0, 1, 0x09, 1, 0, 0x07, 0x0B, 1, 0, 1, 0x21, 0x21, 1, dictionary, 0x0C,
        ];
        [&head[..], size, &[0, 0]].concat()
    }

    #[test]
    fn a_header_that_unpacks_to_gigabytes_is_refused() {
        // 0xF0 + 4 bytes: 4 GiB - 1.
        let e = refusal(&compressed_header(16, &[0xF0, 0xFF, 0xFF, 0xFF, 0xFF]));
        assert!(e.contains("too large"), "{e}");
        // A small one with a 4 GiB dictionary: refused for its memory.
        let e = refusal(&compressed_header(40, &[100]));
        assert!(e.contains("cannot read"), "{e}");
    }

    #[test]
    fn a_crafted_chain_of_coders_is_refused() {
        // Coders that copy, each 1 in and 1 out: `n` of them with these (in, out) pairs.
        let chain = |n: u8, pairs: &[(u8, u8)]| {
            let mut h = vec![0x17, 0x06, 0, 1, 0x09, 1, 0, 0x07, 0x0B, 1, 0, n];
            h.extend([0x01, 0x00].repeat(usize::from(n)));
            h.extend(pairs.iter().flat_map(|&(i, o)| [i, o]));
            h.push(0x0C);
            h.extend(vec![1u8; usize::from(n)]);
            h.extend([0, 0]);
            h
        };
        let line: Vec<(u8, u8)> = (1..100).map(|i| (i, i - 1)).collect();
        let e = refusal(&chain(100, &line));
        assert!(e.contains("too many coders"), "{e}");
        // 0 → 1 → 2 → 1 → …
        let e = refusal(&chain(4, &[(1, 0), (2, 1), (1, 2)]));
        assert!(e.contains("bound twice"), "{e}");
    }

    #[test]
    fn a_cut_short_archive_is_damaged() {
        let s = Scratch::new("7z-short");
        let p = s.0.join("short.7z");
        write_7z(&p, &[("a.bin", &data(100_000))]);
        let bytes = std::fs::read(&p).unwrap();
        std::fs::write(&p, &bytes[..bytes.len() / 2]).unwrap();
        let e = SevenzSource::open(&p, &OpenOptions::default())
            .err()
            .expect("refused");
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(DAMAGED), "{e}");
    }

    #[test]
    fn a_cancel_stops_a_pass() {
        let s = Scratch::new("7z-cancel");
        let p = s.0.join("c.7z");
        write_7z(&p, &[("a.bin", &data(100_000))]);
        let (_, src, _) = SevenzSource::open(&p, &OpenOptions::default()).unwrap();
        let e = src
            .pass(
                Restart::START,
                &mut |_, _| Keep::All,
                &mut Collect::default(),
                &AtomicBool::new(true),
            )
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn an_excluded_file_is_decoded_and_dropped() {
        let s = Scratch::new("7z-ex");
        let p = s.0.join("g.7z");
        write_7z(
            &p,
            &[("a/.DS_Store", b"junk"), ("a/keep.bin", &data(50_000))],
        );
        let opts = OpenOptions {
            excludes: vec![".DS_Store".into()],
            ..OpenOptions::default()
        };
        let (m, src, left) = SevenzSource::open(&p, &opts).unwrap();
        assert_eq!((m.files(), left), (1, 1));
        let mut got = Collect::default();
        src.pass(
            Restart::START,
            &mut |_, _| Keep::All,
            &mut got,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(got.files, [("a/keep.bin".to_string(), data(50_000))]);
    }
}
