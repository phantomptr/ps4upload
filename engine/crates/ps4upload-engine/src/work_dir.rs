//! The Workshop's work folder: a build writes and reads back there, then only the finished
//! result goes to the output folder (a rename on the same drive, a checked copy on another).
//!
//! Each output folder gets `<work>/ps4upload-work/<hash>/`, so a package stopped while it was
//! read back is found there again (`fpkg::unchecked`). A result whose move failed stays there with
//! a note of the request that made it; the same request again only moves it. Nothing there is
//! left for the user to clear: what no run comes back for is swept after 7 days.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) const SUBDIR: &str = "ps4upload-work";

const CHUNK: usize = 8 << 20;

/// Empty per-output folders older than this are swept.
const EMPTY_AGE: Duration = Duration::from_secs(60 * 60);

/// A finished build whose move failed (or a package stopped while it was read back) is kept this
/// long for a run to come back for it.
const KEPT_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

const NOTE_SUFFIX: &str = ".ps4upload-request";

/// In a folder's copy to the output folder until it is named: a copy the engine never finished
/// can then be told from a user's own folder.
const COPY_MARKER: &str = ".ps4upload-copy";

/// The requested work folder, or `None` when blank. Must be the full path of a folder on this
/// computer.
pub(crate) fn resolve(requested: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(raw) = requested.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if raw.contains("://") {
        return Err(format!(
            "the work folder must be a folder on this computer, not {raw}"
        ));
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err("work_dir is the full path of a folder on this computer".into());
    }
    Ok(Some(path))
}

/// The folder a build into `out_dir` works in. Keyed by path components, so `/out` and `/out/`
/// share one (and case on Windows).
pub(crate) fn job_dir(work: &Path, out_dir: &Path) -> PathBuf {
    let key = out_dir.components().collect::<PathBuf>();
    let mut key = key.to_string_lossy().into_owned();
    if cfg!(windows) {
        key = key.to_lowercase();
    }
    let h = blake3::hash(key.as_bytes()).to_hex();
    work.join(SUBDIR).join(&h[..16])
}

/// Where a build works, and whether its result must be copied to reach the output folder.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub dir: PathBuf,
    pub moves: bool,
}

/// `None` when the work folder is the output folder itself: there is nothing to move then.
/// Refused when the build would be written inside one of `sources`, the game (and update)
/// folders the build reads.
pub(crate) fn prepare(
    work: &Path,
    out_dir: &Path,
    sources: &[&Path],
) -> Result<Option<Place>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    if same_folder(work, out_dir) {
        return Ok(None);
    }
    for src in sources.iter().filter_map(|s| std::fs::canonicalize(s).ok()) {
        if src.is_dir() && canonical_or_self(work).starts_with(&src) {
            return Err(format!(
                "the work folder {} is inside the game folder {}: pick another work folder",
                work.display(),
                src.display()
            ));
        }
    }
    let dir = job_dir(work, out_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("the work folder {}: {e}", dir.display()))?;
    let moves = !rename_works(&dir, out_dir);
    Ok(Some(Place { dir, moves }))
}

/// The same folder: by what the system says, or written the same (`/out` and `/out/`) when it
/// isn't there yet.
fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.components().eq(b.components()),
    }
}

/// `p` canonicalized, or as given when it doesn't exist yet: its nearest existing ancestor
/// canonicalized, with the rest joined back on.
fn canonical_or_self(p: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(c) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(c, |acc: PathBuf, n| acc.join(n));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Whether a result named in `from` can be renamed into `to` (else it is copied).
pub(crate) fn rename_works(from: &Path, to: &Path) -> bool {
    // Probed with a real rename: two Docker bind mounts of one disk share a device number but
    // refuse renames between them. If no probe can be made, assume yes; `place` falls back anyway.
    let name = format!(
        ".ps4upload-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let (a, b) = (from.join(&name), to.join(&name));
    if std::fs::write(&a, b"").is_err() {
        return true;
    }
    match std::fs::rename(&a, &b) {
        Ok(()) => {
            let _ = std::fs::remove_file(&b);
            true
        }
        Err(e) => {
            let _ = std::fs::remove_file(&a);
            !crosses_devices(&e)
        }
    }
}

/// [`job_dir`] for a request, without creating anything.
pub(crate) fn job_dir_for(requested: Option<&str>, out_dir: &Path) -> Option<PathBuf> {
    resolve(requested)
        .ok()
        .flatten()
        .map(|work| job_dir(&work, out_dir))
        .filter(|job| !same_folder(job.parent().and_then(Path::parent).unwrap_or(job), out_dir))
}

/// Clears the way at `built` for this request: another request's build there, or one an earlier
/// run left without a note, is removed. This request's own is left for [`find_same`]. One build
/// runs at a time, so no running build or move is touched.
pub(crate) fn clear_other(built: &Path, fingerprint: &str) -> Result<(), String> {
    if built.symlink_metadata().is_err() {
        return Ok(());
    }
    match read_note(built) {
        Some(n) if n.fingerprint == fingerprint => Ok(()),
        Some(_) => discard(built, "an earlier build of it with other settings"),
        None => discard(built, "an earlier run's build without a note"),
    }
}

/// Removes a finished build from the work folder, with its note. `why` goes to the log.
pub(crate) fn discard(built: &Path, why: &str) -> Result<(), String> {
    match remove_path(built) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "an earlier build in the work folder could not be removed: {}: {e}",
                built.display()
            ))
        }
    }
    let _ = std::fs::remove_file(note_of(built));
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "work folder: removed {} ({why})",
        built.display()
    );
    Ok(())
}

/// Fields that don't change what a build makes, and so don't make it another request: where it
/// goes, how it is named when the name is taken, and how much of the computer it uses.
const NOT_THE_RESULT: [&str; 5] = [
    "output_dir",
    "work_dir",
    "keep_both",
    "gentle",
    "destination",
];

/// Hash of a build request, minus fields that don't change the result. With a work folder, the
/// bytes, files and latest change of the source (and update) count too: a game changed at the
/// same path is built anew, not its earlier build moved. Blocking: a game folder's files are
/// looked at.
pub(crate) fn fingerprint<T: serde::Serialize>(req: &T) -> String {
    let mut v = serde_json::to_value(req).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        let working = o
            .get("work_dir")
            .and_then(|v| v.as_str())
            .is_some_and(|w| !w.trim().is_empty());
        for k in ["source", "update"].into_iter().filter(|_| working) {
            let Some(path) = o.get(k).and_then(|v| v.as_str()).map(str::to_string) else {
                continue;
            };
            if let Some(stamp) = stamp_of(&path) {
                o.insert(format!("{k}_stamp"), serde_json::Value::String(stamp));
            }
        }
        // A kept build is the engine's that made it: a fixed builder makes a new one.
        o.insert(
            "engine_version".into(),
            serde_json::Value::String(env!("CARGO_PKG_VERSION").into()),
        );
        for k in NOT_THE_RESULT {
            o.remove(k);
        }
    }
    blake3::hash(v.to_string().as_bytes()).to_hex().to_string()
}

/// Bytes, files and latest change of a path on this computer; `None` for one that can't be read.
fn stamp_of(path: &str) -> Option<String> {
    fn walk(p: &Path, s: &mut (u64, u64, u128)) -> std::io::Result<()> {
        let meta = p.symlink_metadata()?;
        let at = meta.modified()?.duration_since(std::time::UNIX_EPOCH);
        s.2 = s.2.max(at.map_or(0, |d| d.as_nanos()));
        if meta.is_dir() {
            for e in std::fs::read_dir(p)? {
                walk(&e?.path(), s)?;
            }
        } else {
            s.0 = s.0.saturating_add(meta.len());
            s.1 += 1;
        }
        Ok(())
    }
    let path = path.trim();
    if path.is_empty() || path.contains("://") {
        return None;
    }
    let mut s = (0, 0, 0);
    walk(Path::new(path), &mut s).ok()?;
    Some(format!("{}:{}:{}", s.0, s.1, s.2))
}

/// What a build's note records: the request that made it, and the package's content id.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub fingerprint: String,
    pub content_id: Option<String>,
}

/// Records which request made `built`; written before the move so a failed one is found again.
pub(crate) fn note_request(built: &Path, fingerprint: &str, content_id: Option<&str>) {
    let note = note_of(built);
    let text = match content_id.map(str::trim).filter(|c| !c.is_empty()) {
        Some(id) => format!("{fingerprint}\n{id}\n"),
        None => format!("{fingerprint}\n"),
    };
    if let Err(e) = std::fs::write(&note, text) {
        ps4upload_core::clog!(Warn, "fpkg", "work folder: {}: {e}", note.display());
    }
}

fn read_note(built: &Path) -> Option<Note> {
    let text = std::fs::read_to_string(note_of(built)).ok()?;
    let mut lines = text.lines().map(str::trim);
    let fingerprint = lines.next().filter(|l| !l.is_empty())?.to_string();
    let content_id = lines.next().filter(|l| !l.is_empty()).map(str::to_string);
    Some(Note {
        fingerprint,
        content_id,
    })
}

/// The build this request made in `dir` whose move failed, whatever it is named ("keep both"
/// may name this run's build otherwise), with its note.
pub(crate) fn find_same(dir: &Path, fingerprint: &str) -> Option<(PathBuf, Note)> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let name = e.file_name();
        let built = name
            .to_str()?
            .strip_prefix('.')?
            .strip_suffix(NOTE_SUFFIX)
            .filter(|n| !n.is_empty())?
            .to_string();
        let built = dir.join(built);
        built.symlink_metadata().ok()?;
        let note = read_note(&built).filter(|n| n.fingerprint == fingerprint)?;
        Some((built, note))
    })
}

fn note_of(built: &Path) -> PathBuf {
    let name = built.file_name().unwrap_or_default().to_string_lossy();
    built.with_file_name(format!(".{name}{NOTE_SUFFIX}"))
}

/// `<path>.partial`.
pub(crate) fn partial_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}

/// Sweeps the work folder: leftovers of builds that never finished, packages stopped while they
/// were read back and finished builds that no run came back for in [`KEPT_AGE`], notes whose
/// build is gone, and per-output folders empty for an hour. `busy` (the running build's partial)
/// is never touched.
pub(crate) fn sweep(work: &Path, busy: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(work.join(SUBDIR)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') || !path.is_dir() {
            continue;
        }
        sweep_leftovers(&path, busy, KEPT_AGE);
        sweep_kept(&path, KEPT_AGE);
        sweep_notes(&path);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > EMPTY_AGE);
        if old {
            let _ = std::fs::remove_dir(&path); // Fails unless empty.
        }
    }
}

/// [`sweep`] of the work folder a per-output folder is in.
pub(crate) fn sweep_for(job: Option<&Path>, busy: Option<&Path>) {
    if let Some(work) = job.and_then(Path::parent).and_then(Path::parent) {
        sweep(work, busy);
    }
}

fn older_than(p: &Path, age: Duration) -> bool {
    std::fs::symlink_metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|a| a > age)
}

/// What builds left unfinished in a per-output folder: a package's `<name>.pkg.partial` (kept
/// for `age` when it was written in full and waits to be checked), the read-back list of one
/// that is gone, and a game folder's `<name>.partial`. One build runs at a time, so nothing but
/// `busy` is being written.
fn sweep_leftovers(dir: &Path, busy: Option<&Path>, age: Duration) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if Some(path.as_path()) == busy {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && name.ends_with(".partial") {
            if remove_path(&path).is_ok() {
                ps4upload_core::clog!(
                    Info,
                    "fpkg",
                    "work folder: removed {} (an unfinished game folder)",
                    path.display()
                );
            }
        } else if kind.is_file() && name.ends_with(".pkg.partial") {
            if crate::fpkg::is_unchecked(&path) && !older_than(&path, age) {
                continue;
            }
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(crate::fpkg::check_path(&path));
            ps4upload_core::clog!(
                Info,
                "fpkg",
                "work folder: removed {} (an unfinished package)",
                path.display()
            );
        } else if kind.is_file() && name.ends_with(".pkg.partial.check") {
            let partial = path.with_extension("");
            if partial.symlink_metadata().is_err() {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// Finished builds in a per-output folder (a move that failed and was never run again, or one
/// a crash left without a note) older than `age`, from their note or else their own time.
/// Everything else a build keeps there is dot-named or unfinished, and is [`sweep_leftovers`]'.
fn sweep_kept(dir: &Path, age: Duration) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with('.') || UNFINISHED.iter().any(|s| name.ends_with(s)) {
            continue;
        }
        let built = e.path();
        let stamp = std::fs::metadata(note_of(&built))
            .or_else(|_| built.symlink_metadata())
            .and_then(|m| m.modified());
        if stamp
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|a| a > age)
        {
            let _ = discard(&built, "no run came back to move it");
        }
    }
}

/// What builds write before they are finished: [`sweep_leftovers`]', not [`sweep_kept`]'s.
const UNFINISHED: [&str; 2] = [".partial", ".partial.check"];

fn sweep_notes(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let built = name
            .to_str()
            .and_then(|n| n.strip_prefix('.'))
            .and_then(|n| n.strip_suffix(NOTE_SUFFIX))
            .filter(|n| !n.is_empty());
        if built.is_some_and(|b| dir.join(b).symlink_metadata().is_err()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Moves the checked `built` to `target`, never replacing anything: a rename, or across drives a
/// copy to `<target>.partial` that is checked (read back in full with `full_check`, else by size)
/// and then named. On failure the copy is removed and `built` kept for the same request to move
/// later, unless the failure is that `target` is taken: then `built` is removed too.
pub(crate) fn place(
    built: &Path,
    target: &Path,
    full_check: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    place_with(built, target, full_check, false, cancel, progress)
}

fn place_with(
    built: &Path,
    target: &Path,
    full_check: bool,
    force_copy: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    // The name is taken in the output folder: this build can't go there, so it goes, as a build
    // without a work folder is removed when its name is taken while it runs.
    let taken = || {
        let gone = match discard(built, "its name is taken in the output folder") {
            Ok(()) => "was removed from the work folder".to_string(),
            Err(e) => format!("could not be removed from the work folder ({e})"),
        };
        format!(
            "{} already exists, so this build was not moved there and {gone}",
            target.display()
        )
    };
    // Anything else: kept, and the same build run again only moves it.
    let kept = |why: String| {
        format!(
            "{why}. The finished, checked build stays in the work folder: make the same game \
             again with the same settings to finish the move"
        )
    };
    if target.symlink_metadata().is_ok() {
        return Err(taken());
    }
    let out_dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if !force_copy {
        match crate::pkg_rename::rename_no_overwrite(built, target) {
            Ok(()) => {
                sync_dir(out_dir);
                let _ = std::fs::remove_file(note_of(built));
                return Ok(());
            }
            Err(e) if crosses_devices(&e) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken()),
            Err(e) => return Err(kept(format!("{}: {e}", target.display()))),
        }
    }

    let partial = partial_of(target);
    if partial.symlink_metadata().is_ok() {
        // One build runs at a time: an unfinished copy or package of ours there is a leftover.
        if !our_leftover(&partial) || remove_path(&partial).is_err() {
            return Err(kept(format!("{} already exists", partial.display())));
        }
    }
    let (total, _) = measure(built).map_err(|e| kept(format!("{}: {e}", built.display())))?;
    let is_dir = built.is_dir();
    let named = copy_checked(built, &partial, total, full_check, cancel, progress)
        .map_err(Naming::Failed)
        .and_then(|()| {
            name_copy(&partial, target, is_dir)?;
            if is_dir {
                // Only once named: a read-only folder would keep its marker from being removed.
                if let Ok(meta) = std::fs::metadata(built) {
                    let _ = std::fs::set_permissions(target, meta.permissions());
                }
            }
            Ok(())
        });
    if let Err(e) = named {
        let left = match remove_path(&partial) {
            Err(r) if r.kind() != std::io::ErrorKind::NotFound => format!(
                ". Its unfinished copy at {} could not be removed yet ({r}); the next move into \
                 this output folder removes it",
                partial.display()
            ),
            _ => String::new(),
        };
        return Err(match e {
            Naming::Taken => format!("{}{left}", taken()),
            Naming::Failed(_) if cancel.load(Ordering::Relaxed) => {
                kept(format!("the move to the output folder was cancelled{left}"))
            }
            Naming::Failed(e) => kept(format!("the move to the output folder failed: {e}{left}")),
        });
    }
    sync_dir(out_dir);
    if let Err(e) = remove_path(built) {
        ps4upload_core::clog!(
            Warn,
            "fpkg",
            "work folder: {} could not be removed: {e}",
            built.display()
        );
    }
    let _ = std::fs::remove_file(note_of(built));
    Ok(())
}

/// A `<name>.partial` this engine left in an output folder: a folder's copy (it holds the
/// marker), or a package's partial file that isn't waiting to be checked.
fn our_leftover(partial: &Path) -> bool {
    match partial.symlink_metadata() {
        Ok(m) if m.is_dir() => partial.join(COPY_MARKER).is_file(),
        Ok(m) if m.is_file() => {
            let name = partial.to_string_lossy().to_ascii_lowercase();
            name.ends_with(".pkg.partial") && !crate::fpkg::is_unchecked(partial)
        }
        _ => false,
    }
}

/// Why the copy to the output folder didn't get its name.
enum Naming {
    /// Something else took the name meanwhile.
    Taken,
    Failed(String),
}

/// Names the checked copy `partial` as `target`, never replacing anything. A named folder whose
/// marker can't be taken out is removed again, or put back under its `.partial` name: it is this
/// copy, just renamed there.
fn name_copy(partial: &Path, target: &Path, is_dir: bool) -> Result<(), Naming> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    if let Err(e) = crate::pkg_rename::rename_no_overwrite(partial, target) {
        return Err(if e.kind() == std::io::ErrorKind::AlreadyExists {
            Naming::Taken
        } else {
            Naming::Failed(format!(
                "the checked copy could not be renamed to {name} ({e})"
            ))
        });
    }
    if is_dir {
        let marker = target.join(COPY_MARKER);
        if let Err(e) = std::fs::remove_file(&marker) {
            let undone = remove_path(target)
                .or_else(|_| crate::pkg_rename::rename_no_overwrite(target, partial));
            return Err(Naming::Failed(match undone {
                Ok(()) => format!(
                    "the checked copy was named {name}, but its marker file could not be \
                     removed ({e}), so it was taken away again"
                ),
                Err(r) => format!(
                    "the checked copy was named {name}, but its marker file could not be \
                     removed ({e}), nor the copy taken away again ({r}): delete {} yourself",
                    target.display()
                ),
            }));
        }
        sync_dir(target);
    }
    Ok(())
}

/// Writes a folder's entries to its drive (Unix); nothing elsewhere.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(f) = std::fs::File::open(dir) {
        let _ = f.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// EXDEV on Unix, ERROR_NOT_SAME_DEVICE on Windows.
fn crosses_devices(e: &std::io::Error) -> bool {
    match e.raw_os_error() {
        Some(18) => cfg!(unix),
        Some(17) => cfg!(windows),
        _ => false,
    }
}

/// Removes a file or folder; read-only folders inside are made writable first if needed.
fn remove_path(p: &Path) -> std::io::Result<()> {
    if !p.symlink_metadata()?.is_dir() {
        return std::fs::remove_file(p);
    }
    std::fs::remove_dir_all(p).or_else(|e| {
        if e.kind() != std::io::ErrorKind::PermissionDenied {
            return Err(e);
        }
        make_folders_writable(p);
        std::fs::remove_dir_all(p)
    })
}

fn make_folders_writable(dir: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let mut perms = meta.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(perms.mode() | 0o700);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    let _ = std::fs::set_permissions(dir, perms);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        make_folders_writable(&e.path());
    }
}

/// Total bytes and file count of a file or folder.
pub(crate) fn measure(p: &Path) -> std::io::Result<(u64, u64)> {
    let meta = p.symlink_metadata()?;
    if !meta.is_dir() {
        return Ok((meta.len(), 1));
    }
    let (mut bytes, mut files) = (0u64, 0u64);
    for entry in std::fs::read_dir(p)? {
        let (b, f) = measure(&entry?.path())?;
        bytes = bytes.saturating_add(b);
        files += f;
    }
    Ok((bytes, files))
}

fn copy_checked(
    from: &Path,
    to: &Path,
    total: u64,
    full_check: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let mut done = 0u64;
    progress(0, total);
    if from.is_dir() {
        std::fs::create_dir(to).map_err(|e| format!("{}: {e}", to.display()))?;
        // The marker tells the copy from a user's folder if the engine stops mid-copy.
        std::fs::write(to.join(COPY_MARKER), b"").map_err(|e| format!("{}: {e}", to.display()))?;
        copy_dir(from, to, total, full_check, cancel, &mut done, progress)?;
    } else {
        copy_file(from, to, total, full_check, cancel, &mut done, progress)?;
    }
    progress(total, total);
    Ok(())
}

fn copy_dir(
    from: &Path,
    to: &Path,
    total: u64,
    full_check: bool,
    cancel: &AtomicBool,
    done: &mut u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    for entry in std::fs::read_dir(from).map_err(|e| io(from, e))? {
        let entry = entry.map_err(|e| io(from, e))?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let kind = entry.file_type().map_err(|e| io(&src, e))?;
        if kind.is_dir() {
            std::fs::create_dir(&dst).map_err(|e| io(&dst, e))?;
            copy_dir(&src, &dst, total, full_check, cancel, done, progress)?;
            // After its contents: it may be read-only.
            if let Ok(meta) = std::fs::metadata(&src) {
                let _ = std::fs::set_permissions(&dst, meta.permissions());
            }
        } else if kind.is_symlink() {
            #[cfg(unix)]
            {
                let link = std::fs::read_link(&src).map_err(|e| io(&src, e))?;
                std::os::unix::fs::symlink(link, &dst).map_err(|e| io(&dst, e))?;
            }
            #[cfg(not(unix))]
            return Err(format!("{}: a link can't be copied here", src.display()));
        } else {
            copy_file(&src, &dst, total, full_check, cancel, done, progress)?;
        }
    }
    sync_dir(to);
    Ok(())
}

fn copy_file(
    from: &Path,
    to: &Path,
    total: u64,
    full_check: bool,
    cancel: &AtomicBool,
    done: &mut u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let mut src = std::fs::File::open(from).map_err(|e| io(from, e))?;
    let src_meta = src.metadata().map_err(|e| io(from, e))?;
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| io(to, e))?;
    let mut hasher = full_check.then(blake3::Hasher::new);
    let mut buf = vec![0u8; CHUNK];
    let mut written = 0u64;
    loop {
        if ps4upload_fpkg::workshop::checkpoint(cancel) {
            return Err("cancelled".into());
        }
        let n = src.read(&mut buf).map_err(|e| io(from, e))?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).map_err(|e| io(to, e))?;
        if let Some(h) = hasher.as_mut() {
            h.update(&buf[..n]);
        }
        written += n as u64;
        *done += n as u64;
        progress(*done, total);
    }
    ps4upload_fpkg::durable::sync_all(&dst).map_err(|e| io(to, e))?;
    drop(dst);
    let _ = std::fs::set_permissions(to, src_meta.permissions());
    let on_disk = std::fs::metadata(to).map_err(|e| io(to, e))?.len();
    if written != src_meta.len() || on_disk != written {
        return Err(format!(
            "{}: {on_disk} bytes were written of {}",
            to.display(),
            src_meta.len()
        ));
    }
    if let Some(h) = hasher {
        let want = h.finalize();
        let got = hash_file(to, cancel).map_err(|e| io(to, e))?;
        if got != want {
            return Err(format!(
                "{}: the copy reads back different from the build",
                to.display()
            ));
        }
    }
    Ok(())
}

fn hash_file(p: &Path, cancel: &AtomicBool) -> std::io::Result<blake3::Hash> {
    let mut f = std::fs::File::open(p)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        if ps4upload_fpkg::workshop::checkpoint(cancel) {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h.finalize());
        }
        h.update(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let d = crate::test_tmp::temp_path(format!(
            "ps4upload-work-dir-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn another_drive_is_a_checked_copy_then_the_work_copy_goes() {
        for full in [false, true] {
            let base = temp("copy");
            let built = base.join("G.pkg");
            let data: Vec<u8> = (0..(CHUNK + 4096)).map(|i| (i % 251) as u8).collect();
            std::fs::write(&built, &data).unwrap();
            let target = base.join("out").join("G.pkg");
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            let mut last = (0, 0);
            place_with(
                &built,
                &target,
                full,
                true,
                &AtomicBool::new(false),
                &mut |d, t| last = (d, t),
            )
            .unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), data);
            assert!(!built.exists());
            assert!(!partial_of(&target).exists());
            assert_eq!(last, (data.len() as u64, data.len() as u64));
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[test]
    fn on_one_drive_it_is_a_rename() {
        let base = temp("rename");
        let built = base.join("G.pkg");
        std::fs::write(&built, b"package").unwrap();
        note_request(&built, "fp", None);
        let target = base.join("out").join("G.pkg");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        place(
            &built,
            &target,
            true,
            &AtomicBool::new(false),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"package");
        assert!(!built.exists() && !note_of(&built).exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_failed_or_stopped_move_keeps_the_build_and_leaves_nothing_in_the_output() {
        let base = temp("fail");
        let built = base.join("G.pkg");
        let data: Vec<u8> = (0..(CHUNK + 10)).map(|i| (i % 7) as u8).collect();
        std::fs::write(&built, &data).unwrap();
        note_request(&built, "fp", None);
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let target = out.join("G.pkg");
        let partial = partial_of(&target);

        // Stopped: the copy goes, the build and its note stay for the same build run again,
        // and nothing is left for the user to do by hand.
        let why = place_with(
            &built,
            &target,
            true,
            true,
            &AtomicBool::new(true),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert!(why.contains("cancelled"), "{why}");
        assert!(why.contains("with the same settings"), "{why}");
        assert!(!why.contains("yourself"), "{why}");
        assert_eq!(std::fs::read(&built).unwrap(), data);
        assert!(!partial.exists() && !target.exists());
        assert!(find_same(&base, "fp").is_some());

        // Something took the name meanwhile: nothing replaced, by rename or by copy, and the
        // build that can't go there is removed with its note.
        std::fs::write(&target, b"theirs").unwrap();
        for force_copy in [false, true] {
            std::fs::write(&built, &data).unwrap();
            note_request(&built, "fp", None);
            let why = place_with(
                &built,
                &target,
                false,
                force_copy,
                &AtomicBool::new(false),
                &mut |_, _| {},
            )
            .unwrap_err();
            assert!(
                why.contains("already exists") && why.contains("removed"),
                "{why}"
            );
            assert_eq!(std::fs::read(&target).unwrap(), b"theirs");
            assert!(!built.exists() && !note_of(&built).exists());
            assert!(!partial.exists());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_leftover_copy_in_the_output_folder_goes_and_a_users_folder_stays() {
        let base = temp("leftover");
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let built = base.join("Game");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::write(built.join("eboot.bin"), b"eboot").unwrap();
        let target = out.join("Game");
        let partial = partial_of(&target);

        // Someone's own folder of that name: kept, and so is the build.
        std::fs::create_dir(&partial).unwrap();
        std::fs::write(partial.join("mine.txt"), b"mine").unwrap();
        let no = &AtomicBool::new(false);
        let why = place_with(&built, &target, true, true, no, &mut |_, _| {}).unwrap_err();
        assert!(why.contains("already exists"), "{why}");
        assert!(partial.join("mine.txt").exists() && built.exists());

        // A copy the engine never finished (it holds the marker): removed, and the move goes on.
        std::fs::remove_dir_all(&partial).unwrap();
        std::fs::create_dir(&partial).unwrap();
        std::fs::write(partial.join(COPY_MARKER), b"").unwrap();
        place_with(&built, &target, true, true, no, &mut |_, _| {}).unwrap();
        assert_eq!(std::fs::read(target.join("eboot.bin")).unwrap(), b"eboot");
        assert!(!target.join(COPY_MARKER).exists() && !partial.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_copy_that_cant_be_named_is_not_said_to_be_kept_under_its_partial_name() {
        let failed = |r: Result<(), Naming>| match r {
            Err(Naming::Failed(why)) => why,
            Err(Naming::Taken) => panic!("not taken"),
            Ok(()) => panic!("named"),
        };
        let base = temp("name");
        let target = base.join("G.pkg");
        let partial = partial_of(&target);

        // The rename fails: no "kept as .partial".
        let why = failed(name_copy(&partial, &target, false));
        assert!(why.contains("could not be renamed to G.pkg"), "{why}");
        assert!(!why.contains("kept as"), "{why}");

        // A folder named, but its marker won't go: taken away again, not left in the output.
        let target = base.join("Game");
        let partial = partial_of(&target);
        std::fs::create_dir(&partial).unwrap();
        std::fs::write(partial.join("eboot.bin"), b"x").unwrap();
        let why = failed(name_copy(&partial, &target, true));
        assert!(
            why.contains("marker file") && why.contains("taken away"),
            "{why}"
        );
        assert!(!target.exists() && !partial.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_is_copied_whole_read_only_folders_included() {
        let base = temp("folder");
        let built = base.join("Game");
        std::fs::create_dir_all(built.join("sce_sys/sub")).unwrap();
        std::fs::write(built.join("eboot.bin"), b"eboot").unwrap();
        std::fs::write(built.join("sce_sys/sub/a.bin"), vec![3u8; CHUNK + 1]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro = std::fs::Permissions::from_mode(0o555);
            std::fs::set_permissions(built.join("sce_sys/sub"), ro).unwrap();
        }
        let target = base.join("out").join("Game");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        place_with(
            &built,
            &target,
            true,
            true,
            &AtomicBool::new(false),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(std::fs::read(target.join("eboot.bin")).unwrap(), b"eboot");
        assert_eq!(
            std::fs::read(target.join("sce_sys/sub/a.bin")).unwrap(),
            vec![3u8; CHUNK + 1]
        );
        assert!(
            !target.join(COPY_MARKER).exists(),
            "named: the marker is gone"
        );
        assert!(
            !built.exists(),
            "the work copy went, read-only folder and all"
        );
        make_folders_writable(&base);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[derive(serde::Serialize)]
    struct Req {
        source: String,
        name: Option<String>,
        make: &'static str,
        keep_both: bool,
        gentle: bool,
        output_dir: Option<String>,
        leave_out_languages: Vec<String>,
    }

    fn req(source: &str) -> Req {
        Req {
            source: source.into(),
            name: None,
            make: "pkg",
            keep_both: false,
            gentle: false,
            output_dir: None,
            leave_out_languages: Vec::new(),
        }
    }

    #[test]
    fn the_fingerprint_names_what_is_made_not_where_it_goes_or_how() {
        let plain = fingerprint(&req("/games/G"));
        // Where it goes, how a taken name is handled and how much of the computer it uses.
        let mut r = req("/games/G");
        r.keep_both = true;
        r.gentle = true;
        r.output_dir = Some("/usb".into());
        assert_eq!(fingerprint(&r), plain);
        // Another source, another name, a folder, or languages left out: another build.
        assert_ne!(fingerprint(&req("/games/H")), plain);
        let mut r = req("/games/G");
        r.name = Some("Other".into());
        assert_ne!(fingerprint(&r), plain);
        let mut r = req("/games/G");
        r.make = "folder";
        assert_ne!(fingerprint(&r), plain);
        let mut r = req("/games/G");
        r.leave_out_languages = vec!["fr".into()];
        assert_ne!(fingerprint(&r), plain);
    }

    #[test]
    fn with_a_work_folder_a_source_changed_at_the_same_path_is_another_request() {
        #[derive(serde::Serialize)]
        struct Work<'a> {
            source: &'a Path,
            update: Option<&'a Path>,
            work_dir: &'a str,
        }
        let dir = temp("stamp");
        let game = dir.join("CUSA01234-app");
        std::fs::create_dir_all(game.join("sce_sys")).unwrap();
        std::fs::write(game.join("eboot.bin"), b"v1.00").unwrap();
        let update = dir.join("CUSA01234-patch.pkg");
        std::fs::write(&update, b"update v1").unwrap();
        let of = |work_dir: &str| {
            fingerprint(&Work {
                source: &game,
                update: Some(&update),
                work_dir,
            })
        };
        let (with, without) = (of("/work"), of(""));
        assert_eq!(of("/work"), with, "nothing changed");
        assert_eq!(
            of("/other-work"),
            with,
            "the work folder itself is no other request"
        );

        // Another dump at the same path, or a new update of the same name.
        std::fs::write(game.join("eboot.bin"), b"v1.05!").unwrap();
        assert_ne!(of("/work"), with);
        let changed = of("/work");
        std::fs::write(&update, b"update v1.05").unwrap();
        assert_ne!(of("/work"), changed);
        // Without a work folder nothing is kept, so nothing is looked at.
        assert_eq!(of(""), without);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_build_is_found_by_its_request_whatever_its_name() {
        let dir = temp("find");
        let built = dir.join("Game (2).pkg");
        std::fs::write(&built, b"x").unwrap();
        note_request(&built, "fp1", Some("UP9999-TEST00042_00-PS4UPLOADTESTGAM"));
        let (found, note) = find_same(&dir, "fp1").unwrap();
        assert_eq!(found, built);
        assert_eq!(
            note.content_id.as_deref(),
            Some("UP9999-TEST00042_00-PS4UPLOADTESTGAM")
        );
        assert!(find_same(&dir, "fp2").is_none());

        // Clearing the way for "fp1": its own build stays, another request's goes.
        clear_other(&built, "fp1").unwrap();
        assert!(built.exists());
        let other = dir.join("Other.pkg");
        std::fs::write(&other, b"x").unwrap();
        note_request(&other, "fp2", None);
        clear_other(&other, "fp1").unwrap();
        assert!(!other.exists() && !note_of(&other).exists());
        clear_other(&dir.join("none"), "fp1").unwrap();

        // Unnoted: never found, and cleared too.
        let bare = dir.join("Bare.pkg");
        std::fs::write(&bare, b"x").unwrap();
        assert!(find_same(&dir, "fp1").is_some_and(|(b, _)| b == built));
        clear_other(&bare, "fp1").unwrap();
        assert!(!bare.exists());
        // A note whose build is gone finds nothing, and the sweep takes it.
        std::fs::remove_file(&built).unwrap();
        assert!(find_same(&dir, "fp1").is_none());
        sweep_notes(&dir);
        assert!(!note_of(&built).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finished_builds_no_run_came_back_for_are_swept_and_nothing_unfinished() {
        let dir = temp("kept-age");
        let noted = dir.join("G.pkg");
        let bare = dir.join("Game");
        std::fs::write(&noted, b"x").unwrap();
        note_request(&noted, "fp", None);
        std::fs::create_dir(&bare).unwrap();
        // What the leftover sweep owns, and what is dot-named, is not this sweep's.
        let unfinished = [dir.join("H.pkg.partial"), dir.join("H.pkg.partial.check")];
        for p in &unfinished {
            std::fs::write(p, b"x").unwrap();
        }
        std::fs::create_dir(dir.join("Other.partial")).unwrap();

        // Young: kept.
        sweep_kept(&dir, Duration::from_secs(3600));
        assert!(noted.exists() && bare.exists());

        // Old: the finished ones go, with the note.
        sweep_kept(&dir, Duration::ZERO);
        assert!(!noted.exists() && !note_of(&noted).exists() && !bare.exists());
        assert!(unfinished.iter().all(|p| p.exists()));
        assert!(dir.join("Other.partial").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unfinished_builds_are_swept_but_not_the_running_one() {
        let dir = temp("leftovers");
        let killed = dir.join("K.pkg.partial");
        let running = dir.join("R.pkg.partial");
        let folder = dir.join("CUSA01234-app.partial");
        let lone_check = dir.join("Gone.pkg.partial.check");
        std::fs::write(&killed, b"x").unwrap();
        std::fs::write(&running, b"x").unwrap();
        std::fs::create_dir_all(folder.join("sce_sys")).unwrap();
        std::fs::write(&lone_check, b"{}").unwrap();
        sweep_leftovers(&dir, Some(&running), KEPT_AGE);
        assert!(!killed.exists() && !folder.exists() && !lone_check.exists());
        assert!(running.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_output_folder_as_work_folder_is_no_work_folder_and_one_in_the_game_is_refused() {
        let base = temp("prepare");
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        assert!(prepare(&out, &out, &[]).unwrap().is_none());
        assert!(prepare(&base.join("out/."), &base.join("out/"), &[])
            .unwrap()
            .is_none());
        assert!(
            !out.join(SUBDIR).exists(),
            "nothing made in the output folder"
        );
        assert!(job_dir_for(Some(&out.to_string_lossy()), &out).is_none());

        let game = base.join("CUSA01234");
        let update = base.join("CUSA01234-patch");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&update).unwrap();
        for work in [
            game.clone(),
            game.join("work"),
            game.join("not/yet/made"),
            update.join("work"),
        ] {
            let why = prepare(&work, &out, &[&game, &update]).unwrap_err();
            assert!(why.contains("inside the game folder"), "{why}");
        }
        assert!(!game.join("work").exists() && !game.join("not").exists());
        // Beside the game, or a game that is a package: fine.
        let place = prepare(&base.join("work"), &out, &[&game])
            .unwrap()
            .unwrap();
        assert!(place.dir.starts_with(base.join("work").join(SUBDIR)));
        assert_eq!(
            Some(place.dir.clone()),
            job_dir_for(Some(&base.join("work").to_string_lossy()), &out)
        );
        assert!(!place.moves, "one drive: a rename");
        assert!(prepare(&base.join("work"), &out, &[&base.join("G.pkg")]).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_work_folder_is_a_full_path_on_this_computer() {
        assert_eq!(resolve(None), Ok(None));
        assert_eq!(resolve(Some("  ")), Ok(None));
        assert!(resolve(Some("smb://nas/share")).is_err());
        assert!(resolve(Some("relative/work")).is_err());
        let abs = std::env::temp_dir();
        assert_eq!(resolve(abs.to_str()), Ok(Some(abs.clone())));
        // "/out" and "/out/" share one folder.
        assert_eq!(
            job_dir(&abs, Path::new("/out")),
            job_dir(&abs, Path::new("/out/"))
        );
        assert_ne!(
            job_dir(&abs, Path::new("/out")),
            job_dir(&abs, Path::new("/other"))
        );
    }
}
