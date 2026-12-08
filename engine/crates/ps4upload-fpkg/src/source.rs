//! The source of a PS4 game: a folder, or a PS4 fake package the same tree is read out of.

use std::path::{Path, PathBuf};

use crate::{format_err, Error, Result};

/// One file of the source tree: path relative to the user root, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: String,
    pub size: u64,
}

/// The most a `param.json` or `param.sfo` may be to be read whole. Real ones are a few KiB.
pub const MAX_PARAM_BYTES: u64 = 4 << 20;
/// The most one piece of artwork or sound the container carries (`icon0.png`, `pic0.png`,
/// `snd0.at9`, …) or a runtime module may be to be read whole. Real ones are a few MiB.
pub const MAX_ARTWORK_BYTES: u64 = 256 << 20;

/// The whole of a file that is known to be small, refused when the tree lists it as larger than
/// `cap`. A tree's sizes are the image's own claims: a crafted image that lists a terabyte
/// `param.json` is an error here, not an allocation of that size.
pub fn read_small(tree: &mut dyn SourceTree, path: &str, cap: u64) -> Result<Vec<u8>> {
    let too_large = |size: u64| {
        Error::Format(format!(
            "{path} is {size} bytes, more than the {cap} this kind of file may be"
        ))
    };
    if let Some(size) = tree.files().iter().find(|f| f.path == path).map(|f| f.size) {
        if size > cap {
            return Err(too_large(size));
        }
    }
    let bytes = tree.read(path)?;
    if bytes.len() as u64 > cap {
        return Err(too_large(bytes.len() as u64));
    }
    Ok(bytes)
}

/// The game files to convert, whatever they live in. Sizes are known up front, so the
/// plan fixes every offset before the first byte is read. Images seek, so reading takes
/// `&mut self`.
///
/// `Send`, so an opened tree (a `Box<dyn SourceTree>` from [`open`]) can move to the worker
/// thread that builds from it. Every tree here already is: a folder, and images read through
/// [`crate::ReadSeek`], which is `Send`.
pub trait SourceTree: Send {
    fn files(&self) -> &[SourceFile];

    /// The whole file at `path`.
    fn read(&mut self, path: &str) -> Result<Vec<u8>>;

    /// Up to `len` bytes at `offset`. Sources override this so a four-byte module magic
    /// check does not read a 100 MB `eboot.bin` into memory.
    fn read_range(&mut self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        let all = self.read(path)?;
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(all.len());
        let end = start.saturating_add(len).min(all.len());
        Ok(all[start..end].to_vec())
    }

    /// Directories with nothing in them, which a file list cannot express. The image keeps
    /// them: a game may look for one (Minecraft's `data/shaders`).
    fn empty_dirs(&self) -> &[String] {
        &[]
    }

    /// The first `len` bytes of each file in `paths`, in the same order. `progress` is told
    /// how many are done now and then and returns `false` to stop, which ends in
    /// [`Error::Cancelled`]. One after another by default; a folder reads several at once.
    fn read_heads(
        &mut self,
        paths: &[String],
        len: usize,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::with_capacity(paths.len());
        let mut last = std::time::Instant::now();
        for (i, path) in paths.iter().enumerate() {
            if last.elapsed() >= HEADS_REPORT_EVERY {
                last = std::time::Instant::now();
                if !progress(i) {
                    return Err(Error::Cancelled);
                }
            }
            out.push(self.read_range(path, 0, len)?);
        }
        Ok(out)
    }

    /// One line for logs: what the source is and where it came from.
    fn describe(&self) -> String;

    /// What a user should know about this source before using it as a game: a patch package
    /// says which files it leaves to the base game. Nothing for most sources.
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }

    /// Lets go of what reading holds beyond the listing (an archive's decoder and the files it
    /// kept on the way), before the same source is opened again: a read-back then never holds
    /// two decoders. A read after it starts over. Nothing for most sources; a tree that wraps
    /// another passes it on.
    fn release(&mut self) {}
}

/// How often [`SourceTree::read_heads`] reports progress (and can be stopped).
const HEADS_REPORT_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// How many files a folder opens at once in [`SourceTree::read_heads`]. Opening a file costs
/// far more than reading its first bytes, most of all on Windows, where an antivirus scans
/// each open: a 156 GiB game took ~14 minutes at Check source one file at a time. A handful
/// of opens in flight hides that latency without flooding a hard disk or a network share.
const FOLDER_HEAD_READERS: usize = 8;

/// `len` bytes of `root/path` from `offset`, fewer at the end of the file. Reads until `len` or
/// the end: a network or FUSE mount may answer short of either, and a short read is not the
/// end of the file.
fn read_folder_range(root: &Path, path: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let io = |e: std::io::Error| Error::Io(std::io::Error::new(e.kind(), format!("{path}: {e}")));
    let mut file = std::fs::File::open(root.join(path)).map_err(io)?;
    if offset > 0 {
        file.seek(SeekFrom::Start(offset)).map_err(io)?;
    }
    let mut buf = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io(e)),
        }
    }
    buf.truncate(filled);
    Ok(buf)
}

/// A game folder on the filesystem.
pub struct FolderSource {
    root: PathBuf,
    files: Vec<SourceFile>,
    empty_dirs: Vec<String>,
}

impl FolderSource {
    pub fn open(root: &Path) -> Result<Self> {
        let (files, empty_dirs) = scan_tree(root)?;
        Ok(Self {
            root: root.to_path_buf(),
            files,
            empty_dirs,
        })
    }
}

impl SourceTree for FolderSource {
    fn files(&self) -> &[SourceFile] {
        &self.files
    }

    fn empty_dirs(&self) -> &[String] {
        &self.empty_dirs
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        std::fs::read(self.root.join(path))
            .map_err(|e| Error::Io(std::io::Error::new(e.kind(), format!("{path}: {e}"))))
    }

    fn read_range(&mut self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>> {
        read_folder_range(&self.root, path, offset, len)
    }

    fn read_heads(
        &mut self,
        paths: &[String],
        len: usize,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<Vec<u8>>> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Mutex;
        if paths.len() < 2 {
            let mut out = Vec::with_capacity(paths.len());
            for path in paths {
                out.push(read_folder_range(&self.root, path, 0, len)?);
            }
            return Ok(out);
        }
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let results: Mutex<Vec<Option<Result<Vec<u8>>>>> =
            Mutex::new((0..paths.len()).map(|_| None).collect());
        let root = self.root.as_path();
        let workers = FOLDER_HEAD_READERS.min(paths.len());
        let lane = crate::workshop::Lane::current();
        let cancelled = std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    lane.enter();
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(i) else { break };
                    let head = read_folder_range(root, path, 0, len);
                    let failed = head.is_err();
                    if let Ok(mut r) = results.lock() {
                        r[i] = Some(head);
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                    if failed {
                        // The first error is what the build reports; the rest is wasted work.
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                });
            }
            // This thread only reports, so a stop is seen within a tick.
            loop {
                let n = done.load(Ordering::Relaxed);
                if n >= paths.len() || stop.load(Ordering::Relaxed) {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
                if !progress(done.load(Ordering::Relaxed)) {
                    stop.store(true, Ordering::Relaxed);
                    return true;
                }
            }
        });
        if cancelled {
            return Err(Error::Cancelled);
        }
        let results = results
            .into_inner()
            .map_err(|_| crate::Error::Format("a header reader panicked".into()))?;
        // In path order, so the error reported is the first failing file's, as one at a time.
        let mut out = Vec::with_capacity(paths.len());
        for (i, r) in results.into_iter().enumerate() {
            match r {
                Some(head) => out.push(head?),
                None => {
                    // Not read: a reader stopped at an earlier failure.
                    out.push(read_folder_range(root, &paths[i], 0, len)?);
                }
            }
        }
        Ok(out)
    }

    fn describe(&self) -> String {
        format!("folder {}", self.root.display())
    }
}

/// Open whatever `path` names as a source tree: a folder, or a PS4 fake package (`.pkg`).
pub fn open(path: &Path) -> Result<Box<dyn SourceTree>> {
    if path.is_dir() {
        return Ok(Box::new(FolderSource::open(path)?));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "pkg" {
        let mut magic = [0u8; 4];
        let mut file = std::fs::File::open(path)?;
        let ps4 = std::io::Read::read_exact(&mut file, &mut magic).is_ok()
            && crate::ps4_pkg::is_ps4_magic(&magic);
        if ps4 {
            let len = file.metadata()?.len();
            return Ok(Box::new(crate::ps4_pkg::Ps4Package::open(
                Box::new(file),
                len,
                crate::crypto::DEFAULT_PASSCODE,
                format!("pkg {}", path.display()),
            )?));
        }
        return format_err(format!("{} is not a PS4 package", path.display()));
    }
    format_err(format!(
        "{} is neither a folder nor a PS4 package (.pkg)",
        path.display()
    ))
}

/// Junk no package wants, skipped by name at any depth.
pub(crate) fn is_junk(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".ds_store"
        || lower == "thumbs.db"
        || lower == "desktop.ini"
        || lower == "system volume information"
        || lower == ".fseventsd"
        || lower == ".spotlight-v100"
        || lower == ".trashes"
        || name.starts_with("._")
}

/// Walk `root` (a game folder) into its file list, sizes from the filesystem only.
pub fn scan(root: &Path) -> Result<Vec<SourceFile>> {
    Ok(scan_tree(root)?.0)
}

/// [`scan`], plus the directories left with nothing in them once junk is skipped.
pub fn scan_tree(root: &Path) -> Result<(Vec<SourceFile>, Vec<String>)> {
    let mut out = Vec::new();
    let mut empty = Vec::new();
    walk(root, root, &mut out, &mut empty)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    empty.sort();
    Ok((out, empty))
}

/// Walks one directory; returns whether anything under it was kept.
fn walk(
    root: &Path,
    dir: &Path,
    out: &mut Vec<SourceFile>,
    empty: &mut Vec<String>,
) -> Result<bool> {
    let rel = |path: &Path| -> Result<String> {
        Ok(path
            .strip_prefix(root)
            .map_err(|_| Error::Format(format!("{} escaped the source root", path.display())))?
            .to_string_lossy()
            .replace('\\', "/"))
    };
    let mut kept = false;
    let entries = std::fs::read_dir(dir).map_err(|e| {
        Error::Io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", dir.display()),
        ))
    })?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        // A name is stored as it is: one that is not UTF-8 would be renamed by a lossy
        // read, and a backslash in one is a separator in the image's path (and in `rel`),
        // so both are refused here, naming the file, instead of failing with "not found"
        // part-way through the build.
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return format_err(format!(
                "{}: the file name is not valid UTF-8",
                path.display()
            ));
        };
        if name.contains('\\') {
            return format_err(format!(
                "{}: a backslash in a file name cannot be stored in the image",
                path.display()
            ));
        }
        if is_junk(&name) {
            continue;
        }
        let with_path = |e: std::io::Error| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("{}: {e}", path.display()),
            ))
        };
        // A symbolic link counts as what it points at, so a build can be staged as a folder of
        // links (to add or leave out a file) without copying or touching the game's own folder.
        // A dangling one is an error that names it.
        let meta = if entry.file_type().map_err(with_path)?.is_symlink() {
            std::fs::metadata(&path).map_err(with_path)?
        } else {
            entry.metadata().map_err(with_path)?
        };
        if meta.is_dir() {
            if !walk(root, &path, out, empty)? {
                empty.push(rel(&path)?);
            }
            kept = true;
        } else if meta.is_file() {
            out.push(SourceFile {
                path: rel(&path)?,
                size: meta.len(),
            });
            kept = true;
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_heads_match_one_at_a_time_and_keep_order() {
        let dir = crate::test_tmp::temp_path(format!("fpkg-heads-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut paths = Vec::new();
        for i in 0..300u32 {
            let name = format!("sub/f{i:03}.bin");
            let body: Vec<u8> = (0..(i % 50) as u8).map(|b| b ^ (i as u8)).collect();
            std::fs::write(dir.join(&name), &body).unwrap();
            paths.push(name);
        }
        let mut tree = super::FolderSource::open(&dir).unwrap();
        let mut seen = 0usize;
        let heads = tree
            .read_heads(&paths, 0x20, &mut |n| {
                seen = seen.max(n);
                true
            })
            .unwrap();
        let one_by_one: Vec<Vec<u8>> = paths
            .iter()
            .map(|p| tree.read_range(p, 0, 0x20).unwrap())
            .collect();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(heads, one_by_one);
        assert!(seen <= paths.len());
    }

    /// A file that cannot be opened fails the read with its own name, as before.
    #[test]
    fn folder_heads_name_the_missing_file() {
        let dir = crate::test_tmp::temp_path(format!("fpkg-heads-miss-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..40 {
            std::fs::write(
                dir.join(format!("f{i}.bin")),
                b"0123456789abcdef0123456789abcdef",
            )
            .unwrap();
        }
        let mut tree = super::FolderSource::open(&dir).unwrap();
        let mut paths: Vec<String> = (0..40).map(|i| format!("f{i}.bin")).collect();
        paths.insert(20, "gone.bin".into());
        let err = tree.read_heads(&paths, 0x20, &mut |_| true).unwrap_err();
        std::fs::remove_dir_all(&dir).ok();
        assert!(err.to_string().contains("gone.bin"), "{err}");
    }

    /// Stop while the headers are read ends the walk as cancelled.
    #[test]
    fn folder_heads_stop_when_asked() {
        let dir = crate::test_tmp::temp_path(format!("fpkg-heads-stop-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let paths: Vec<String> = (0..2000).map(|i| format!("f{i}.bin")).collect();
        for p in &paths {
            std::fs::write(dir.join(p), [7u8; 64]).unwrap();
        }
        let mut tree = super::FolderSource::open(&dir).unwrap();
        let r = tree.read_heads(&paths, 0x20, &mut |_| false);
        std::fs::remove_dir_all(&dir).ok();
        // A fast disk may finish before the first progress tick; otherwise it is cancelled.
        match r {
            Ok(heads) => assert_eq!(heads.len(), paths.len()),
            Err(e) => assert!(matches!(e, crate::Error::Cancelled), "{e}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_count_as_their_targets() {
        let base = crate::test_tmp::temp_path(format!("fpkg-symlink-{}", std::process::id()));
        let (real, staged) = (base.join("real"), base.join("staged"));
        std::fs::remove_dir_all(&base).ok();
        std::fs::create_dir_all(real.join("sub")).unwrap();
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(real.join("sub/a.bin"), b"abc").unwrap();
        std::fs::write(real.join("eboot.bin"), b"12345").unwrap();
        std::os::unix::fs::symlink(real.join("sub"), staged.join("sub")).unwrap();
        std::os::unix::fs::symlink(real.join("eboot.bin"), staged.join("eboot.bin")).unwrap();
        let (files, empty) = super::scan_tree(&staged).unwrap();
        std::fs::remove_dir_all(&base).ok();
        let got: Vec<(String, u64)> = files.into_iter().map(|f| (f.path, f.size)).collect();
        assert_eq!(got, vec![("eboot.bin".into(), 5), ("sub/a.bin".into(), 3)]);
        assert!(empty.is_empty());
    }

    /// A dangling link and a name the image cannot hold are refused up front, naming the file,
    /// rather than failing as "not found" part-way through a build.
    #[cfg(unix)]
    #[test]
    fn a_dangling_link_and_a_backslash_name_are_refused_by_name() {
        let base = crate::test_tmp::temp_path(format!("fpkg-badname-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("eboot.bin"), b"12345").unwrap();
        std::os::unix::fs::symlink(base.join("missing.bin"), base.join("gone.bin")).unwrap();
        let err = super::scan_tree(&base).unwrap_err().to_string();
        assert!(err.contains("gone.bin"), "{err}");
        std::fs::remove_file(base.join("gone.bin")).unwrap();
        std::fs::write(base.join("a\\b.bin"), b"x").unwrap();
        let err = super::scan_tree(&base).unwrap_err().to_string();
        std::fs::remove_dir_all(&base).ok();
        assert!(
            err.contains("a\\b.bin") && err.contains("backslash"),
            "{err}"
        );
    }

    #[test]
    fn junk_is_skipped_and_sizes_are_recorded() {
        let dir = crate::test_tmp::temp_path(format!("fpkg-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sce_sys/about")).unwrap();
        std::fs::write(dir.join("eboot.bin"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("sce_sys/about/right.sprx"), [0u8; 5]).unwrap();
        std::fs::write(dir.join(".DS_Store"), [0u8; 3]).unwrap();
        std::fs::write(dir.join("._eboot.bin"), [0u8; 3]).unwrap();
        std::fs::create_dir_all(dir.join(".Spotlight-V100")).unwrap();
        std::fs::write(dir.join(".Spotlight-V100/x"), [0u8; 3]).unwrap();
        std::fs::create_dir_all(dir.join(".Trashes/501")).unwrap();
        std::fs::write(dir.join(".Trashes/501/x"), [0u8; 3]).unwrap();
        let files = scan(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(
            files,
            vec![
                SourceFile {
                    path: "eboot.bin".into(),
                    size: 10
                },
                SourceFile {
                    path: "sce_sys/about/right.sprx".into(),
                    size: 5
                },
            ]
        );
    }

    #[test]
    fn a_folder_source_reads_ranges_and_reports_itself() {
        let dir = crate::test_tmp::temp_path(format!("fpkg-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("eboot.bin"), b"0123456789").unwrap();
        let mut tree = open(&dir).unwrap();
        assert_eq!(tree.read_range("eboot.bin", 2, 3).unwrap(), b"234");
        assert_eq!(tree.read_range("eboot.bin", 8, 99).unwrap(), b"89");
        assert_eq!(tree.read_range("eboot.bin", 99, 4).unwrap(), b"");
        assert_eq!(tree.read("eboot.bin").unwrap(), b"0123456789");
        assert!(tree.describe().starts_with("folder "));
        assert_eq!(tree.files().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trees_are_send() {
        fn send<T: Send + ?Sized>() {}
        send::<FolderSource>();
        send::<crate::ps4_pkg::Ps4Package>();
        send::<Box<dyn SourceTree>>();

        let dir = crate::test_tmp::temp_path(format!("fpkg-send-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("eboot.bin"), b"moved").unwrap();
        let mut tree = open(&dir).unwrap();
        let read = std::thread::spawn(move || tree.read("eboot.bin").unwrap())
            .join()
            .unwrap();
        assert_eq!(read, b"moved");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A tree that lists sizes it never has to back: reading a file it lists as huge panics.
    struct Liar(Vec<SourceFile>);
    impl SourceTree for Liar {
        fn files(&self) -> &[SourceFile] {
            &self.0
        }
        fn read(&mut self, path: &str) -> Result<Vec<u8>> {
            let Some(f) = self.0.iter().find(|f| f.path == path) else {
                return Err(Error::Format(format!("no {path}")));
            };
            assert!(
                f.size <= 1 << 20,
                "{path} must be refused by its size, not read"
            );
            Ok(vec![b'{'; f.size as usize])
        }
        fn describe(&self) -> String {
            "liar".into()
        }
    }

    #[test]
    fn a_small_file_listed_as_huge_is_refused_unread() {
        let mut tree = Liar(vec![
            SourceFile {
                path: "sce_sys/param.json".into(),
                size: 1 << 45,
            },
            SourceFile {
                path: "sce_sys/icon0.png".into(),
                size: 100,
            },
        ]);
        let e = read_small(&mut tree, "sce_sys/param.json", MAX_PARAM_BYTES)
            .unwrap_err()
            .to_string();
        assert!(e.contains("more than"), "{e}");
        assert_eq!(
            read_small(&mut tree, "sce_sys/icon0.png", MAX_ARTWORK_BYTES)
                .unwrap()
                .len(),
            100
        );
        // Under the cap by its listing, over it by what came back.
        assert!(read_small(&mut tree, "sce_sys/icon0.png", 99).is_err());
    }
}
