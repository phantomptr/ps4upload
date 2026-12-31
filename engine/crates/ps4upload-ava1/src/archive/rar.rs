//! A `.rar` archive (any part set, optional password) as a forward-only AVA1 source (SPEC.md
//! §17), decoded by the separate `ps4upload-unrar` program ([`super::rar_helper`]). After
//! ps5upload-ava1's `rar_source.rs`, essentials only.
//!
//! UnRAR reads forward only. One `pass` walks the archive once on the decode thread and
//! delivers the entries the sender wants. Resume is per entry, as in ps5upload's `rar_source.rs`:
//! a normal archive restarts at the file the PS4 still lacks (each file is a restart point; the
//! ones before it are passed by their headers, never decoded), and a solid one restarts at the
//! beginning and decodes and drops what the PS4 already has. Files the exclusions leave out are
//! passed by (or, solid, decoded and dropped) the same way.
//!
//! The password lives in this struct for the job's lifetime (every resume pass needs it) and is
//! never logged, formatted or put in an error.
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ava1::manifest::{Entry, Manifest};
use ava1::seq::{EntrySink, Keep, Restart, SeqSource};

use super::rar_helper::{self, Code, Header, Piece, RarError};
use super::{
    fault, safe_path, OpenOptions, DAMAGED, PART_MISSING, PASSWORD_REQUIRED, PASSWORD_WRONG,
    RAR_MISSING, UNSAFE, UNSUPPORTED,
};
use crate::gen;

/// UnRAR's placeholder for a size it does not know (a file packed from a stream).
fn size_unknown(size: u64) -> bool {
    size >= 1 << 62
}

pub struct RarSource {
    path: PathBuf,
    password: Option<String>,
    solid: bool,
    /// Every file in archive order (its ordinal is its restart point): path, size, and whether
    /// the exclusions leave it out.
    order: Vec<(String, u64, bool)>,
    /// Per manifest entry: the ordinal of its file (0 for a folder).
    ordinal_of: Vec<u64>,
    skipped: AtomicU64,
}

impl std::fmt::Debug for RarSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RarSource")
            .field("path", &self.path)
            .field("solid", &self.solid)
            .field("files", &self.order.len())
            .finish_non_exhaustive()
    }
}

/// The first part of a set that is not there, and whether a later one is (a gap). Past the last
/// part that is there, the set may simply end. Both ways of naming a set: `name.partN.rar`, and
/// the older `name.rar`, `name.r00` … `name.r99`, `name.s00`. `exists` is injected for the tests.
pub(crate) fn absent_part(path: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<(String, bool)> {
    let file = path.file_name()?.to_str()?;
    let dir = path.parent().unwrap_or(Path::new(""));
    let lower = file.to_ascii_lowercase();
    let base = lower.strip_suffix(".rar")?;
    let numbered = base.rfind(".part").and_then(|pos| {
        let digits = &base[pos + 5..];
        let all = !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit());
        all.then(|| Some((pos, digits.len(), digits.parse::<u32>().ok()?)))?
    });
    let name_of = |n: u32| match numbered {
        Some((pos, width, _)) => Some(format!("{}.part{n:0width$}.rar", &file[..pos])),
        None => {
            let letter = char::from(b'r' + u8::try_from(n / 100).ok().filter(|l| *l <= 8)?);
            let ext = format!("{letter}{:02}", n % 100);
            let ext = if file.ends_with(".RAR") {
                ext.to_uppercase()
            } else {
                ext
            };
            Some(format!("{}.{ext}", &file[..base.len()]))
        }
    };
    let there = |n: u32| name_of(n).is_some_and(|c| exists(&dir.join(c)));
    let mut n = match numbered {
        Some((_, _, start)) => start.checked_add(1)?,
        None => 0,
    };
    while there(n) {
        n += 1;
    }
    let more = (1..=3).any(|ahead| n.checked_add(ahead).is_some_and(there));
    Some((name_of(n)?, more))
}

/// UnRAR's failure in the user's terms. A volume error on a multi-part set names the part that
/// is missing.
fn map_err(path: &Path, e: RarError) -> io::Error {
    match e.code {
        Code::MissingPassword => fault(
            PASSWORD_REQUIRED,
            "this .rar is password-protected: enter its password",
        ),
        Code::BadPassword => fault(PASSWORD_WRONG, "the .rar's password is wrong"),
        Code::Helper if e.message.starts_with(rar_helper::MISSING) => fault(
            RAR_MISSING,
            ".rar support is not installed with this copy of the app (the ps4upload-unrar \
             program is missing)",
        ),
        Code::Helper => io::Error::other(e.message),
        Code::LargeDict => fault(
            UNSUPPORTED,
            "this .rar was packed with a dictionary over 4 GB, which PS4Upload cannot unpack: \
             extract it on the computer first",
        ),
        Code::ERead => io::Error::other(format!("reading the .rar failed: {}", e.message)),
        _ => {
            if let Some((next, gap)) = absent_part(path, &|p| p.exists()) {
                // UnRAR says only that it could not go on. That is for want of a part when it
                // failed to open one, or when the set has a gap; a whole set that is damaged
                // has no missing part to name.
                let wanted = e.code == Code::EOpen && path.exists();
                if wanted || (gap && e.code != Code::BadData) {
                    return fault(
                        PART_MISSING,
                        format!("a part of this .rar is missing: {next} (keep every part in one folder)"),
                    );
                }
            }
            match e.code {
                Code::UnknownFormat => fault(
                    UNSUPPORTED,
                    format!("this .rar cannot be read: {}", e.message),
                ),
                _ => fault(
                    DAMAGED,
                    format!(
                        "the .rar is damaged or incomplete ({}): check that it downloaded whole",
                        e.message
                    ),
                ),
            }
        }
    }
}

/// A decode failure of one entry: an encrypted entry that fails its check was most likely
/// opened with the wrong password (older .rar files cannot tell the two apart).
fn map_entry_err(path: &Path, h: &Header, e: RarError) -> io::Error {
    if h.is_encrypted() && e.code == Code::BadData {
        return fault(
            PASSWORD_WRONG,
            "the .rar's password is wrong (or the archive is damaged)",
        );
    }
    map_err(path, e)
}

fn entry_path(h: &Header) -> io::Result<String> {
    let raw = h.filename.to_string_lossy();
    safe_path(&raw, true).ok_or_else(|| {
        fault(
            UNSAFE,
            format!("{raw:?} would land outside the chosen folder"),
        )
    })
}

impl RarSource {
    /// Lists the archive (headers only). Blocking: it runs the helper program.
    /// Lists the archive (headers only); also answers how many files the exclusions left out.
    /// Blocking: it runs the helper program.
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<(Manifest, Self, u64)> {
        let password = opts.password.as_deref();
        let path_str = path.to_string_lossy().into_owned();
        let listing = rar_helper::list(&path_str, password).map_err(|e| map_err(path, e))?;
        let solid = listing.is_solid();
        let mut dirs = Vec::new();
        let mut files: Vec<Entry> = Vec::new();
        let mut order: Vec<(String, u64, bool)> = Vec::new();
        for h in listing {
            let h = h.map_err(|e| map_err(path, e))?;
            let rel = entry_path(&h)?;
            if h.is_directory() {
                dirs.push(rel);
                continue;
            }
            // The continuation of a file from the previous part: already listed.
            if h.is_split_before() {
                continue;
            }
            if h.is_encrypted() && password.is_none() {
                return Err(fault(
                    PASSWORD_REQUIRED,
                    "this .rar is password-protected: enter its password",
                ));
            }
            if size_unknown(h.unpacked_size) {
                return Err(fault(
                    UNSUPPORTED,
                    format!("{rel}: this .rar does not say how big the file is; extract it first"),
                ));
            }
            let excluded = opts.excluded(&rel);
            order.push((rel.clone(), h.unpacked_size, excluded));
            if excluded {
                continue;
            }
            files.push(Entry {
                kind: gen::ENTRY_FILE,
                mode: 0o644,
                size: h.unpacked_size,
                mtime: super::time::dos_to_unix(h.file_time),
                path: rel,
                root: None,
            });
        }
        let left_out = order.iter().filter(|o| o.2).count() as u64;
        let dirs = opts.kept_dirs(dirs, &files);
        let manifest = super::manifest_of(dirs, files)?;
        let by_path: HashMap<&str, u64> = order
            .iter()
            .enumerate()
            .filter(|(_, o)| !o.2)
            .map(|(i, o)| (o.0.as_str(), i as u64))
            .collect();
        let ordinal_of = manifest
            .entries
            .iter()
            .map(|e| by_path.get(e.path.as_str()).copied().unwrap_or(0))
            .collect();
        Ok((
            manifest,
            Self {
                path: path.to_owned(),
                password: password.map(str::to_owned),
                solid,
                order,
                ordinal_of,
                skipped: AtomicU64::new(0),
            },
            left_out,
        ))
    }

    pub fn is_solid(&self) -> bool {
        self.solid
    }
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

impl SeqSource for RarSource {
    fn pass(
        &self,
        restart: Restart,
        want: &mut dyn FnMut(&str, u64) -> Keep,
        sink: &mut dyn EntrySink,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        // A solid archive cannot start midway: its files decode from the beginning.
        let start = if self.solid { 0 } else { restart.0 };
        let mut ordinal = 0u64;
        let path_str = self.path.to_string_lossy().into_owned();
        let mut walk = rar_helper::walk(&path_str, self.password.as_deref())
            .map_err(|e| map_err(&self.path, e))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(stopped());
            }
            let Some(h) = walk.next_header().map_err(|e| map_err(&self.path, e))? else {
                return Ok(());
            };
            let rel = entry_path(&h)?;
            if h.is_directory() || h.is_split_before() {
                walk.skip().map_err(|e| map_err(&self.path, e))?;
                continue;
            }
            let size = h.unpacked_size;
            let n = ordinal;
            ordinal += 1;
            // The walk must meet the files in the order the listing gave them: a restart point
            // is an ordinal, and an archive that lists one order and extracts another cannot
            // be resumed by it.
            match self.order.get(n as usize) {
                Some((p, _, _)) if *p == rel => {}
                _ => {
                    return Err(fault(
                        UNSUPPORTED,
                        format!(
                            "this .rar lists its files in a different order than it extracts \
                             them ({rel}): extract it first"
                        ),
                    ))
                }
            }
            let excluded = self.order[n as usize].2;
            let keep = if n < start || excluded {
                Keep::Skip
            } else {
                want(&rel, size)
            };
            if matches!(keep, Keep::Skip) {
                if !self.solid {
                    walk.skip().map_err(|e| map_err(&self.path, e))?;
                    continue;
                }
                // A solid archive decodes what comes before; dropped here, a piece at a time,
                // so a cancel is seen.
                let r = walk.read(true, &mut |p: Piece<'_>| {
                    self.skipped.fetch_add(p.bytes(), Ordering::Relaxed);
                    !cancel.load(Ordering::Relaxed)
                });
                if cancel.load(Ordering::Relaxed) {
                    return Err(stopped());
                }
                r.map_err(|e| map_entry_err(&self.path, &h, e))?;
                continue;
            }
            sink.begin(&rel)?;
            let mut total = 0u64;
            let mut failed: Option<io::Error> = None;
            let r = walk.read(false, &mut |p: Piece<'_>| {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                if let Piece::Data(b) = p {
                    total += b.len() as u64;
                    if let Err(e) = sink.data(b) {
                        failed = Some(e);
                        return false;
                    }
                }
                true
            });
            if let Some(e) = failed {
                return Err(e);
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(stopped());
            }
            r.map_err(|e| map_entry_err(&self.path, &h, e))?;
            if total != size {
                return Err(fault(
                    DAMAGED,
                    format!("{rel} ended after {total} of {size} bytes: the .rar is incomplete or damaged"),
                ));
            }
            sink.end()?;
        }
    }

    /// A normal archive: the file's own place in the archive. A solid one: the beginning.
    fn restart_for(&self, file_id: u32) -> Restart {
        if self.solid {
            return Restart::START;
        }
        Restart(self.ordinal_of.get(file_id as usize).copied().unwrap_or(0))
    }

    fn bytes_skipped(&self) -> u64 {
        self.skipped.load(Ordering::Relaxed)
    }

    /// A solid archive decodes every unwanted file before the last wanted one; a normal one
    /// skips by its headers.
    fn bytes_to_skip(
        &self,
        _restart: Restart,
        want: &mut dyn FnMut(&str, u64) -> Keep,
    ) -> Option<u64> {
        if !self.solid {
            return Some(0);
        }
        let skips: Vec<bool> = self
            .order
            .iter()
            .map(|(p, s, excluded)| *excluded || matches!(want(p, *s), Keep::Skip))
            .collect();
        let Some(last) = skips.iter().rposition(|s| !s) else {
            return Some(0);
        };
        Some(
            self.order[..=last]
                .iter()
                .zip(&skips)
                .filter(|(_, s)| **s)
                .fold(0u64, |n, ((_, size, _), _)| n.saturating_add(*size)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::fault_of;
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("testdata/rar")
            .join(name);
        // UnRAR answers a missing file with "Could not open archive", which reads like a RAR
        // problem: say what it is.
        assert!(
            p.is_file(),
            "missing test fixture {} (is it committed?)",
            p.display()
        );
        p
    }

    /// The helper program is built by `cargo build -p ps4upload-unrar` (CI and `make
    /// test-engine` do it first). Without it these tests say so and pass.
    fn helper_built() -> bool {
        let ok = rar_helper::helper_path().is_file();
        if !ok {
            eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
        }
        ok
    }

    fn pw(p: &str) -> OpenOptions {
        OpenOptions {
            password: Some(p.to_string()),
            ..OpenOptions::default()
        }
    }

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

    #[test]
    fn a_missing_part_is_named() {
        let p = Path::new("/d/Game.part01.rar");
        let have = |q: &Path| q == Path::new("/d/Game.part02.rar");
        let absent = |p: &str, there: &[&str]| {
            absent_part(Path::new(p), &|q| there.iter().any(|t| q == Path::new(t)))
        };
        let said = |name: &str, gap| Some((name.to_string(), gap));
        assert_eq!(absent_part(p, &have), said("Game.part03.rar", false));
        assert_eq!(
            absent("/d/Game.part1.rar", &["/d/Game.part3.rar"]),
            said("Game.part2.rar", true)
        );
        // The older names: .rar, .r00 … .r99, .s00.
        assert_eq!(
            absent("/d/Game.rar", &["/d/Game.r00", "/d/Game.r02"]),
            said("Game.r01", true)
        );
        assert_eq!(
            absent("/d/GAME.RAR", &["/d/GAME.R00"]),
            said("GAME.R01", false)
        );
        let hundred: Vec<String> = (0..100).map(|n| format!("/d/Game.r{n:02}")).collect();
        let hundred: Vec<&str> = hundred.iter().map(String::as_str).collect();
        assert_eq!(absent("/d/Game.rar", &hundred), said("Game.s00", false));
        assert_eq!(absent("/d/Game.zip", &[]), None);
    }

    #[test]
    fn a_whole_set_that_is_damaged_has_no_missing_part() {
        let dir = std::env::temp_dir().join(format!("ps4upload-rar-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n);
        for n in [
            "Game.part1.rar",
            "Game.part2.rar",
            "Old.rar",
            "Old.r00",
            "One.rar",
        ] {
            std::fs::write(at(n), b"x").unwrap();
        }
        let reason = |n: &str, code| {
            let e = map_err(
                &at(n),
                RarError {
                    code,
                    message: "x".into(),
                },
            );
            fault_of(&e).map(|f| (f.reason, f.message.clone())).unwrap()
        };
        for n in ["Game.part1.rar", "Old.rar", "One.rar"] {
            assert_eq!(reason(n, Code::BadArchive).0, DAMAGED, "{n}");
        }
        // UnRAR wanted one more part and could not open it.
        assert!(reason("Game.part1.rar", Code::EOpen)
            .1
            .contains("Game.part3.rar"));
        assert!(reason("Old.rar", Code::EOpen).1.contains("Old.r01"));
        // A gap in the middle is named whatever UnRAR says of it.
        std::fs::write(at("Old.r02"), b"x").unwrap();
        let (r, m) = reason("Old.rar", Code::BadArchive);
        assert_eq!(r, PART_MISSING);
        assert!(m.contains("Old.r01"), "{m}");
        // The archive itself is gone: no part of it is.
        assert_ne!(reason("Gone.rar", Code::EOpen).0, PART_MISSING);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_encrypted_rar_needs_its_password_then_decodes() {
        if !helper_built() {
            return;
        }
        let p = fixture("crypted.rar");
        let e = RarSource::open(&p, &OpenOptions::default()).unwrap_err();
        assert_eq!(
            fault_of(&e).map(|f| f.reason),
            Some(PASSWORD_REQUIRED),
            "{e}"
        );

        let (m, src, _) = RarSource::open(&p, &pw("unrar")).unwrap();
        assert!(m.entries.iter().any(|e| e.path == ".gitignore"));
        let mut got = Collect::default();
        src.pass(
            Restart::START,
            &mut |p, _| {
                if p == ".gitignore" {
                    Keep::All
                } else {
                    Keep::Skip
                }
            },
            &mut got,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            got.files,
            [(".gitignore".to_string(), b"target\nCargo.lock\n".to_vec())]
        );
    }

    #[test]
    fn a_wrong_password_is_said() {
        if !helper_built() {
            return;
        }
        // Header-encrypted: even the names need the password.
        let p = fixture("comment-hpw-password.rar");
        let e = RarSource::open(&p, &OpenOptions::default()).unwrap_err();
        assert_eq!(
            fault_of(&e).map(|f| f.reason),
            Some(PASSWORD_REQUIRED),
            "{e}"
        );
        let e = RarSource::open(&p, &pw("nope")).unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(PASSWORD_WRONG), "{e}");
        assert!(RarSource::open(&p, &pw("password")).is_ok());
    }

    #[test]
    fn a_set_without_its_next_part_names_it() {
        if !helper_built() {
            return;
        }
        let p = fixture("archive.part1.rar");
        let outcome = RarSource::open(&p, &OpenOptions::default()).and_then(|(_, src, _)| {
            src.pass(
                Restart::START,
                &mut |_, _| Keep::All,
                &mut Collect::default(),
                &AtomicBool::new(false),
            )
        });
        let e = outcome.unwrap_err();
        let f = fault_of(&e).unwrap_or_else(|| panic!("{e}"));
        assert_eq!(f.reason, PART_MISSING, "{e}");
        assert!(f.message.contains("archive.part2.rar"), "{}", f.message);
    }

    #[test]
    fn without_the_helper_rar_support_is_missing() {
        let e = map_err(
            Path::new("/x/g.rar"),
            RarError {
                code: Code::Helper,
                message: rar_helper::MISSING.to_string(),
            },
        );
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(RAR_MISSING));
    }

    #[test]
    fn a_resume_starts_at_the_file_the_ps4_lacks() {
        if !helper_built() {
            return;
        }
        // The fixtures hold one file each (no tool here writes a .rar), so the restart point is
        // shown on that one: its own place is 0, and a pass from past it offers nothing.
        let p = fixture("crypted.rar");
        let (m, src, _) = RarSource::open(&p, &pw("unrar")).unwrap();
        assert!(!src.is_solid());
        let id = m
            .entries
            .iter()
            .position(|e| e.path == ".gitignore")
            .unwrap() as u32;
        assert_eq!(src.restart_for(id), Restart(0));
        let run = |from: u64| {
            let mut asked = Vec::new();
            let mut got = Collect::default();
            src.pass(
                Restart(from),
                &mut |p, _| {
                    asked.push(p.to_string());
                    Keep::All
                },
                &mut got,
                &AtomicBool::new(false),
            )
            .unwrap();
            (asked, got.files.len())
        };
        assert_eq!(run(0), (vec![".gitignore".to_string()], 1));
        assert_eq!(
            run(1),
            (vec![], 0),
            "nothing before the restart point is offered"
        );
    }

    #[test]
    fn a_walk_in_another_order_than_the_listing_is_refused() {
        if !helper_built() {
            return;
        }
        let p = fixture("crypted.rar");
        let (_, mut src, _) = RarSource::open(&p, &pw("unrar")).unwrap();
        src.order[0].0 = "something else".into();
        let e = src
            .pass(
                Restart::START,
                &mut |_, _| Keep::All,
                &mut Collect::default(),
                &AtomicBool::new(false),
            )
            .unwrap_err();
        assert_eq!(fault_of(&e).map(|f| f.reason), Some(UNSUPPORTED), "{e}");
    }

    #[test]
    fn excluded_files_are_passed_by() {
        if !helper_built() {
            return;
        }
        let p = fixture("crypted.rar");
        // Leaving out the only file leaves nothing to send.
        let opts = OpenOptions {
            password: Some("unrar".into()),
            excludes: vec![".gitignore".into()],
            ..OpenOptions::default()
        };
        let e = RarSource::open(&p, &opts).unwrap_err();
        assert_eq!(
            fault_of(&e).map(|f| f.reason),
            Some(super::super::EMPTY),
            "{e}"
        );
        // A pass never offers or decodes an excluded file.
        let (_, mut src, _) = RarSource::open(&p, &pw("unrar")).unwrap();
        src.order[0].2 = true;
        let mut asked = 0;
        let mut got = Collect::default();
        src.pass(
            Restart::START,
            &mut |_, _| {
                asked += 1;
                Keep::All
            },
            &mut got,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!((asked, got.files.len()), (0, 0));
    }
}
