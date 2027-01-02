//! What the automatic save backups (saves_auto.rs) do besides copying saves to this computer:
//!
//! - **A copy on a PS4 drive** (`console_drive`: `/data`, `/mnt/usb0`..`/mnt/usb7`, `/mnt/ext0`,
//!   `/mnt/ext1`): each new backup is also written by the helper to
//!   `<drive>/ps4upload/save-backups/<the same folders as on this computer>`, each file read back
//!   by its size, and the `keep` newest automatic versions of a game are kept there. A reset of
//!   the PS4 wipes `/data`, formatting a drive wipes that drive: the copy on this computer stays
//!   the safer one. It goes back like any backup once it is on a computer again.
//! - **Folders on the PS4** (`folders`): folders a homebrew app or an emulator keeps its saves in
//!   (under `/data`, `/user/data`, a USB drive or extended storage). With every pass each one that
//!   changed is zipped into `<dir>/Folders/<PS4>/<folder>/<YYYY-MM-DD_HHMMSS>.zip`, `keep` versions
//!   kept, and copied to the PS4 drive too when that copy is on. A restore
//!   (`POST /api/ps4/saves/folders/restore`) first zips what the folder holds now (`_beforerestore`,
//!   kept until removed by hand), then writes the backup's files back into it; files the backup
//!   does not have stay as they are.
//! - **The record of the runs** (`GET /api/ps4/saves/auto/runs`): what the last passes did for each
//!   game and folder, in each place (`local`, `share` for the saved server, `drive`), with Cancel,
//!   Retry for the ones that failed and Continue.
//!
//! Not tried on a PS4 yet.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ava1::wire::Message;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{api_err, AppState};

/// The backups' folder on a PS4 drive.
pub const DRIVE_DIR: &str = "ps4upload/save-backups";
/// The folder backups' folder, in the backup folder (and on the drive's).
pub const FOLDERS: &str = "Folders";
/// The tag of the zip made of a folder just before a restore wrote over it.
pub const BEFORE_RESTORE: &str = "beforerestore";
/// Files and folders one folder backup takes at most.
const MAX_ENTRIES: usize = 20_000;
/// How deep a folder backup goes.
const MAX_DEPTH: usize = 32;
/// A zip read from a PS4 drive to restore is held whole: at most this big.
const MAX_DRIVE_ZIP: u64 = 1 << 30;

// ─── A copy on a PS4 drive ────────────────────────────────────────────────────

/// A drive the copy may go to.
pub fn drive_ok(d: &str) -> bool {
    match d {
        "/data" | "/mnt/ext0" | "/mnt/ext1" => true,
        _ => d.len() == 9 && d.starts_with("/mnt/usb") && (b'0'..=b'7').contains(&d.as_bytes()[8]),
    }
}

/// How the last copies to a PS4 drive went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConsoleCopy {
    /// When (Unix ms); 0: never.
    pub at: u64,
    pub copied: u32,
    pub skipped: u32,
    pub failed: u32,
    /// The first failure, in words.
    #[serde(default)]
    pub note: Option<String>,
}

/// `local`'s path under `dir` on the drive, `/`-separated; None when it is not under `dir`.
pub(crate) fn drive_path(drive: &str, dir: &Path, local: &Path) -> Option<String> {
    let rel = local.strip_prefix(dir).ok()?;
    let mut out = format!("{drive}/{DRIVE_DIR}");
    for part in rel.components() {
        let std::path::Component::Normal(p) = part else {
            return None;
        };
        out.push('/');
        out.push_str(&p.to_string_lossy());
    }
    Some(out)
}

/// Writes the file `local` as `path` on the PS4, a chunk at a time: the helper keeps it under a
/// temporary name and gives it its name with the last chunk, never over a file there. Its size
/// is read back. Returns its bytes.
pub(crate) async fn put_file(
    c: &Client,
    addr: &str,
    path: &str,
    local: &Path,
) -> Result<u64, String> {
    let mut f = std::fs::File::open(local).map_err(|e| format!("{}: {e}", local.display()))?;
    let len = f
        .metadata()
        .map_err(|e| format!("{}: {e}", local.display()))?
        .len();
    let chunk = gen::FSW_CHUNK_MAX as usize;
    let mut offset = 0u64;
    let mut buf = vec![0u8; chunk];
    loop {
        let want = ((len - offset) as usize).min(chunk);
        f.read_exact(&mut buf[..want])
            .map_err(|e| format!("{}: {e}", local.display()))?;
        let last = offset + want as u64 >= len;
        let mut flags = gen::FSW_AT_OFFSET;
        if last {
            flags |= gen::FSW_COMMIT | gen::FSW_CREATE;
        }
        let req = gen::FsWrite {
            path: path.to_string(),
            offset,
            flags,
            data: buf[..want].to_vec(),
            mode: None,
        };
        let body = req.to_bytes().map_err(|e| e.to_string())?;
        c.call(
            addr,
            gen::METHOD_FS_WRITE,
            &body,
            std::time::Duration::from_secs(60),
        )
        .await
        .map_err(|e| format!("{path}: {}", ps4upload_ava1::classify(&e).message))?;
        offset += want as u64;
        if last {
            break;
        }
    }
    let st = c
        .fs_stat(addr, path)
        .await
        .map_err(|e| format!("{path}: {}", ps4upload_ava1::classify(&e).message))?;
    if st.size != len {
        return Err(format!(
            "{path} is {} bytes on the PS4 where {len} were written",
            st.size
        ));
    }
    Ok(len)
}

/// Every file under `folder`, as (path relative to it with `/`, full path), sorted.
pub(crate) fn files_under(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![(folder.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), r)),
                Ok(t) if t.is_file() => out.push((r, e.path())),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Copies the backup folder `folder` (somewhere under `dir`) to the same place under the
/// drive's backups folder. Nothing there is replaced: a copy already there is left as it is.
/// Returns the files written.
pub(crate) async fn copy_to_drive(
    c: &Client,
    addr: &str,
    drive: &str,
    dir: &Path,
    folder: &Path,
) -> Result<u32, String> {
    let Some(to) = drive_path(drive, dir, folder) else {
        return Err(format!("{} is not in the backup folder", folder.display()));
    };
    if c.fs_stat(addr, &format!("{to}/backup.json")).await.is_ok() {
        return Ok(0);
    }
    let mut n = 0;
    let mut made: HashSet<String> = HashSet::new();
    let mut files = files_under(folder);
    // `backup.json` last: a copy cut short is never listed as a backup.
    files.sort_by_key(|(r, _)| r == "backup.json");
    for (rel, local) in files {
        let path = format!("{to}/{rel}");
        let parent = path
            .rsplit_once('/')
            .map_or(to.clone(), |(p, _)| p.to_string());
        if made.insert(parent.clone()) {
            c.fs_mkdir(addr, &parent)
                .await
                .map_err(|e| format!("{parent}: {}", ps4upload_ava1::classify(&e).message))?;
        }
        // One an earlier try, cut short, left there whole (a file gets its name once it is).
        let len = std::fs::metadata(&local).map(|m| m.len()).ok();
        let there = c.fs_stat(addr, &path).await.ok().map(|s| s.size);
        if there.is_none() || there != len {
            put_file(c, addr, &path, &local).await?;
        }
        n += 1;
    }
    Ok(n)
}

/// Copies the folder backup `zip` to the drive's folder `there` when it is not there yet, then
/// keeps the `keep` newest untagged ones there. Whether it was copied now.
pub(crate) async fn zip_to_drive(
    c: &Client,
    addr: &str,
    there: &str,
    zip: &Path,
    keep: u32,
) -> Result<bool, String> {
    let name = zip.file_name().unwrap_or_default().to_string_lossy();
    let to = format!("{there}/{name}");
    if c.fs_stat(addr, &to).await.is_ok() {
        return Ok(false);
    }
    c.fs_mkdir(addr, there)
        .await
        .map_err(|e| ps4upload_ava1::classify(&e).message)?;
    put_file(c, addr, &to, zip).await?;
    let names = crate::walk::list_all(c, addr, there)
        .await
        .map(|l| l.into_iter().filter(|e| !e.is_dir()).map(|e| e.name));
    for old in names.map(|n| past_keep(n, keep, &name)).unwrap_or_default() {
        let args = json!({ "path": format!("{there}/{old}") }).to_string();
        if let Err(e) = c.job_run(addr, gen::JOB_OP_DELETE, args.as_bytes()).await {
            ps4upload_core::clog!(
                Warn,
                "saves",
                "{there}/{old} on the PS4 drive could not be removed: {e}"
            );
        }
    }
    Ok(true)
}

/// [`crate::saves::from_ahead`] for a folder backup's stamp or file name.
fn zip_from_ahead(stamp: &str) -> bool {
    let plain: String = stamp.chars().filter(|c| *c != '-').collect();
    crate::saves::from_ahead(&plain.replacen('_', "-", 1))
}

/// Of a folder's backup files `names`, the untagged ones older than the `keep` newest. `made`,
/// the one just made, counts as the newest whatever the clock said when the others were made.
fn past_keep(names: impl Iterator<Item = String>, keep: u32, made: &str) -> Vec<String> {
    let mut autos: Vec<String> = names
        .filter(|n| n != made && matches!(parse_zip_name(n), Some((_, None))))
        .collect();
    autos.sort_by_cached_key(|n| (zip_from_ahead(n), Reverse(n.clone())));
    autos.split_off((keep.max(1) as usize - 1).min(autos.len()))
}

/// On the drive, keeps the `keep` newest automatic versions of this PS4 in the folder the one of
/// `made` stands for (newest first by name: they start with their date and time), `made` itself
/// always. `mine` says whether a backup of the PS4 `console`, with the id it gives, is this one's: a
/// drive that goes from PS4 to PS4 holds the others' versions too, and they stay.
pub(crate) async fn prune_drive(
    c: &Client,
    addr: &str,
    drive: &str,
    dir: &Path,
    made: &Path,
    keep: u32,
    mine: impl Fn(&str, Option<&str>) -> bool,
) {
    let Some(there) = made.parent().and_then(|t| drive_path(drive, dir, t)) else {
        return;
    };
    let made = made.file_name().unwrap_or_default().to_string_lossy();
    let Ok(list) = crate::walk::list_all(c, addr, &there).await else {
        return;
    };
    let mut autos: Vec<String> = list
        .into_iter()
        .filter(|e| e.is_dir() && e.name.ends_with(crate::saves_auto::AUTO_SUFFIX))
        .map(|e| e.name)
        .filter(|n| *n != made)
        .collect();
    autos.sort_by_cached_key(|n| (crate::saves::from_ahead(n), Reverse(n.clone())));
    let mut kept = 1;
    for old in autos {
        let says = format!("{there}/{old}/backup.json");
        let whole = match c.fs_stat(addr, &says).await {
            Ok(_) => {
                let m = read_console_file(c, addr, &says).await.ok();
                let m = m.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                // Whose it is cannot be told: it stays.
                let Some(m) = m else { continue };
                if !mine(
                    m["console"].as_str().unwrap_or_default(),
                    m["console_id"].as_str(),
                ) {
                    continue;
                }
                true
            }
            // A copy that was cut short: no version, and it goes with the old ones.
            Err(e) if crate::is_missing(&e) => false,
            Err(_) => continue,
        };
        if kept < keep.max(1) {
            kept += u32::from(whole);
            continue;
        }
        let args = json!({ "path": format!("{there}/{old}") }).to_string();
        if let Err(e) = c.job_run(addr, gen::JOB_OP_DELETE, args.as_bytes()).await {
            ps4upload_core::clog!(
                Warn,
                "saves",
                "{there}/{old} on the PS4 drive could not be removed: {e}"
            );
        }
    }
}

// ─── Folders on the PS4 ────────────────────────────────────────────────────────

/// A console folder that may be backed up, made plain (`/data//x/` → `/data/x`), or why not.
pub fn folder_ok(path: &str) -> Result<String, String> {
    let p = path.trim();
    if !p.starts_with('/') || p.split('/').any(|c| c == "..") {
        return Err("choose a folder by its full path on the PS4, such as /data/retroarch".into());
    }
    let p = crate::walk::normalize(p);
    let lower = p.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('/').filter(|c| !c.is_empty()).collect();
    let top = match parts.as_slice() {
        ["data", ..] => 1,
        ["user", "data", ..] => 2,
        ["mnt", d, ..] if drive_ok(&format!("/mnt/{d}")) => 2,
        _ => {
            return Err(
                "only folders under /data, /user/data, a USB drive or extended storage can be \
                 backed up"
                    .into(),
            )
        }
    };
    if parts.len() <= top {
        return Err("choose a folder inside the drive, not the whole drive".into());
    }
    if lower == "/data/ps4upload"
        || lower.starts_with("/data/ps4upload/")
        || lower.starts_with("/user/data/ps4upload")
        || crate::path_policy::in_protected(&p)
    {
        return Err("that is PS4Upload's own folder".into());
    }
    Ok(p)
}

/// `/data/retroarch/saves` → `data_retroarch_saves`: a folder backup's folder name.
pub fn folder_key(path: &str) -> String {
    path.trim_matches('/')
        .chars()
        .map(|c| {
            if c == '/' || c.is_control() || "\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// `20261208-093000` → `2026-12-08_093000`.
pub fn zip_stamp(stamp: &str) -> String {
    let b = stamp.as_bytes();
    if b.len() >= 15 && b[8] == b'-' {
        format!(
            "{}-{}-{}_{}",
            &stamp[..4],
            &stamp[4..6],
            &stamp[6..8],
            &stamp[9..15]
        )
    } else {
        stamp.to_string()
    }
}

/// One folder backup, as listed.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FolderBackup {
    pub file: String,
    /// `YYYY-MM-DD_HHMMSS` (UTC).
    pub stamp: String,
    pub size: u64,
    /// `beforerestore` for the copy kept before a restore.
    pub tag: Option<String>,
}

/// `<stamp>.zip` or `<stamp>_<tag>.zip` → (stamp, tag).
fn parse_zip_name(name: &str) -> Option<(String, Option<String>)> {
    let stem = name.strip_suffix(".zip")?;
    let (stamp, tag) = match stem.split_once('_').and_then(|(d, rest)| {
        rest.split_once('_')
            .map(|(t, tag)| (format!("{d}_{t}"), Some(tag.to_string())))
    }) {
        Some(x) => x,
        None => (stem.to_string(), None),
    };
    (stamp.len() == 17 && stamp.as_bytes()[10] == b'_').then_some((stamp, tag))
}

/// The backups of one folder in `at` (a folder on this computer), newest first; those from a clock
/// that was ahead last.
pub fn folder_backups(at: &Path) -> Vec<FolderBackup> {
    let mut out: Vec<FolderBackup> = std::fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (stamp, tag) = parse_zip_name(&name)?;
            Some(FolderBackup {
                file: name,
                stamp,
                size: e.metadata().map(|m| m.len()).unwrap_or(0),
                tag,
            })
        })
        .collect();
    out.sort_by_cached_key(|b| {
        let ahead = zip_from_ahead(&b.stamp);
        (ahead, Reverse((b.stamp.clone(), b.file.clone())))
    });
    out
}

/// Every file under a console folder, as (path relative to it, size, mtime); `None` past the
/// caps.
pub(crate) async fn console_files(
    c: &Client,
    addr: &str,
    root: &str,
) -> Result<Vec<(String, u64, u64)>, String> {
    let say = |e: ava1::Ava1Error| ps4upload_ava1::classify(&e).message;
    let mut out = Vec::new();
    let mut stack = vec![(root.to_string(), String::new(), 0usize)];
    let mut seen = 0usize;
    while let Some((dir, rel, depth)) = stack.pop() {
        for e in crate::walk::list_all(c, addr, &dir).await.map_err(say)? {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err(format!(
                    "{root} holds more than {MAX_ENTRIES} files and folders: too many to back up \
                     with the saves"
                ));
            }
            let r = if rel.is_empty() {
                e.name.clone()
            } else {
                format!("{rel}/{}", e.name)
            };
            if e.is_dir() {
                // Never a backup that leaves something out without saying so.
                if depth >= MAX_DEPTH {
                    return Err(format!(
                        "{root} has folders more than {MAX_DEPTH} levels deep: too deep to back up \
                         with the saves"
                    ));
                }
                stack.push((crate::walk::join(&dir, &e.name), r, depth + 1));
            } else if matches!(e.kind, gen::ENTRY_FILE | gen::ENTRY_UNKNOWN) {
                // (One the PS4 can't look at fails when it is read, with its name.)
                out.push((r, e.size, e.mtime));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What a folder holds, as a short text: the same when nothing in it changed.
pub fn folder_fingerprint(files: &[(String, u64, u64)]) -> String {
    let lines: Vec<String> = files
        .iter()
        .map(|(p, s, m)| format!("{p}\t{s}\t{m}"))
        .collect();
    crate::saves_auto::fingerprint(&lines)
}

/// Zips the console folder `root` (its `files`) into `zip`, written under a `.part` name and
/// renamed once whole. Returns its bytes.
pub(crate) async fn zip_folder(
    c: &Client,
    addr: &str,
    root: &str,
    files: &[(String, u64, u64)],
    zip: &Path,
) -> Result<u64, String> {
    if let Some(d) = zip.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let part = zip.with_extension("zip.part");
    let out = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let mut z = zip::ZipWriter::new(out);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let made = async {
        for (rel, size, mtime) in files {
            let from = crate::walk::join(root, rel);
            z.start_file(rel.as_str(), opts)
                .map_err(|e| format!("{rel}: {e}"))?;
            let mut at = 0u64;
            loop {
                let r = crate::folder_zip::read_patiently(c, addr, &from, at, 0)
                    .await
                    .map_err(|e| format!("{from}: {}", ps4upload_ava1::classify(&e).message))?;
                z.write_all(&r.data).map_err(|e| format!("{rel}: {e}"))?;
                at += r.data.len() as u64;
                if r.eof != 0 || r.data.is_empty() || at >= *size {
                    break;
                }
            }
            let now = c
                .fs_stat(addr, &from)
                .await
                .map_err(|e| format!("{from}: {}", ps4upload_ava1::classify(&e).message))?;
            if at != *size || (now.size, now.mtime) != (*size, *mtime) {
                return Err(format!("{from} changed while it was copied"));
            }
        }
        let out = z.finish().map_err(|e| e.to_string())?;
        // On the disk before it has its name: older backups are deleted once this one is there.
        tokio::task::spawn_blocking(move || ps4upload_fpkg::durable::sync_all(&out))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("{}: {e}", part.display()))?;
        Ok::<(), String>(())
    }
    .await;
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    Ok(std::fs::metadata(zip).map(|m| m.len()).unwrap_or(0))
}

/// Keeps the `keep` newest untagged zips in `at`, `made` (the one just made) always; tagged ones
/// stay.
pub(crate) fn prune_folder_backups(at: &Path, keep: u32, made: &Path) {
    for old in folder_backups(at)
        .into_iter()
        .filter(|b| b.tag.is_none() && at.join(&b.file) != made)
        .skip(keep.max(1) as usize - 1)
    {
        let _ = std::fs::remove_file(at.join(&old.file));
    }
}

/// Writes a zip's files into the console folder `root`, creating folders as needed. Names that
/// would leave it are refused, and so is a file that is there but not in `kept` (what of the folder
/// was kept first): then nothing is written. Returns the files written.
pub(crate) async fn unzip_to_console(
    c: &Client,
    addr: &str,
    root: &str,
    bytes: Vec<u8>,
    kept: &[(String, u64, u64)],
) -> Result<u32, String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let kept: HashSet<&str> = kept.iter().map(|f| f.0.as_str()).collect();
    // Each file with where it goes, and whether one is there already.
    let mut files = Vec::new();
    for i in 0..archive.len() {
        let f = archive.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        if name.starts_with('/')
            || name.contains('\\')
            || name
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return Err(format!(
                "the backup names a file outside its folder: {name}"
            ));
        }
        let to = crate::walk::join(root, &name);
        let there = match c.fs_stat(addr, &to).await {
            Ok(_) => true,
            Err(e) if crate::is_missing(&e) => false,
            Err(e) => {
                return Err(format!(
                    "{to}: {}: nothing was written",
                    ps4upload_ava1::classify(&e).message
                ))
            }
        };
        // Not in the PS4's list of the folder is not "not there".
        if there && !kept.contains(name.as_str()) {
            return Err(format!(
                "{to} is on the PS4, but it is not in the copy kept of the folder: nothing was \
                 written. Try again"
            ));
        }
        files.push((i, to, there));
    }
    let mut n = 0;
    let mut made: HashSet<String> = HashSet::new();
    for (i, to, there) in files {
        let mut data = Vec::new();
        archive
            .by_index(i)
            .map_err(|e| e.to_string())?
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        let parent = to
            .rsplit_once('/')
            .map_or(root.to_string(), |(p, _)| p.to_string());
        if made.insert(parent.clone()) {
            c.fs_mkdir(addr, &parent)
                .await
                .map_err(|e| format!("{parent}: {}", ps4upload_ava1::classify(&e).message))?;
        }
        // A file there is written over; a new one is made.
        c.fs_write(addr, &to, &data, !there)
            .await
            .map_err(|e| format!("{to}: {}", ps4upload_ava1::classify(&e).message))?;
        n += 1;
    }
    Ok(n)
}

/// A PS4's label for the folders it gets: its id when it is known, else its address.
pub(crate) fn console_label(ps4: Option<&str>, addr: &str) -> String {
    ps4.map(String::from)
        .unwrap_or_else(|| folder_key(&ps4upload_ava1::client::host_of(addr)))
}

#[derive(Deserialize)]
pub struct FolderCheckQuery {
    path: Option<String>,
}

/// `GET /api/ps4/saves/folders/check?path=` → `{ok, path?, error?}`: whether the console folder can
/// be backed up with the saves, its path made plain.
pub async fn folder_check(Query(q): Query<FolderCheckQuery>) -> Response {
    match folder_ok(q.path.as_deref().unwrap_or_default()) {
        Ok(p) => Json(json!({ "ok": true, "path": p })).into_response(),
        Err(e) => Json(json!({ "ok": false, "error": e })).into_response(),
    }
}

#[derive(Deserialize)]
pub struct FolderListQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// `local` (the backup folder on this computer, the default) or `drive` (the PS4 drive).
    from: Option<String>,
}

/// `GET /api/ps4/saves/folders?addr=&from=local|drive` → `{folders:[{path, backups:[{file, stamp,
/// size, tag}]}], console, console_id, console_name?}`: each chosen folder with its backups, newest
/// first, and the PS4 they are of.
pub async fn folder_list(State(st): State<AppState>, Query(q): Query<FolderListQuery>) -> Response {
    let s = st.saves_auto.settings();
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    let label = st.saves_auto.label_of(&st, &addr).await;
    let from = q.from.unwrap_or_else(|| "local".into());
    let mut folders = Vec::new();
    match from.as_str() {
        "local" => {
            let base = st
                .saves_auto
                .dir(st.data_dir.as_deref())
                .join(FOLDERS)
                .join(&label);
            for path in &s.folders {
                folders.push(json!({ "path": path, "backups": folder_backups(&base.join(folder_key(path))) }));
            }
        }
        "drive" => {
            let Some(c) = st.client.clone() else {
                return crate::no_client();
            };
            if !drive_ok(&s.console_drive) {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "no PS4 drive is chosen for the copies",
                );
            }
            for path in &s.folders {
                let at = format!(
                    "{}/{DRIVE_DIR}/{FOLDERS}/{label}/{}",
                    s.console_drive,
                    folder_key(path)
                );
                let mut list: Vec<FolderBackup> = crate::walk::list_all(&c, &addr, &at)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|e| {
                        let (stamp, tag) = parse_zip_name(&e.name)?;
                        Some(FolderBackup {
                            file: e.name,
                            stamp,
                            size: e.size,
                            tag,
                        })
                    })
                    .collect();
                list.sort_by(|a, b| b.stamp.cmp(&a.stamp).then(b.file.cmp(&a.file)));
                folders.push(json!({ "path": path, "backups": list }));
            }
        }
        _ => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "from is local or drive",
            )
        }
    }
    // The label is its id, unless that was never known.
    let id = (label != console_label(None, &addr)).then_some(label);
    let of = json!({ "folders": folders, "console": addr, "console_id": id });
    Json(crate::saves_auto::with_whose(
        &st,
        &of,
        &addr,
        id.as_deref(),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct FolderRestoreBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    from: Option<String>,
    path: Option<String>,
    file: Option<String>,
}

/// `POST /api/ps4/saves/folders/restore {addr, from, path, file}` → `{ok, files, kept}`: the folder
/// backup `file` of the chosen folder `path` written back into it on the PS4. What the folder holds
/// now is zipped first (`kept`, tagged `beforerestore`; null when the folder was gone). Files the
/// backup does not have stay.
pub async fn folder_restore(
    State(st): State<AppState>,
    Json(b): Json<FolderRestoreBody>,
) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let s = st.saves_auto.settings();
    let path = b.path.unwrap_or_default();
    if !s.folders.contains(&path) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "that folder is not one the backups take",
        );
    }
    let file = b.file.unwrap_or_default();
    if parse_zip_name(&file).is_none() || file.contains('/') || file.contains('\\') {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "no such folder backup",
        );
    }
    let label = st.saves_auto.label_of(&st, &addr).await;
    let base = st
        .saves_auto
        .dir(st.data_dir.as_deref())
        .join(FOLDERS)
        .join(&label)
        .join(folder_key(&path));
    let bytes = match b.from.as_deref().unwrap_or("local") {
        "local" => match std::fs::read(base.join(&file)) {
            Ok(x) => x,
            Err(e) => return api_err(StatusCode::NOT_FOUND, "not_found", format!("{file}: {e}")),
        },
        "drive" if drive_ok(&s.console_drive) => {
            let at = format!(
                "{}/{DRIVE_DIR}/{FOLDERS}/{label}/{}/{file}",
                s.console_drive,
                folder_key(&path)
            );
            match read_console_file(&c, &addr, &at).await {
                Ok(x) => x,
                Err(e) => return api_err(StatusCode::BAD_GATEWAY, "unreachable", e),
            }
        }
        _ => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "from is local or drive (with a PS4 drive chosen)",
            )
        }
    };
    // What is there now, kept first.
    let stamp = zip_stamp(&crate::saves::chrono_like_stamp());
    let kept = base.join(format!("{stamp}_{BEFORE_RESTORE}.zip"));
    // A folder that is gone (deleted, or a new drive) holds nothing to keep: it is made again.
    let gone = matches!(c.fs_stat(&addr, &path).await, Err(e) if crate::is_missing(&e));
    let mut now = Vec::new();
    if !gone {
        now = match console_files(&c, &addr, &path).await {
            Ok(f) => f,
            Err(e) => return api_err(StatusCode::BAD_GATEWAY, "unreachable", e),
        };
        if let Err(e) = zip_folder(&c, &addr, &path, &now, &kept).await {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unreachable",
                format!(
                    "what the folder holds now could not be kept first, so nothing was written: {e}"
                ),
            );
        }
    }
    let kept = (!gone).then(|| kept.display().to_string());
    ps4upload_core::clog!(Info, "saves", "folder restore {path} on {addr} from {file}");
    match unzip_to_console(&c, &addr, &path, bytes, &now).await {
        Ok(n) => Json(json!({ "ok": true, "files": n, "kept": kept })).into_response(),
        Err(e) => api_err(
            StatusCode::BAD_GATEWAY,
            "unreachable",
            match kept {
                Some(k) => format!("{e} (what was there before is kept in {k})"),
                None => e,
            },
        ),
    }
}

/// A whole file read from the PS4.
async fn read_console_file(c: &Client, addr: &str, path: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let r = crate::folder_zip::read_patiently(c, addr, path, out.len() as u64, 0)
            .await
            .map_err(|e| format!("{path}: {}", ps4upload_ava1::classify(&e).message))?;
        out.extend_from_slice(&r.data);
        if out.len() as u64 > MAX_DRIVE_ZIP {
            return Err(format!("{path} is too big to restore from the drive"));
        }
        if r.eof != 0 || r.data.is_empty() {
            return Ok(out);
        }
    }
}

// ─── The record of the runs ──────────────────────────────────────────────────

/// Where one save (or one place of it) stands in a run.
pub mod step {
    pub const WAITING: &str = "waiting";
    pub const READING: &str = "reading";
    pub const COPYING: &str = "copying";
    pub const VERIFIED: &str = "verified";
    pub const FAILED: &str = "failed";
    pub const SKIPPED: &str = "skipped";
}

/// One place a backup goes to, for one item.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DestStatus {
    pub step: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub tries: u32,
}

/// One game's saves (or one console folder) in a run.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RunItem {
    /// `<PS4>|<what the pass calls it>`: what Retry names.
    pub id: String,
    pub host: String,
    /// `ps4`, or `folder`.
    pub kind: String,
    pub title_id: String,
    pub user_id: u32,
    pub path: String,
    pub size: u64,
    #[serde(default)]
    pub mtime: u64,
    pub step: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub tries: u32,
    /// By place: `local`, `share`, `drive`.
    #[serde(default)]
    pub dests: BTreeMap<String, DestStatus>,
}

/// One pass, as the progress view shows it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Run {
    pub id: String,
    /// The PS4 it was for.
    pub host: String,
    pub which: String,
    /// `manual`, `interval`, `auto` (it came back on), `closed`, `continue`, `retry`.
    pub trigger: String,
    pub started_at: u64,
    pub updated_at: u64,
    pub ended_at: u64,
    /// `running`, `done`, `stopped`, `cancelled`, `interrupted`.
    pub state: String,
    pub reason_code: Option<String>,
    pub reason: Option<String>,
    pub items: Vec<RunItem>,
    #[serde(default)]
    pub unreached: BTreeMap<String, String>,
}

/// Runs kept.
pub const RUNS_KEPT: usize = 20;

impl Run {
    pub fn item(&mut self, id: &str) -> Option<&mut RunItem> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// How it went, in short.
    pub fn summary(&self) -> Value {
        let mut verified = 0;
        let mut failed = 0;
        let mut skipped = 0;
        let mut left = 0;
        let mut read_failed = 0;
        let mut bytes_total = 0u64;
        let mut bytes_done = 0u64;
        let mut first_error: Option<String> = None;
        let mut places: BTreeMap<String, (u32, u32, u32, u32, Option<String>)> = BTreeMap::new();
        for it in &self.items {
            bytes_total += it.size;
            let outcome = outcome(it);
            match outcome {
                "verified" => {
                    verified += 1;
                    bytes_done += it.size;
                }
                "failed" => failed += 1,
                "skipped" => skipped += 1,
                _ => left += 1,
            }
            if it.step == step::FAILED {
                read_failed += 1;
            }
            if first_error.is_none() {
                first_error = it
                    .error
                    .clone()
                    .or_else(|| it.dests.values().find_map(|d| d.error.clone()));
            }
            for (p, d) in &it.dests {
                let e = places.entry(p.clone()).or_default();
                match d.step.as_str() {
                    step::VERIFIED => e.0 += 1,
                    step::FAILED => {
                        e.1 += 1;
                        if e.4.is_none() {
                            e.4 = d.error.clone();
                        }
                    }
                    step::SKIPPED => e.2 += 1,
                    _ => e.3 += 1,
                }
            }
        }
        let places: serde_json::Map<String, Value> = places
            .into_iter()
            .map(|(p, (v, f, s, l, e))| {
                (
                    p,
                    json!({ "verified": v, "failed": f, "skipped": s, "left": l, "first_error": e }),
                )
            })
            .collect();
        json!({
            "id": self.id,
            "trigger": self.trigger,
            "started_at": self.started_at,
            "ended_at": self.ended_at,
            "state": self.state,
            "reason_code": self.reason_code,
            "reason": self.reason,
            "total": self.items.len(),
            "verified": verified,
            "failed": failed,
            "skipped": skipped,
            "left": left,
            "read_failed": read_failed,
            "bytes_total": bytes_total,
            "bytes_done": bytes_done,
            "first_error": first_error,
            "places": places,
        })
    }
}

/// How one item ended up over all its places: `verified`, `failed`, `skipped` or `left`.
pub fn outcome(it: &RunItem) -> &'static str {
    if it.step == step::FAILED || it.dests.values().any(|d| d.step == step::FAILED) {
        return "failed";
    }
    if it.dests.is_empty() {
        return match it.step.as_str() {
            step::VERIFIED => "verified",
            step::SKIPPED => "skipped",
            _ => "left",
        };
    }
    if it
        .dests
        .values()
        .all(|d| d.step == step::VERIFIED || d.step == step::SKIPPED)
    {
        if it.dests.values().all(|d| d.step == step::SKIPPED) {
            "skipped"
        } else {
            "verified"
        }
    } else {
        "left"
    }
}

/// `GET /api/ps4/saves/auto/runs` → `{run, summary, history:[summary…], now}`: the last run whole
/// and the last runs in short, newest first. With `?brief=1` only `{host, summary, now}` of a run
/// that runs, else of the last one, for a look every few seconds.
pub async fn runs_view(
    State(st): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<RunsQuery>,
) -> Response {
    Json(if q.brief.as_deref() == Some("1") {
        st.saves_auto.last_run_json()
    } else {
        st.saves_auto.runs_json()
    })
    .into_response()
}

#[derive(Deserialize, Default)]
pub struct RunsQuery {
    /// `1`: only the last run, in short.
    #[serde(default)]
    brief: Option<String>,
}

/// `POST /api/ps4/saves/auto/runs/cancel` → `{cancelled}`: the passes running now stop after the
/// game they are on.
pub async fn runs_cancel(State(st): State<AppState>) -> Response {
    Json(json!({ "cancelled": st.saves_auto.cancel_all() })).into_response()
}

#[derive(Deserialize, Default)]
pub struct AgainBody {
    /// The items to do again (Retry); left out: the whole last run's PS4 again (Continue).
    #[serde(default)]
    ids: Option<Vec<String>>,
}

/// `POST /api/ps4/saves/auto/runs/continue {ids?}` → the runs view: a pass for the last run's
/// PS4 again (what is done already is not copied twice), or only for `ids` of it. 409 `busy` while
/// a pass runs for it.
pub async fn runs_again(State(st): State<AppState>, Json(b): Json<AgainBody>) -> Response {
    if st.client.is_none() {
        return crate::no_client();
    }
    let Some(last) = st.saves_auto.last_run() else {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no backup has run yet");
    };
    // The rows say which PS4 they are of: another one's backup may have run since.
    let host = b
        .ids
        .iter()
        .flatten()
        .find_map(|id| id.split_once('|').map(|(host, _)| host.to_string()))
        .unwrap_or(last.host);
    let only = b.ids.map(|ids| {
        ids.into_iter()
            .filter_map(|id| id.split_once('|').map(|(_, rest)| rest.to_string()))
            .collect::<HashSet<String>>()
    });
    let trigger = if only.is_some() { "retry" } else { "continue" };
    let a = st.saves_auto.clone();
    if !a.spawn_pass_with(st.clone(), host, trigger, only) {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "a backup of this PS4's saves is running already",
        );
    }
    Json(st.saves_auto.runs_json()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_keeps_the_newest_zips_and_every_one_kept_before_a_restore() {
        let names = [
            "2026-12-08_093000.zip",
            "2026-12-10_093000.zip",
            "2026-12-07_093000_beforerestore.zip",
            "2026-12-09_093000.zip",
            "photo.zip",
        ];
        let old = past_keep(names.iter().map(|n| n.to_string()), 2, names[1]);
        assert_eq!(old, ["2026-12-08_093000.zip"]);
        assert!(past_keep(names.iter().map(|n| n.to_string()), 5, names[1]).is_empty());
        // Made after the clock was set back: the newest one all the same.
        let old = past_keep(names.iter().map(|n| n.to_string()), 1, names[0]);
        assert_eq!(old, ["2026-12-10_093000.zip", "2026-12-09_093000.zip"]);
        // One from a clock that was years ahead is no reason for a good one to go.
        let ahead = ["2099-01-01_000000.zip", names[0], names[1]];
        let old = past_keep(ahead.iter().map(|n| n.to_string()), 2, names[1]);
        assert_eq!(old, ["2099-01-01_000000.zip"]);
    }

    /// A drive two PS4s take turns with: each keeps its own versions there.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_drive_keeps_the_versions_of_another_ps4() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let there = "/mnt/usb0/ps4upload/save-backups/CUSA00001";
        let at = |name: &str| format!("{there}/{name}-auto/backup.json");
        for (name, id) in [
            ("20261201-000000", "other"),
            ("20261202-000000", "mine"),
            ("20261203-000000", "mine"),
            ("20261204-000000", "other"),
            ("20261205-000000", "mine"),
            ("20991201-000000", "mine"),
        ] {
            let says = json!({ "console": "127.0.0.1", "console_id": id });
            node.put(&at(name), says.to_string().into_bytes());
        }
        // Copies cut short: one among those kept, one older than them.
        for name in ["20261204-120000", "20261130-000000"] {
            node.put(&format!("{there}/{name}-auto/10c8cf6e/A.bin"), vec![1]);
        }
        let dir = Path::new("/b");
        let made = dir.join("CUSA00001/20261205-000000-auto");
        let mine = |_: &str, id: Option<&str>| id == Some("mine");
        prune_drive(&node.client, "127.0.0.1", "/mnt/usb0", dir, &made, 2, mine).await;
        let left = || {
            let mut l: Vec<String> = std::fs::read_dir(node.local_path(there))
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy()[..15].to_string())
                .collect();
            l.sort();
            l
        };
        // (Deleting is a job of the PS4's.)
        for _ in 0..100 {
            if left().len() == 5 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            left(),
            [
                "20261201-000000",
                "20261203-000000",
                "20261204-000000",
                "20261204-120000",
                "20261205-000000"
            ]
        );
    }

    #[test]
    fn only_a_ps4_drive_takes_the_copy() {
        for ok in ["/data", "/mnt/usb0", "/mnt/usb7", "/mnt/ext0", "/mnt/ext1"] {
            assert!(drive_ok(ok), "{ok}");
        }
        for no in [
            "",
            "/",
            "/mnt/usb8",
            "/mnt/usb10",
            "/user",
            "/data/x",
            "/mnt/ext2",
        ] {
            assert!(!drive_ok(no), "{no}");
        }
        assert_eq!(
            drive_path(
                "/mnt/usb0",
                Path::new("/b"),
                Path::new("/b/CUSA00001/20261208-093000-auto")
            )
            .as_deref(),
            Some("/mnt/usb0/ps4upload/save-backups/CUSA00001/20261208-093000-auto")
        );
        assert_eq!(
            drive_path("/data", Path::new("/b"), Path::new("/c/x")),
            None
        );
    }

    #[test]
    fn only_folders_a_homebrew_keeps_its_saves_in_are_taken() {
        assert_eq!(
            folder_ok("/data//retroarch/saves/").unwrap(),
            "/data/retroarch/saves"
        );
        assert_eq!(folder_ok("/mnt/usb0/emu").unwrap(), "/mnt/usb0/emu");
        assert_eq!(folder_ok("/user/data/x").unwrap(), "/user/data/x");
        for no in [
            "",
            "data/x",
            "/data",
            "/mnt/usb0",
            "/user/home/10000000/savedata",
            "/system/x",
            "/data/../etc",
            "/data/ps4upload/ava",
            "/mnt/usb9/x",
        ] {
            assert!(folder_ok(no).is_err(), "{no}");
        }
        assert_eq!(folder_key("/data/retroarch/saves"), "data_retroarch_saves");
        assert_eq!(zip_stamp("20261208-093000"), "2026-12-08_093000");
        assert_eq!(
            parse_zip_name("2026-12-08_093000.zip"),
            Some(("2026-12-08_093000".into(), None))
        );
        assert_eq!(
            parse_zip_name("2026-12-08_093000_beforerestore.zip"),
            Some(("2026-12-08_093000".into(), Some("beforerestore".into())))
        );
        assert_eq!(parse_zip_name("notes.zip"), None);
    }

    #[test]
    fn a_run_says_how_each_item_ended() {
        let mut run = Run {
            id: "r".into(),
            state: "done".into(),
            ..Run::default()
        };
        let mut it = RunItem {
            id: "h|CUSA00001".into(),
            step: step::VERIFIED.into(),
            size: 10,
            ..RunItem::default()
        };
        it.dests.insert(
            "local".into(),
            DestStatus {
                step: step::VERIFIED.into(),
                ..DestStatus::default()
            },
        );
        run.items.push(it.clone());
        it.id = "h|CUSA00002".into();
        it.dests.insert(
            "drive".into(),
            DestStatus {
                step: step::FAILED.into(),
                error: Some("no room".into()),
                ..DestStatus::default()
            },
        );
        run.items.push(it);
        run.items.push(RunItem {
            id: "h|CUSA00003".into(),
            step: step::WAITING.into(),
            ..RunItem::default()
        });
        let s = run.summary();
        assert_eq!(
            (
                s["total"].as_u64(),
                s["verified"].as_u64(),
                s["failed"].as_u64(),
                s["left"].as_u64()
            ),
            (Some(3), Some(1), Some(1), Some(1))
        );
        assert_eq!(s["places"]["drive"]["first_error"], "no room");
        assert_eq!(s["bytes_done"], 10);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_backup_goes_to_the_drive_and_a_folder_comes_back() {
        use ps4upload_ava1::test_node::TestNode;
        let node = TestNode::start().await;
        let local = node.scratch().join("b");
        let folder = local.join("CUSA00001/20261208-093000-auto");
        std::fs::create_dir_all(folder.join("10c8cf6e")).unwrap();
        std::fs::write(folder.join("10c8cf6e/sdimg_SAVE"), vec![5u8; 100_000]).unwrap();
        std::fs::write(folder.join("10c8cf6e/SAVE.bin"), b"key").unwrap();
        std::fs::write(folder.join("backup.json"), b"{}").unwrap();
        let n = copy_to_drive(&node.client, "127.0.0.1", "/mnt/usb0", &local, &folder)
            .await
            .unwrap();
        assert_eq!(n, 3);
        let there = "/mnt/usb0/ps4upload/save-backups/CUSA00001/20261208-093000-auto";
        assert_eq!(
            node.file(&format!("{there}/10c8cf6e/sdimg_SAVE"))
                .map(|f| f.len()),
            Some(100_000)
        );
        assert!(node.file(&format!("{there}/backup.json")).is_some());
        // Again: it is there already, nothing is written twice.
        assert_eq!(
            copy_to_drive(&node.client, "127.0.0.1", "/mnt/usb0", &local, &folder)
                .await
                .unwrap(),
            0
        );

        // A console folder zipped, then put back over a changed copy.
        node.put("/data/emu/saves/a.srm", vec![1u8; 3000]);
        node.put("/data/emu/saves/deep/b.srm", b"bee".to_vec());
        let files = console_files(&node.client, "127.0.0.1", "/data/emu/saves")
            .await
            .unwrap();
        assert_eq!(files.len(), 2, "{files:?}");
        let zip = local.join("Folders/ps4/data_emu_saves/2026-12-08_093000.zip");
        zip_folder(&node.client, "127.0.0.1", "/data/emu/saves", &files, &zip)
            .await
            .unwrap();
        assert_eq!(folder_backups(zip.parent().unwrap()).len(), 1);
        // One the PS4 can't look at is not left out without a word.
        node.put("/data/emu/broken/c.srm", b"sea".to_vec());
        node.damage("/data/emu/broken/c.srm");
        let broken = console_files(&node.client, "127.0.0.1", "/data/emu/broken")
            .await
            .unwrap();
        let none = local.join("broken.zip");
        let e = zip_folder(
            &node.client,
            "127.0.0.1",
            "/data/emu/broken",
            &broken,
            &none,
        )
        .await;
        assert!(e.unwrap_err().contains("c.srm") && !none.exists());
        // A file that was written to since it was listed: no zip of a mix.
        let mut older = files.clone();
        older[0].2 -= 1;
        let mixed = local.join("mixed.zip");
        let e = zip_folder(&node.client, "127.0.0.1", "/data/emu/saves", &older, &mixed).await;
        assert!(e.unwrap_err().contains("changed while it was copied"));
        assert!(!mixed.exists());
        node.put("/data/emu/saves/a.srm", vec![2u8; 10]);
        // One the PS4 did not list, so it is in no copy: neither it nor any other is written over.
        let bytes = std::fs::read(&zip).unwrap();
        let root = "/data/emu/saves";
        node.put("/data/emu/saves/deep/b.srm", b"new".to_vec());
        let e = unzip_to_console(&node.client, "127.0.0.1", root, bytes, &files[..1])
            .await
            .unwrap_err();
        assert!(e.contains("deep/b.srm"), "{e}");
        assert_eq!(node.file("/data/emu/saves/a.srm"), Some(vec![2u8; 10]));
        assert_eq!(
            node.file("/data/emu/saves/deep/b.srm"),
            Some(b"new".to_vec())
        );
        let n = unzip_to_console(
            &node.client,
            "127.0.0.1",
            "/data/emu/saves",
            std::fs::read(&zip).unwrap(),
            &files,
        )
        .await
        .unwrap();
        assert_eq!(n, 2);
        assert_eq!(node.file("/data/emu/saves/a.srm"), Some(vec![1u8; 3000]));
        assert_eq!(
            node.file("/data/emu/saves/deep/b.srm"),
            Some(b"bee".to_vec())
        );
        assert_ne!(folder_fingerprint(&files), folder_fingerprint(&files[..1]));
    }
}
