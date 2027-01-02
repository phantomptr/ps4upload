//! Save data on the PS4: `GET /api/ps4/saves` and `POST /api/ps4/saves/backup`.
//!
//! The PS4 keeps each user's saves under `/user/home/<user id>/savedata/<title id>/` as pairs:
//! `sdimg_<name>` (the encrypted save image) and `<name>.bin` (its key). Checked on a PS4 Pro,
//! FW 9.00. A backup copies a title's files, as they are, to a folder on this computer, read-only
//! on the PS4 (`fs.read` with `FSR_UNSAFE`: the home folders are outside the ones the helper
//! writes to). A copy made this way goes back to the same PS4 and user; it is not decrypted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::folder_zip::waiting;
use crate::{
    api_err, ava1_err, kind_name, missing_addr, need_addr, no_client, save_pairs as pairs, AppState,
};

pub(crate) const HOME: &str = "/user/home";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Save {
    /// The save's name (`Settings` for `sdimg_Settings` + `Settings.bin`).
    pub name: String,
    /// Bytes of the image and its key together.
    pub size: u64,
    /// Both files are there.
    pub complete: bool,
    /// When it last changed (Unix seconds): the newer of its two files. The key can keep the date
    /// the save was first made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TitleSaves {
    pub user: String,
    pub title_id: String,
    pub saves: Vec<Save>,
    pub size: u64,
    /// When the newest of them last changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime: Option<u64>,
}

/// A PS4 user folder: eight hex digits (10c8cf6e).
pub fn is_user_dir(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A save name becomes part of two file names on the computer running the engine. What an upload
/// that was cut off left (`sdimg_X.ava-part`, a part of an image) is no save.
pub(crate) fn save_name_ok(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(crate::cleanup::PART_SUFFIX)
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "/\\:<>|\"?*".contains(c))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| suffix.chars().count() == 1 && "123456789¹²³".contains(suffix))
}

/// Groups a title folder's file names and sizes into saves.
pub fn group_saves(files: &[(String, u64)]) -> Vec<Save> {
    let mut out: Vec<Save> = Vec::new();
    let size_of = |n: &str| files.iter().find(|(f, _)| f == n).map(|(_, s)| *s);
    for (f, s) in files {
        if let Some(name) = f.strip_prefix("sdimg_") {
            if !save_name_ok(name) {
                continue;
            }
            let key = size_of(&format!("{name}.bin"));
            out.push(Save {
                name: name.to_string(),
                size: s + key.unwrap_or(0),
                complete: key.is_some(),
                mtime: None,
            });
        }
    }
    // A key with no image: listed, so a broken save is visible.
    for (f, s) in files {
        if let Some(name) = f.strip_suffix(".bin") {
            if save_name_ok(name) && size_of(&format!("sdimg_{name}")).is_none() {
                out.push(Save {
                    name: name.to_string(),
                    size: *s,
                    complete: false,
                    mtime: None,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The saves in a title's folder, from its files, with when each last changed.
pub(crate) fn saves_in(files: &[gen::FsEntry]) -> Vec<Save> {
    let pairs: Vec<(String, u64)> = files.iter().map(|f| (f.name.clone(), f.size)).collect();
    let mut saves = group_saves(&pairs);
    for s in &mut saves {
        let (image, key) = (format!("sdimg_{}", s.name), format!("{}.bin", s.name));
        s.mtime = files
            .iter()
            .filter(|f| f.name == image || f.name == key)
            .filter_map(|f| f.mtime)
            .max();
    }
    saves
}

/// The newest of several saves' times.
pub(crate) fn newest(saves: &[Save]) -> Option<u64> {
    saves.iter().filter_map(|s| s.mtime).max()
}

pub(crate) async fn list_entries(
    c: &Client,
    addr: &str,
    path: &str,
) -> Result<Vec<gen::FsEntry>, ava1::Ava1Error> {
    let mut out = Vec::new();
    let mut offset = 0u32;
    loop {
        let r = c.fs_list(addr, path, offset, 500).await?;
        offset += r.entries.len() as u32;
        let more = r.more != 0;
        out.extend(r.entries);
        if !more {
            return Ok(out);
        }
    }
}

pub(crate) async fn list_dir(
    c: &Client,
    addr: &str,
    path: &str,
) -> Result<Vec<(String, &'static str, u64)>, ava1::Ava1Error> {
    Ok(list_entries(c, addr, path)
        .await?
        .into_iter()
        .map(|e| (e.name, kind_name(e.kind), e.size))
        .collect())
}

/// The saves on the PS4 (`only`: of one title). Fails when a part of them can't be read: a backup made
/// by this list says that it has everything.
pub(crate) async fn collect(
    c: &Client,
    addr: &str,
    only: Option<&str>,
) -> Result<Vec<TitleSaves>, ava1::Ava1Error> {
    collect_(c, addr, only, false).await
}

/// `shown`: only to look at. A damaged folder is passed over then, so that the others still show.
async fn collect_(
    c: &Client,
    addr: &str,
    only: Option<&str>,
    shown: bool,
) -> Result<Vec<TitleSaves>, ava1::Ava1Error> {
    // What the PS4 can't look at (`unknown`) counts as what its name says: reading it tells.
    let passed = |e: &ava1::Ava1Error, at: &str| {
        let gone = crate::is_missing(e);
        let passed = gone || (shown && matches!(e, ava1::Ava1Error::Refused { .. }));
        if passed && !gone {
            ps4upload_core::clog!(Warn, "saves", "{at} on the PS4 can't be read: {e}");
        }
        passed
    };
    let mut out = Vec::new();
    for (user, kind, _) in list_dir(c, addr, HOME).await? {
        if !matches!(kind, "dir" | "unknown") || !is_user_dir(&user) {
            continue;
        }
        let root = format!("{HOME}/{user}/savedata");
        let titles = match list_dir(c, addr, &root).await {
            Ok(t) => t,
            // A user with no saves. Any other failure is one: their saves would be left out of a
            // backup that says it has everything.
            Err(e) if passed(&e, &root) => continue,
            Err(e) => return Err(e),
        };
        for (tid, kind, _) in titles {
            if !matches!(kind, "dir" | "unknown")
                || !crate::games::title_id_ok(&tid)
                || only.is_some_and(|o| o != tid)
            {
                continue;
            }
            let at = format!("{root}/{tid}");
            let files = match list_entries(c, addr, &at).await {
                Ok(f) => f,
                Err(e) if passed(&e, &at) => continue,
                Err(e) => return Err(e),
            };
            let files: Vec<gen::FsEntry> = files
                .into_iter()
                .filter(|f| matches!(kind_name(f.kind), "file" | "unknown"))
                .collect();
            let saves = saves_in(&files);
            if saves.is_empty() {
                continue;
            }
            out.push(TitleSaves {
                size: saves.iter().map(|s| s.size).sum(),
                mtime: newest(&saves),
                user: user.clone(),
                title_id: tid,
                saves,
            });
        }
    }
    Ok(out)
}

/// Every user's saves on the PS4 (for the console backup).
pub(crate) async fn collect_all(
    c: &Client,
    addr: &str,
) -> Result<Vec<TitleSaves>, ava1::Ava1Error> {
    collect(c, addr, None).await
}

#[derive(Deserialize)]
pub struct SavesQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/saves?addr=` → `{"titles":[{user, title_id, size, mtime?, saves:[{name, size, complete,
/// mtime?}]}]}` (`mtime`: when it last changed, Unix seconds).
pub async fn list(State(st): State<AppState>, Query(q): Query<SavesQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match collect_(&c, &addr, None, true).await {
        Ok(t) => Json(json!({ "titles": t })).into_response(),
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct BackupBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
    /// A folder on this computer; default: `<data folder>/save-backups`.
    dest: Option<String>,
}

/// How [`copy_file`] says that a file never stood still.
const KEEPS_CHANGING: &str = "file_keeps_changing";

/// Why [`copy_file`] made no copy. Only a PS4 that did not answer is `unreachable`: taken for that,
/// a full disk was "the PS4 was off", and nobody was told that no backup is made any more.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CopyFail {
    pub status: StatusCode,
    pub reason: &'static str,
    pub message: String,
}

impl CopyFail {
    /// The PS4's file `from` could not be read.
    fn there(from: &str, e: &ava1::Ava1Error) -> Self {
        let reason = ps4upload_ava1::classify(e).reason;
        let status = if reason == ps4upload_ava1::client::REFUSED {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::BAD_GATEWAY
        };
        CopyFail {
            status,
            reason,
            message: format!("{from}: {e}"),
        }
    }

    /// `path` on this computer could not be written.
    fn here(path: &Path, e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let (status, reason) = match e.kind() {
            K::StorageFull | K::QuotaExceeded => (StatusCode::INSUFFICIENT_STORAGE, "no_room_here"),
            K::PermissionDenied | K::ReadOnlyFilesystem => {
                (StatusCode::INTERNAL_SERVER_ERROR, "read_only_here")
            }
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        };
        CopyFail {
            status,
            reason,
            message: format!("{}: {e}", path.display()),
        }
    }
}

impl From<CopyFail> for String {
    fn from(e: CopyFail) -> String {
        e.message
    }
}

impl From<CopyFail> for Fail {
    fn from(e: CopyFail) -> Fail {
        (e.status, e.reason, e.message)
    }
}

/// How often a file that is written to while it is copied is copied again.
const COPY_TRIES: u32 = 3;
/// How long each question of a copy waits for a PS4 that stopped answering: a network hiccup, not a
/// PS4 that was switched off.
pub(crate) const COPY_WAITS: std::time::Duration = std::time::Duration::from_secs(30);

/// Copies one console file to `to`, a new file here. A half missing from the PS4 leaves no empty
/// file. The copy is of one moment: a file that was written to meanwhile (the game saved) is copied
/// again, and one that keeps changing is an error, never a mix of two versions. An error may leave
/// a part of it behind.
pub(crate) async fn copy_file(
    c: &Client,
    addr: &str,
    from: &str,
    to: &Path,
    incomplete: bool,
    progress: Option<&Progress>,
) -> Result<Option<u64>, CopyFail> {
    let here = |e: std::io::Error| CopyFail::here(to, e);
    let there = |e: ava1::Ava1Error| CopyFail::there(from, &e);
    for again in 1..=COPY_TRIES {
        let stat = || waiting(COPY_WAITS, || c.fs_stat(addr, from));
        let (size, mtime) = match stat().await {
            Ok((s, _)) => (s.size, s.mtime),
            Err(e) if incomplete && crate::is_missing(&e) => return Ok(None),
            Err(e) => return Err(there(e)),
        };
        let mut file = tokio::fs::File::create_new(to).await.map_err(here)?;
        let mut off = 0u64;
        loop {
            let (r, _) = waiting(COPY_WAITS, || {
                c.fs_read_flags(addr, from, off, gen::FS_READ_MAX, gen::FSR_UNSAFE)
            })
            .await
            .map_err(there)?;
            file.write_all(&r.data).await.map_err(here)?;
            off += r.data.len() as u64;
            if let Some(p) = progress {
                p.bytes_done
                    .fetch_add(r.data.len() as u64, Ordering::Relaxed);
            }
            if r.eof != 0 || r.data.is_empty() {
                break;
            }
        }
        // Also after a wait: the end of another file never goes behind the beginning of this one.
        let (now, _) = stat().await.map_err(there)?;
        if off == size && (now.size, now.mtime) == (size, mtime) {
            // On the disk, not only handed to the system: a power cut must not leave a backup
            // that looks whole.
            finish(&mut file).await.map_err(here)?;
            return Ok(Some(off));
        }
        drop(file);
        tokio::fs::remove_file(to).await.map_err(here)?;
        if let Some(p) = progress {
            p.bytes_done.fetch_sub(off, Ordering::Relaxed);
        }
        ps4upload_core::clog!(
            Info,
            "saves",
            "{from} changed while it was copied ({again})"
        );
        if again < COPY_TRIES {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
    Err(CopyFail {
        status: StatusCode::CONFLICT,
        reason: KEEPS_CHANGING,
        message: format!("{from} keeps changing while it is copied; close the game and try again"),
    })
}

/// `POST /api/ps4/saves/backup {addr, title_id, dest?}` → `{ok, title_id, folder, files, bytes}`:
/// every save of that title (each user that has one) into `<dest>/<title>/<date-time>/<user>/`
/// (`dest`: the backup folder of the automatic backups when left out),
/// with `backup.json` describing it. Read-only on the PS4. No copy: 502 `unreachable` only when the
/// PS4 did not answer, 422 `refused` for a file it does not give, 409 `file_keeps_changing`, 507
/// `no_room_here` (this computer's disk is full), 500 `read_only_here` (the folder can't be written).
pub async fn backup(State(st): State<AppState>, Json(b): Json<BackupBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let titles = match collect(&c, &addr, Some(&tid)).await {
        Ok(t) => t,
        Err(e) => return ava1_err(&e),
    };
    if titles.is_empty() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "this title has no saves on the PS4",
        );
    }
    let base = match b.dest.filter(|d| !d.trim().is_empty()) {
        Some(d) => PathBuf::from(d),
        // The backup folder, as the automatic ones go to: where the app lists them from.
        None => st.saves_auto.dir(st.data_dir.as_deref()),
    };
    let stamp = chrono_like_stamp();
    let folder = base.join(&tid).join(&stamp);
    let run = ProgressRun::start(&addr, &tid, &titles);
    let counted =
        backup_titles_counted(&c, &addr, &tid, &titles, &folder, &stamp, Some(&run.0)).await;
    drop(run);
    let (files, bytes) = match counted {
        Ok(v) => v,
        Err((code, reason, msg)) => return api_err(code, reason, msg),
    };
    crate::save_moments::note_later(&st, &addr, &tid, &titles, &folder);
    ps4upload_core::clog!(
        Info,
        "saves",
        "backup {tid}: {files} files, {bytes} bytes to {}",
        folder.display()
    );
    Json(json!({
        "ok": true,
        "title_id": tid,
        "folder": folder.display().to_string(),
        "files": files,
        "bytes": bytes,
    }))
    .into_response()
}

pub(crate) type Fail = (StatusCode, &'static str, String);

/// Copies `titles`' saves into `<folder>/<user>/` and writes `backup.json`.
pub(crate) async fn backup_titles(
    c: &Client,
    addr: &str,
    tid: &str,
    titles: &[TitleSaves],
    folder: &Path,
    stamp: &str,
) -> Result<(u32, u64), Fail> {
    backup_titles_counted(c, addr, tid, titles, folder, stamp, None).await
}

/// How far a backup the Saves screen started has got: `GET /api/ps4/saves/backup/progress`.
#[derive(Debug, Default)]
pub struct Progress {
    pub files_done: AtomicU64,
    pub files_total: AtomicU64,
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
}

fn runs() -> &'static Mutex<HashMap<String, Arc<Progress>>> {
    static RUNS: OnceLock<Mutex<HashMap<String, Arc<Progress>>>> = OnceLock::new();
    RUNS.get_or_init(Default::default)
}

fn run_key(addr: &str, tid: &str) -> String {
    format!("{addr}|{}", tid.to_ascii_uppercase())
}

/// A backup's entry in the progress list while it runs; gone again when dropped.
struct ProgressRun(Arc<Progress>, String);

impl ProgressRun {
    fn start(addr: &str, tid: &str, titles: &[TitleSaves]) -> Self {
        let p = Progress::default();
        let files: u64 = titles
            .iter()
            .flat_map(|t| &t.saves)
            .map(|s| if s.complete { 2 } else { 1 })
            .sum();
        p.files_total.store(files, Ordering::Relaxed);
        p.bytes_total
            .store(titles.iter().map(|t| t.size).sum(), Ordering::Relaxed);
        let p = Arc::new(p);
        let key = run_key(addr, tid);
        if let Ok(mut m) = runs().lock() {
            m.insert(key.clone(), Arc::clone(&p));
        }
        Self(p, key)
    }
}

impl Drop for ProgressRun {
    fn drop(&mut self) {
        if let Ok(mut m) = runs().lock() {
            // Only this run's own entry: a newer backup of the same game keeps its own.
            if m.get(&self.1).is_some_and(|p| Arc::ptr_eq(p, &self.0)) {
                m.remove(&self.1);
            }
        }
    }
}

#[derive(Deserialize)]
pub struct ProgressQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
}

/// `GET /api/ps4/saves/backup/progress?addr=&title_id=` → `{running, files_done, files_total,
/// bytes_done, bytes_total}`: how far a backup of that title, started with `POST
/// /api/ps4/saves/backup`, has got. `running:false` and zeros when none runs.
pub async fn backup_progress(Query(q): Query<ProgressQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let tid = q.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let p = runs()
        .lock()
        .ok()
        .and_then(|m| m.get(&run_key(&addr, &tid)).cloned());
    let n =
        |f: fn(&Progress) -> &AtomicU64| p.as_deref().map_or(0, |p| f(p).load(Ordering::Relaxed));
    Json(json!({
        "running": p.is_some(),
        "files_done": n(|p| &p.files_done),
        "files_total": n(|p| &p.files_total),
        "bytes_done": n(|p| &p.bytes_done),
        "bytes_total": n(|p| &p.bytes_total),
    }))
    .into_response()
}

/// `backup_titles`, counting into `progress` as it goes.
pub(crate) async fn backup_titles_counted(
    c: &Client,
    addr: &str,
    tid: &str,
    titles: &[TitleSaves],
    folder: &Path,
    stamp: &str,
    progress: Option<&Progress>,
) -> Result<(u32, u64), Fail> {
    if titles
        .iter()
        .any(|t| !is_user_dir(&t.user) || t.saves.iter().any(|s| !save_name_ok(&s.name)))
    {
        return Err((
            StatusCode::BAD_GATEWAY,
            "invalid_save",
            "invalid PS4 save name or user".into(),
        ));
    }
    let parent = folder.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent).map_err(|e| backup_io(parent, e))?;
        if !std::fs::symlink_metadata(parent)
            .map_err(|e| backup_io(parent, e))?
            .is_dir()
        {
            return Err(backup_io(
                parent,
                std::io::Error::other("backup parent must be a directory"),
            ));
        }
    }
    // Claim this backup before writing anything. An existing backup or link belongs to someone
    // else, including when two requests choose the same timestamp.
    std::fs::create_dir(folder).map_err(|e| backup_io(folder, e))?;
    let mut unfinished = Unfinished(Some(folder));
    let result = write_backup(c, addr, tid, titles, folder, stamp, progress).await;
    if result.is_ok() {
        unfinished.0 = None;
    }
    result
}

/// A backup's folder while it is written: removed again unless the backup got whole. Also when
/// its task is dropped in the middle of a file (a PS4's backup that was cancelled, a request
/// nobody waits for any more): half a save in a dated folder looks like the newest backup.
struct Unfinished<'a>(Option<&'a Path>);

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if let Some(folder) = self.0 {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

fn backup_io(path: &Path, error: std::io::Error) -> Fail {
    CopyFail::here(path, error).into()
}

async fn write_backup(
    c: &Client,
    addr: &str,
    tid: &str,
    titles: &[TitleSaves],
    folder: &Path,
    stamp: &str,
    progress: Option<&Progress>,
) -> Result<(u32, u64), Fail> {
    let (mut files, mut bytes) = (0u32, 0u64);
    for t in titles {
        let dir = folder.join(&t.user);
        std::fs::create_dir(&dir).map_err(|e| backup_io(&dir, e))?;
        for s in &t.saves {
            for name in [format!("sdimg_{}", s.name), format!("{}.bin", s.name)] {
                let from = format!("{HOME}/{}/savedata/{tid}/{name}", t.user);
                match copy_file(c, addr, &from, &dir.join(&name), !s.complete, progress).await {
                    Ok(Some(n)) => {
                        files += 1;
                        bytes += n;
                        if let Some(p) = progress {
                            p.files_done.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    // Which PS4 it was, whatever its address becomes.
    let id = c.session(addr).await.ok();
    let id = id.map(|s| crate::saves_auto::ps4_id(&s.peer_key()));
    let manifest = json!({
        "title_id": tid,
        "console": addr,
        "console_id": id,
        "created": stamp,
        "titles": titles,
        "note": "PS4 save data as stored on the console (encrypted image + key). It goes back to the same PS4 and user.",
    });
    let path = folder.join("backup.json");
    let mut file = tokio::fs::File::create_new(&path)
        .await
        .map_err(|e| backup_io(&path, e))?;
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(|e| backup_io(&path, e.into()))?;
    file.write_all(&manifest)
        .await
        .map_err(|e| backup_io(&path, e))?;
    finish(&mut file).await.map_err(|e| backup_io(&path, e))?;
    Ok((files, bytes))
}

/// `file` written whole and on the disk ([`on_disk`]). The last write is still under way when
/// `write_all` returns, and that it failed (the disk is full) only the flush says.
pub(crate) async fn finish(file: &mut tokio::fs::File) -> std::io::Result<()> {
    file.flush().await?;
    on_disk(file).await
}

/// `file` flushed to the disk, also where the backup folder is a network share: a Mac says "not
/// supported" there, with every byte written (`durable`).
pub(crate) async fn on_disk(file: &tokio::fs::File) -> std::io::Result<()> {
    match file.sync_all().await {
        Err(e) if ps4upload_fpkg::durable::cannot_flush(&e) => {
            let file = file.try_clone().await?.into_std().await;
            tokio::task::spawn_blocking(move || ps4upload_fpkg::durable::sync_all(&file))
                .await
                .map_err(std::io::Error::other)?
        }
        done => done,
    }
}

#[derive(Deserialize)]
pub struct RestoreBody {
    #[serde(alias = "host", alias = "console")]
    pub(crate) addr: Option<String>,
    pub(crate) title_id: Option<String>,
    /// A backup folder made by `saves/backup` (holding `<user>/sdimg_*` and `<user>/*.bin`).
    pub(crate) folder: Option<String>,
}

/// The game a backup folder holds saves of: `title_id` in its `backup.json`, else the name of the
/// folder it is in (`<title>/<date-time>/`, as backups are laid out). None when neither says.
pub fn backup_title(folder: &Path) -> Option<String> {
    let from_manifest = std::fs::read(folder.join("backup.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|m| m.get("title_id")?.as_str().map(str::to_string))
        .filter(|t| crate::games::title_id_ok(t));
    from_manifest.or_else(|| {
        folder
            .parent()?
            .file_name()?
            .to_str()
            .filter(|t| crate::games::title_id_ok(t))
            .map(str::to_string)
    })
}

/// How the name of a restore's safety backup ends.
const BEFORE_RESTORE: &str = "-before-restore";

/// The backup in the folder that was picked: itself, or the newest one in it when it is a game's
/// folder of a PS4 backup (`saves/<title>/`, with a folder for each date). Only a whole one: its
/// `backup.json` is written last, so a backup that was cut short (a Cancel, the app closed, a power
/// cut) has none, and what it holds is half a save that must never go over a good one. None: no
/// whole backup there.
fn backup_in(folder: PathBuf) -> Option<PathBuf> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|e| e.path())
            .collect()
    };
    let has_users = |dir: &Path| {
        folders(dir).iter().any(|p| {
            p.file_name()
                .is_some_and(|n| is_user_dir(&n.to_string_lossy()))
        })
    };
    let whole = |dir: &Path| {
        std::fs::read(dir.join("backup.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|m| m.is_object())
    };
    if has_users(&folder) {
        return whole(&folder).then_some(folder);
    }
    // Named by their date and time: the last name is the newest, but for one from a clock that was
    // ahead. The copies a restore makes of what it replaces are taken only when they are named
    // themselves.
    folders(&folder)
        .into_iter()
        .filter(|p| !p.to_string_lossy().ends_with(BEFORE_RESTORE) && has_users(p) && whole(p))
        .max_by_key(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            (!from_ahead(&name), p.clone())
        })
}

/// The account ID of each user of a PS4 backup (`users.json` beside its `saves/`), by the name of
/// their folder. `folder` is the backup of one game in it (`saves/<title>/<date-time>/`).
fn backup_accounts(folder: &Path) -> HashMap<String, String> {
    folder
        .ancestors()
        .nth(3)
        .and_then(|root| std::fs::read(root.join("users.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .map(|v| accounts_by_folder(&v))
        .unwrap_or_default()
}

/// The users a PS4 names (`user.list`) that have an account ID, by the name of their folder.
fn accounts_by_folder(list: &serde_json::Value) -> HashMap<String, String> {
    let users = list["users"].as_array().into_iter().flatten();
    users
        .filter_map(|u| {
            // The helper prints the number signed.
            let id = u["user_id"].as_i64()? as u32;
            let account = u["state"]["account_id"].as_str()?.to_ascii_lowercase();
            let known = account.bytes().any(|b| b != b'0');
            known.then(|| (format!("{id:08x}"), account))
        })
        .collect()
}

/// The folder on the PS4 that belongs to `user` of the backup now: the one user there with the same
/// account ID. After a reset the PS4 may number its users anew. None: nobody, or not only one.
fn same_account(
    user: &str,
    then: &HashMap<String, String>,
    now: &HashMap<String, String>,
) -> Option<String> {
    let account = then.get(user)?;
    let mut same = now.iter().filter(|(_, a)| *a == account);
    match (same.next(), same.next()) {
        (Some((folder, _)), None) => Some(folder.clone()),
        _ => None,
    }
}

/// Whose folder on the PS4 the saves of the backup's `user` go to now, among those that have saves
/// of the game (`has_saves`). Never into a folder that is known to be another person's: a PS4 that
/// was reset may give one user the number another had. A backup that does not say its accounts
/// goes back to the same folders.
fn home_now(
    user: &str,
    then: &HashMap<String, String>,
    now: &HashMap<String, String>,
    has_saves: impl Fn(&str) -> bool,
) -> Option<String> {
    let same_folder = || has_saves(user).then(|| user.to_string());
    let owner = now.get(user);
    match then.get(user) {
        // No account then: not into the folder of one who is in this backup under another number.
        None if owner.is_some_and(|a| then.values().any(|t| t == a)) => None,
        None => same_folder(),
        Some(account) if owner == Some(account) => same_folder(),
        Some(_) => match same_account(user, then, now) {
            Some(to) => Some(to).filter(|to| has_saves(to)),
            None if owner.is_none() => same_folder(),
            None => None,
        },
    }
}

/// The save files of one user folder in a backup: `sdimg_<name>` and `<name>.bin`, nothing else.
pub fn restorable_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.strip_prefix("sdimg_").is_some_and(save_name_ok)
                || n.strip_suffix(".bin").is_some_and(save_name_ok)
        })
        .collect();
    out.sort();
    out
}

/// `POST /api/ps4/saves/restore {addr, title_id, folder}` → `{ok, title_id, folder,
/// safety_backup, transfers:[ids], users:[..], skipped:[{user, why}]}` (`folder`: the backup used,
/// the newest whole one when a game's folder was named): puts a backup's saves back over the
/// PS4's own saves of that title (each user folder that already has saves for it; a user of a PS4
/// backup who has another folder since a reset is found by the account ID). First a
/// safety backup of what the PS4 has now. Refused while a game runs (409 `game_running`) and while
/// uploads to this PS4 run or wait (409 `uploads_running`). Follow the uploads in
/// `/api/transfers`: right before each is sent the PS4 is looked at again, and a save that changed
/// since is left alone (`save_changed`; save_pairs.rs).
pub async fn restore(State(st): State<AppState>, Json(b): Json<RestoreBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let Some(folder) = b.folder.map(PathBuf::from).filter(|p| p.is_dir()) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "folder is a backup folder on this computer",
        );
    };
    let Some(folder) = backup_in(folder) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "wrong_title",
            format!("there is no whole save backup of {tid} in this folder"),
        );
    };
    // Another game's saves would go into this game's save folder.
    match backup_title(&folder) {
        Some(t) if t.eq_ignore_ascii_case(&tid) => {}
        Some(t) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "wrong_title",
                format!("this backup holds saves of {t}, not {tid}"),
            )
        }
        None => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "wrong_title",
                format!("this folder is not a save backup of {tid}"),
            )
        }
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    // Behind them the saves would go over what is played until their turn comes.
    if pairs::uploads_on(&st, &addr) {
        return api_err(
            StatusCode::CONFLICT,
            "uploads_running",
            "uploads to this PS4 are running or waiting: restore the saves when they are done (or \
             pause them)",
        );
    }
    // A running game may have its save open: never write under it.
    match c
        .call(
            &addr,
            gen::METHOD_APP_LIFECYCLE,
            br#"{"op":"running"}"#,
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
    {
        Ok(r) => {
            let v: serde_json::Value = serde_json::from_slice(&r).unwrap_or_default();
            if v.get("running") != Some(&serde_json::Value::Bool(false)) {
                return api_err(
                    StatusCode::CONFLICT,
                    "game_running",
                    "close the game on the PS4 first: a running game may have its save open",
                );
            }
        }
        Err(e) => return ava1_err(&e),
    }
    let now = match collect(&c, &addr, Some(&tid)).await {
        Ok(t) => t,
        Err(e) => return ava1_err(&e),
    };
    let mut users = Vec::new();
    let mut skipped = Vec::new();
    let mut plan: Vec<(String, Vec<PathBuf>)> = Vec::new();
    let then = backup_accounts(&folder);
    let accounts = if then.is_empty() {
        HashMap::new()
    } else {
        // Without it nobody knows whose the folders are now, and nothing is written.
        match crate::api::text_call_value(
            &st,
            Some(addr.clone()),
            gen::METHOD_USER_LIST,
            serde_json::json!({}),
        )
        .await
        {
            Ok(v) => accounts_by_folder(&v),
            Err(r) => return *r,
        }
    };
    let has_saves = |user: &str| now.iter().any(|t| t.user == user);
    for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let user = e.file_name().to_string_lossy().to_string();
        if !e.file_type().is_ok_and(|kind| kind.is_dir()) || !is_user_dir(&user) {
            continue;
        }
        let files = restorable_files(&e.path());
        if files.is_empty() {
            continue;
        }
        let to = home_now(&user, &then, &accounts, has_saves);
        let Some(to) = to.filter(|to| !plan.iter().any(|(u, _)| u == to)) else {
            skipped.push(json!({ "user": user, "why": "this user has no saves for the game on the PS4 yet: play it and save once first" }));
            continue;
        };
        plan.push((to, files));
    }
    if plan.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "nothing_to_restore",
            "this backup has no saves for a user who has this game's saves on the PS4",
        );
    }
    // The PS4's saves as they are now, so the restore can be undone.
    let stamp = chrono_like_stamp();
    let safety = st
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("save-backups")
        .join(&tid)
        .join(format!("{stamp}{BEFORE_RESTORE}"));
    if let Err((code, reason, msg)) = backup_titles(&c, &addr, &tid, &now, &safety, &stamp).await {
        return api_err(
            code,
            reason,
            format!("the safety backup failed, nothing was restored: {msg}"),
        );
    }
    crate::save_moments::note_later(&st, &addr, &tid, &now, &safety);
    let internal =
        |e: std::io::Error| api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string());
    // Every file is read first: from here on nothing is waited for, so a request that ends early
    // (the app was closed) never leaves saves on their way with nobody to put them right.
    let mut ready = Vec::new();
    for (user, files) in plan {
        let dest = format!("{HOME}/{user}/savedata/{tid}");
        let kept = safety.join(&user);
        for (name, image, key) in save_pairs(files) {
            let (image_name, key_name) = (format!("sdimg_{name}"), format!("{name}.bin"));
            let half = |f: Option<PathBuf>, n: &str| {
                let old = kept.join(n);
                async move {
                    match f {
                        Some(f) => pairs::half(f, old).await.map(Some),
                        None => Ok(None),
                    }
                }
            };
            let halves = match half(image, &image_name).await {
                Ok(image) => half(key, &key_name).await.map(|key| (image, key)),
                Err(e) => Err(e),
            };
            ready.push(match halves {
                Ok((Some(image), Some(key))) => Ready::Pair(Box::new(pairs::Pair {
                    id: ava1::hex::encode(&ava1::keys::random_bytes::<8>().unwrap_or_default()),
                    addr: addr.clone(),
                    title_id: tid.clone(),
                    user: user.clone(),
                    save: name,
                    dest: dest.clone(),
                    image,
                    key,
                    safety: safety.clone(),
                    at_ms: crate::logs::now_ms(),
                    going_back: false,
                    problem: None,
                })),
                Ok((Some(image), None)) => Ready::Alone(dest.clone(), image_name, image),
                Ok((None, Some(key))) => Ready::Alone(dest.clone(), key_name, key),
                Ok((None, None)) => continue,
                Err(e) => return internal(e),
            });
        }
        users.push(user);
    }
    let mut ids = Vec::new();
    let mut watched = Vec::new();
    let mut failed = None;
    for r in ready {
        let queued = match r {
            // The image first and its key only once the image is there: an image that does not
            // arrive leaves the PS4's own save as it was, both halves.
            Ready::Pair(pair) => {
                pairs::send(&st.transfers, &c, st.data_dir.as_deref(), *pair).map(|sent| {
                    ids.extend([sent.image_id.clone(), sent.key_id.clone()]);
                    watched.push(sent);
                })
            }
            Ready::Alone(dest, name, h) => {
                let guard = pairs::guard_file(&c, &addr, format!("{dest}/{name}"), h.clone());
                st.transfers
                    .add_guarded(Arc::clone(&c), addr.clone(), h.new, dest, None, guard)
                    .map(|id| ids.push(id))
            }
        };
        if let Err(e) = queued {
            failed = Some(e);
            break;
        }
    }
    // Those that were queued before one that could not be are watched all the same.
    if !watched.is_empty() {
        tokio::spawn(pairs::watch(
            Arc::clone(&st.transfers),
            Arc::clone(&c),
            st.data_dir.clone(),
            watched,
        ));
    }
    if let Some(e) = failed {
        return internal(e);
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "restore {tid} from {}: {} uploads",
        folder.display(),
        ids.len()
    );
    Json(json!({
        "ok": true,
        "title_id": tid,
        "folder": folder.display().to_string(),
        "safety_backup": safety.display().to_string(),
        "transfers": ids,
        "users": users,
        "skipped": skipped,
    }))
    .into_response()
}

/// What a restore sends of one save, its files read.
enum Ready {
    Pair(Box<pairs::Pair>),
    /// The backup has only this file of it: the folder on the PS4, the file's name there.
    Alone(String, String, pairs::Half),
}

/// A user folder's save files by save: `(name, image, key)`, in name order.
fn save_pairs(files: Vec<PathBuf>) -> Vec<(String, Option<PathBuf>, Option<PathBuf>)> {
    let mut by_name: std::collections::BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> =
        Default::default();
    for f in files {
        let n = f
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if let Some(name) = n.strip_prefix("sdimg_") {
            by_name.entry(name.to_string()).or_default().0 = Some(f);
        } else if let Some(name) = n.strip_suffix(".bin") {
            by_name.entry(name.to_string()).or_default().1 = Some(f);
        }
    }
    by_name
        .into_iter()
        .map(|(name, (image, key))| (name, image, key))
        .collect()
}

/// A restore from `folder`, a copy made only for it (a friend's save, a USB drive's, another
/// PS4's), did not go through: the copy goes, so that no folder that was never used stays among
/// the save backups looking like one. Unless an upload that has not ended reads from it.
pub(crate) fn drop_unused_copy(transfers: &crate::transfers::Transfers, folder: &Path) {
    use crate::transfers::State as T;
    let queued = transfers.list().iter().any(|t| {
        !matches!(t.state, T::Done | T::Failed | T::Cancelled)
            && Path::new(&t.src).starts_with(folder)
    });
    if !queued {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// A new folder `<title_dir>/<name>` (then `<name>-2`, ...), made here so that it is this
/// caller's alone: two made in the same second never share one.
pub(crate) fn claim_folder(title_dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(title_dir)?;
    let mut folder = title_dir.join(name);
    for k in 2..1000 {
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                folder = title_dir.join(format!("{name}-{k}"));
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many folders of that name"))
}

/// "20261208-093000" in UTC from the system clock (no date crate needed).
pub(crate) fn chrono_like_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    stamp_at(secs)
}

/// Whether something dated `stamp` (a [`chrono_like_stamp`], or a name that begins with one) was
/// made while the computer's clock was ahead: more than a day after now. It says nothing about which
/// backup is the newest, and is the last to be taken for it.
pub(crate) fn from_ahead(stamp: &str) -> bool {
    let tomorrow = crate::logs::now_ms() / 1000 + 86_400;
    *stamp > *stamp_at(tomorrow)
}

/// [`chrono_like_stamp`] for a given time (Unix seconds).
pub(crate) fn stamp_at(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn users() {
        assert!(is_user_dir("10c8cf6e"));
        assert!(!is_user_dir("linux.img"));
        assert!(!is_user_dir("10c8cf6"));
    }

    #[test]
    fn a_user_with_another_folder_is_found_by_the_account_id() {
        let list = |users: &[(i64, &str)]| {
            let users: Vec<_> = users
                .iter()
                .map(|(id, a)| json!({ "user_id": id, "state": { "account_id": a } }))
                .collect();
            accounts_by_folder(&json!({ "users": users }))
        };
        let then = list(&[(0x1000_0000, "AB12"), (0x1000_0001, "0000"), (-2, "cd34")]);
        assert_eq!(then.len(), 2, "no account ID is nobody's");
        assert_eq!(then["fffffffe"], "cd34");
        let now = list(&[(0x1000_0005, "ab12"), (0x1000_0006, "cd34"), (7, "cd34")]);
        let find = |u: &str| same_account(u, &then, &now);
        assert_eq!(find("10000000").as_deref(), Some("10000005"));
        assert_eq!(find("10000001"), None, "had none");
        assert_eq!(find("fffffffe"), None, "two of them: nobody guesses");
    }

    /// A PS4 that does not answer for a moment, at any step of it, costs no backup.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_copy_waits_out_a_hiccup() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let (c, addr) = (node.client.clone(), node.console());
        let want = vec![7; 3 * gen::FS_READ_MAX as usize + 5];
        node.put("/data/save", want.clone());
        for method in [gen::METHOD_FS_STAT, gen::METHOD_FS_READ] {
            let to = node.scratch().join(format!("copy{method}"));
            node.refuse(method, 2, gen::ERR_BUSY);
            let copied = copy_file(&c, &addr, "/data/save", &to, false, None).await;
            assert_eq!(copied, Ok(Some(want.len() as u64)));
            assert!(std::fs::read(&to).unwrap() == want);
        }
        // What waiting does not mend is said at once, and is no PS4 that is away.
        let started = std::time::Instant::now();
        let to = node.scratch().join("none");
        let e = copy_file(&c, &addr, "/data/none", &to, false, None).await;
        assert_eq!(e.unwrap_err().reason, "refused");
        assert!(started.elapsed() < COPY_WAITS / 2);
        let to = node.scratch().join("no-folder").join("copy");
        let e = copy_file(&c, &addr, "/data/save", &to, false, None).await;
        assert_eq!(e.unwrap_err().reason, "internal");
    }

    #[test]
    fn what_this_computer_could_not_write_is_not_the_ps4_that_is_away() {
        use std::io::ErrorKind as K;
        for (kind, reason) in [
            (K::StorageFull, "no_room_here"),
            (K::ReadOnlyFilesystem, "read_only_here"),
            (K::PermissionDenied, "read_only_here"),
            (K::Other, "internal"),
        ] {
            assert_eq!(CopyFail::here(Path::new("x"), kind.into()).reason, reason);
            assert_eq!(backup_io(Path::new("x"), kind.into()).1, reason);
        }
        let away = ava1::Ava1Error::Io(K::TimedOut.into());
        assert_eq!(CopyFail::there("/x", &away).reason, "unreachable");
    }

    /// The disk is full at the last piece of a file: no copy that looks whole.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_last_write_that_failed_is_said() {
        let file = std::fs::File::options().write(true).open("/dev/full");
        let mut file = tokio::fs::File::from_std(file.unwrap());
        file.write_all(b"the last piece").await.unwrap();
        let e = finish(&mut file).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::StorageFull);
    }

    /// The game saves while its save is copied: the copy is one of the two saves, whole.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_save_written_to_while_it_is_copied_is_never_a_mix() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let size = 40 * gen::FS_READ_MAX as usize;
        let save = "/user/home/10000001/savedata/CUSA00001/sdimg_A";
        let (c, addr) = (node.client.clone(), node.console());
        let to = node.scratch().join("copy");
        // Another save of the same size and its own time, in one step.
        let saves_again = |n: u8| {
            node.put("/data/new", vec![n; size]);
            let new = node.local_path("/data/new");
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000 + u64::from(n));
            let f = std::fs::File::options().write(true).open(&new).unwrap();
            f.set_modified(time).unwrap();
            std::fs::rename(new, node.local_path(save)).unwrap();
        };
        node.put(save, Vec::new());

        // Once: copied again. For ever: refused, and nothing called a copy.
        for (times, whole) in [(1, true), (u8::MAX, false)] {
            saves_again(1);
            let _ = std::fs::remove_file(&to);
            let p = Progress::default();
            let copy = copy_file(&c, &addr, save, &to, false, Some(&p));
            tokio::pin!(copy);
            let mut n = 1;
            let copied = loop {
                tokio::select! {
                    done = &mut copy => break done,
                    () = tokio::time::sleep(std::time::Duration::from_millis(1)) => {
                        // (In the middle of a copy, each time.)
                        if n <= times && p.bytes_done.load(Ordering::Relaxed) > 0 {
                            n = n.checked_add(1).unwrap_or(1);
                            saves_again(n);
                        }
                    }
                }
            };
            assert_eq!(copied.is_ok(), whole, "{copied:?}");
            if whole {
                assert_eq!(copied, Ok(Some(size as u64)));
                assert_eq!(p.bytes_done.load(Ordering::Relaxed), size as u64);
                assert!(std::fs::read(&to).unwrap() == vec![2; size]);
            } else {
                assert_eq!(copied.unwrap_err().reason, "file_keeps_changing");
                assert!(!to.exists());
            }
        }
    }

    #[test]
    fn saves_never_go_into_another_persons_folder() {
        let map = |l: &[(&str, &str)]| -> HashMap<String, String> {
            l.iter()
                .map(|(u, a)| (u.to_string(), a.to_string()))
                .collect()
        };
        let all = |_: &str| true;
        let then = map(&[("10000000", "alice"), ("10000001", "bob")]);
        // Numbers handed out anew: Bob has Alice's old one.
        let now = map(&[("10000000", "bob"), ("10000001", "alice")]);
        let home = |u: &str| home_now(u, &then, &now, all);
        assert_eq!(home("10000000").as_deref(), Some("10000001"));
        assert_eq!(home("10000001").as_deref(), Some("10000000"));
        // Alice is not there, or has no saves of the game yet: her old folder is Bob's now.
        let now = map(&[("10000000", "bob")]);
        assert_eq!(home_now("10000000", &then, &now, all), None);
        let now = map(&[("10000000", "bob"), ("10000001", "alice")]);
        assert_eq!(home_now("10000000", &then, &now, |u| u == "10000000"), None);
        // The same number and account, or a user who is not activated yet.
        assert_eq!(
            home_now("10000000", &then, &then, all).as_deref(),
            Some("10000000")
        );
        assert_eq!(
            home_now("10000000", &then, &map(&[]), all).as_deref(),
            Some("10000000")
        );
        // Carol had no account: not into a folder that is Bob's.
        assert_eq!(
            home_now("10000002", &then, &map(&[("10000002", "bob")]), all),
            None
        );
        assert_eq!(
            home_now("10000002", &then, &map(&[("10000002", "carol")]), all).as_deref(),
            Some("10000002")
        );
        // A backup that does not say: as it is.
        assert_eq!(
            home_now("10000000", &map(&[]), &now, all).as_deref(),
            Some("10000000")
        );
    }

    #[test]
    fn the_newest_backup_of_a_game_is_not_what_a_restore_replaced() {
        let game = crate::test_tmp::temp_path(format!("ps4u-backup-in-{}", std::process::id()));
        for d in [
            "20261201-100000",
            "20261202-100000",
            "20261203-100000-before-restore",
        ] {
            std::fs::create_dir_all(game.join(d).join("10000001")).unwrap();
            std::fs::write(game.join(d).join("backup.json"), "{}").unwrap();
        }
        // Later ones that were cut short: before its backup.json, and in the middle of it.
        for d in ["20261204-100000", "20261205-100000"] {
            std::fs::create_dir_all(game.join(d).join("10000001")).unwrap();
        }
        std::fs::write(game.join("20261205-100000/backup.json"), "{\"tit").unwrap();
        let picked = |p: PathBuf| backup_in(p).unwrap().file_name().unwrap().to_owned();
        assert_eq!(picked(game.clone()), "20261202-100000");
        // One made while the clock was years ahead is not the newest, and still a backup.
        let ahead = "20991201-100000";
        std::fs::create_dir_all(game.join(ahead).join("10000001")).unwrap();
        std::fs::write(game.join(ahead).join("backup.json"), "{}").unwrap();
        assert_eq!(picked(game.clone()), "20261202-100000");
        assert_eq!(picked(game.join(ahead)), ahead);
        let kept = "20261203-100000-before-restore";
        assert_eq!(picked(game.join(kept)), kept, "named itself");
        assert_eq!(backup_in(game.join("20261204-100000")), None, "half a one");
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn a_save_is_as_new_as_the_newer_of_its_files() {
        let f = |name: &str, mtime| gen::FsEntry {
            name: name.into(),
            kind: gen::ENTRY_FILE,
            size: 5,
            mtime,
            mode: None,
        };
        // The key keeps the day the save was made; the game writes the image.
        let g = saves_in(&[
            f("sdimg_A", Some(2000)),
            f("A.bin", Some(1000)),
            f("sdimg_B", None),
            f("B.bin", None),
        ]);
        assert_eq!((g[0].mtime, g[1].mtime), (Some(2000), None));
        assert_eq!(newest(&g), Some(2000));
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn groups_image_and_key() {
        let files = vec![
            ("sdimg_Settings".to_string(), 3_145_728),
            ("sdimg_Settings.ava-part".to_string(), 1000),
            ("Settings.bin".to_string(), 96),
            ("sdimg_SAVE0".to_string(), 10),
            ("ORPHAN.bin".to_string(), 96),
            ("other.txt".to_string(), 1),
        ];
        let g = group_saves(&files);
        assert_eq!(
            g,
            vec![
                Save {
                    name: "ORPHAN".into(),
                    size: 96,
                    complete: false,
                    mtime: None
                },
                Save {
                    name: "SAVE0".into(),
                    size: 10,
                    complete: false,
                    mtime: None
                },
                Save {
                    name: "Settings".into(),
                    size: 3_145_824,
                    complete: true,
                    mtime: None
                },
            ]
        );
    }

    #[test]
    fn rejects_unsafe_save_names() {
        for name in [
            "",
            "../other",
            "sub\\key",
            "save:stream",
            "CON",
            "LPT².txt",
            "trim.",
            "SAVE0.ava-part",
        ] {
            assert!(!save_name_ok(name), "{name}");
        }
        assert!(save_name_ok("Save 01 v1.2"));
        assert!(group_saves(&[("sdimg_sub\\key".into(), 9), ("CON.bin".into(), 2)]).is_empty());
    }

    #[test]
    fn stamp_shape() {
        let s = chrono_like_stamp();
        assert_eq!(s.len(), 15);
        assert_eq!(&s[8..9], "-");
        assert!(s.starts_with("20"));
    }
}
