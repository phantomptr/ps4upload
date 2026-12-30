//! Saves on a USB drive in the PS4's own layout, and saves moved from one PS4 to another.
//!
//! The PS4's "Copy to USB Storage Device" (Settings › Application Saved Data Management) writes
//! `/PS4/SAVEDATA/<account id>/<title folder>/` on the drive, where the account id is the user's
//! 64-bit account id in 16 hex digits and each save is a pair: the encrypted image `<name>` and
//! its sealed key `<name>.bin`. On the console the same pair is `sdimg_<name>` + `<name>.bin`
//! under `/user/home/<user id>/savedata/<title id>/` (saves.rs). The sealed key is not tied to one
//! console; the account the save belongs to is written inside it, so a save loads for the same
//! account (moving it to another account needs it resigned, which this does not do). Layout and
//! portability as read in Apollo Save Tool's sources (github.com/bucanero/apollo-ps4: saves.c,
//! exec_cmd.c, sd.c).
//!
//! - `GET /api/ps4/saves/usb?addr=` → `{"drives":[{"usb","titles":[{account, folder, title_id,
//!   size, saves:[{name,size,complete}]}]}]}`.
//! - `POST /api/ps4/saves/usb/import {addr, usb, account, folder, to_user?}` → the restore's
//!   answer: the set is read to the computer as a backup folder (under `save-backups`), then
//!   restored the usual way (`saves/restore`: never while a game runs, a safety backup first, only
//!   into a user that already has saves for the game). The user is the one on this PS4 with that
//!   account, or `to_user` (409 `wrong_user` when that user is known to have another account).
//! - `POST /api/ps4/saves/usb/export {addr, usb, title_id}` → `{ok, folder, transfers, skipped}`:
//!   the game's saves are backed up to the computer, then uploaded to the drive in that layout
//!   (follow them in `/api/transfers`); a user without an account id is skipped.
//! - `POST /api/ps4/saves/copy-to {addr, to, title_id}` → the restore's answer on `to`: backed up
//!   from `addr`, each user matched to the user on `to` with the same account id, restored there.
//! - `POST /api/ps4/saves/convert {addr, user, title_id, to_title}` → the restore's answer: one
//!   user's save of a game put into their save of another version of it (another region, or the
//!   digital edition of a disc). 409 `no_target_save` when the other version has no save of theirs,
//!   or lacks one of the slots.
//!
//! None of this was tried on a PS4 yet.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::saves::{
    backup_titles, chrono_like_stamp, collect, copy_file, is_user_dir, list_dir, restorable_files,
    restore, save_name_ok, RestoreBody, Save, TitleSaves,
};
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

/// Where the PS4's own USB copy puts saves, below a drive.
pub const USB_SAVES: &str = "PS4/SAVEDATA";
/// The USB drives the helper may write to.
pub const USB_DRIVES: [&str; 8] = [
    "/mnt/usb0",
    "/mnt/usb1",
    "/mnt/usb2",
    "/mnt/usb3",
    "/mnt/usb4",
    "/mnt/usb5",
    "/mnt/usb6",
    "/mnt/usb7",
];

/// A drive the request named, when it is one of [`USB_DRIVES`].
pub fn usb_ok(usb: &str) -> Option<&'static str> {
    USB_DRIVES
        .iter()
        .copied()
        .find(|d| *d == usb.trim_end_matches('/'))
}

/// The title id a USB title folder starts with (`CUSA12345`, `CUSA12345_00`...).
pub fn folder_title(folder: &str) -> Option<String> {
    let head = folder.get(..9)?;
    crate::games::title_id_ok(head).then(|| head.to_string())
}

/// One folder name: no separators, not "." or "..", nothing that leaves the folder.
fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// The saves in a USB title folder: each `<name>` that has a `<name>.bin` beside it.
pub fn usb_pairs(files: &[(String, u64)]) -> Vec<Save> {
    let mut out: Vec<Save> = files
        .iter()
        .filter(|(n, _)| !n.ends_with(".bin") && save_name_ok(n))
        .filter_map(|(n, size)| {
            let key = files.iter().find(|(k, _)| *k == format!("{n}.bin"))?;
            Some(Save {
                name: n.clone(),
                size: size + key.1,
                complete: true,
                mtime: None,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UsbSet {
    /// The account id folder (16 hex digits).
    pub account: String,
    /// The title folder as named on the drive.
    pub folder: String,
    pub title_id: String,
    pub size: u64,
    pub saves: Vec<Save>,
}

fn bad(msg: &str) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", msg)
}

pub(crate) fn saves_base(st: &AppState) -> PathBuf {
    st.data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("save-backups")
}

/// The USB drives mounted now, from the helper's volume list: `/mnt/usbN` is always there as a
/// folder, plugged in or not, so listing it tells nothing (seen on a PS4 Pro 9.00).
pub(crate) async fn mounted_usb(c: &ps4upload_ava1::Client, addr: &str) -> Vec<&'static str> {
    let Ok(raw) = c
        .call(
            addr,
            ps4upload_ava1::gen::METHOD_FS_VOLUMES,
            b"{}",
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
    else {
        return Vec::new();
    };
    let v: serde_json::Value = serde_json::from_slice(&raw).unwrap_or_default();
    mounted_from(&v)
}

/// The USB drives in a `fs.volumes` answer.
pub fn mounted_from(v: &serde_json::Value) -> Vec<&'static str> {
    let paths: Vec<&str> = v["volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["path"].as_str())
        .collect();
    USB_DRIVES
        .iter()
        .copied()
        .filter(|d| paths.iter().any(|p| p.trim_end_matches('/') == *d))
        .collect()
}

/// The save sets on one drive.
async fn usb_sets(c: &ps4upload_ava1::Client, addr: &str, usb: &str) -> Vec<UsbSet> {
    let root = format!("{usb}/{USB_SAVES}");
    let Ok(accounts) = list_dir(c, addr, &root).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (account, kind, _) in accounts {
        let account = account.to_lowercase();
        if kind != "dir" || !crate::accounts::id_ok(&account) {
            continue;
        }
        let Ok(folders) = list_dir(c, addr, &format!("{root}/{account}")).await else {
            continue;
        };
        for (folder, kind, _) in folders {
            let Some(tid) = folder_title(&folder).filter(|_| kind == "dir" && plain(&folder))
            else {
                continue;
            };
            let Ok(files) = list_dir(c, addr, &format!("{root}/{account}/{folder}")).await else {
                continue;
            };
            let files: Vec<(String, u64)> = files
                .into_iter()
                .filter(|(_, k, _)| *k == "file")
                .map(|(n, _, s)| (n, s))
                .collect();
            let saves = usb_pairs(&files);
            if saves.is_empty() {
                continue;
            }
            out.push(UsbSet {
                size: saves.iter().map(|s| s.size).sum(),
                account: account.clone(),
                folder,
                title_id: tid,
                saves,
            });
        }
    }
    out
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/saves/usb?addr=`
pub async fn list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let mut drives = Vec::new();
    for usb in mounted_usb(&c, &addr).await {
        let titles = usb_sets(&c, &addr, usb).await;
        drives.push(json!({ "usb": usb, "titles": titles }));
    }
    Json(json!({ "drives": drives })).into_response()
}

/// The PS4's users as (folder, account id), from the helper's user list.
pub(crate) async fn users_of(
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<Vec<(String, Option<String>)>, Box<Response>> {
    let raw = c
        .call(
            addr,
            ps4upload_ava1::gen::METHOD_USER_LIST,
            b"{}",
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
        .map_err(|e| Box::new(ava1_err(&e)))?;
    let v: serde_json::Value = serde_json::from_slice(&raw).unwrap_or_default();
    Ok(users_from(&v))
}

/// (folder, account id) of each user in the helper's `user.list` answer.
pub fn users_from(v: &serde_json::Value) -> Vec<(String, Option<String>)> {
    v["users"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let id = u["user_id"].as_i64()?;
            let acct = u["state"]["account_id"]
                .as_str()
                .map(str::to_lowercase)
                .filter(|a| crate::accounts::id_ok(a));
            Some((format!("{:08x}", id as u32), acct))
        })
        .collect()
}

/// Whether the user `folder` is known to have another account than `account`.
fn belongs_to_another(users: &[(String, Option<String>)], folder: &str, account: &str) -> bool {
    users
        .iter()
        .any(|(u, a)| u == folder && a.as_deref().is_some_and(|a| a != account))
}

/// Writes `backup.json` the way saves/backup does, so the folder restores like any backup.
fn write_manifest(
    folder: &Path,
    tid: &str,
    addr: &str,
    stamp: &str,
    note: &str,
) -> std::io::Result<()> {
    let manifest = json!({ "title_id": tid, "console": addr, "created": stamp, "note": note });
    ps4upload_fpkg::durable::write(
        folder.join("backup.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )
}

/// The `backup.json` of saves copied from the PS4 `from` for the PS4 `to`, whose user folders
/// the copy now has: `console` is the PS4 it restores to, as for every backup.
pub(crate) fn copied_manifest(
    folder: &Path,
    tid: &str,
    to: &str,
    from: &str,
    stamp: &str,
) -> std::io::Result<()> {
    let manifest = json!({
        "title_id": tid,
        "console": to,
        "copied_from": from,
        "created": stamp,
        "note": "Saves copied from another PS4, under this PS4's users.",
    });
    crate::settings_store::write_atomic(
        &folder.join("backup.json"),
        &serde_json::to_vec_pretty(&manifest)?,
    )
}

#[derive(Deserialize)]
pub struct ImportBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    usb: Option<String>,
    account: Option<String>,
    folder: Option<String>,
    /// The user on this PS4 to put the saves in; default: the user with that account id.
    to_user: Option<String>,
}

/// `POST /api/ps4/saves/usb/import`
pub async fn import(State(st): State<AppState>, Json(b): Json<ImportBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(usb) = b.usb.as_deref().and_then(usb_ok) else {
        return bad("usb is one of /mnt/usb0 to /mnt/usb7");
    };
    let account = b.account.unwrap_or_default().to_lowercase();
    let folder_name = b.folder.unwrap_or_default();
    let Some(tid) = folder_title(&folder_name).filter(|_| plain(&folder_name)) else {
        return bad("folder is a title folder on the drive (CUSA12345...)");
    };
    if !crate::accounts::id_ok(&account) {
        return bad("account is the 16-digit account id folder on the drive");
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let to_user =
        match b.to_user.filter(|u| !u.is_empty()) {
            Some(u) if is_user_dir(&u) => {
                // A save only loads for the account inside it: put over another user's, it does
                // not load and theirs is gone. (A user whose account is not known is let through:
                // that is what `to_user` is for.)
                let of_another = users_of(&c, &addr)
                    .await
                    .is_ok_and(|users| belongs_to_another(&users, &u, &account));
                if of_another {
                    return api_err(
                    StatusCode::CONFLICT,
                    "wrong_user",
                    "these saves belong to another account than that user's: nothing was restored",
                );
                }
                u
            }
            Some(_) => return bad("to_user is a PS4 user folder (8 hex digits)"),
            None => match users_of(&c, &addr).await {
                Ok(users) => match users
                    .into_iter()
                    .find(|(_, a)| a.as_deref() == Some(account.as_str()))
                {
                    Some((u, _)) => u,
                    None => return api_err(
                        StatusCode::CONFLICT,
                        "no_matching_user",
                        "no user on this PS4 has that account: pick the user to put the saves in",
                    ),
                },
                Err(r) => return *r,
            },
        };
    let sets = usb_sets(&c, &addr, usb).await;
    let Some(set) = sets
        .into_iter()
        .find(|s| s.account == account && s.folder == folder_name)
    else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no such save set on that drive",
        );
    };
    let stamp = chrono_like_stamp();
    // Its own folder: a second set read in the same second (another account's saves of the same
    // game) once went into the first one's, and when a name met, removed it under its restore.
    let made =
        crate::saves::claim_folder(&saves_base(&st).join(&tid), &format!("{stamp}-from-usb"))
            .and_then(|folder| {
                let dir = folder.join(&to_user);
                std::fs::create_dir(&dir).map(|()| (folder, dir))
            });
    let (folder, dir) = match made {
        Ok(x) => x,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    };
    // On the drive the image has no sdimg_ prefix; in a backup folder (and on the console) it does.
    for s in &set.saves {
        for (from_name, to_name) in [
            (s.name.clone(), format!("sdimg_{}", s.name)),
            (format!("{}.bin", s.name), format!("{}.bin", s.name)),
        ] {
            let from = format!("{usb}/{USB_SAVES}/{account}/{folder_name}/{from_name}");
            if let Err(e) = copy_file(&c, &addr, &from, &dir.join(&to_name), false, None).await {
                let _ = std::fs::remove_dir_all(&folder);
                if crate::saves::keeps_changing(&e) {
                    return api_err(StatusCode::CONFLICT, "file_keeps_changing", e);
                }
                return api_err(StatusCode::BAD_GATEWAY, "unreachable", e);
            }
        }
    }
    if let Err(e) = write_manifest(
        &folder,
        &tid,
        &addr,
        &stamp,
        "Read from a USB drive's PS4/SAVEDATA.",
    ) {
        let _ = std::fs::remove_dir_all(&folder);
        return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string());
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "usb import {tid} {account} -> {to_user} from {usb}"
    );
    restore_copy(st, addr, tid, folder).await
}

/// Restores `folder`, a copy made only for this restore. When nothing is restored (a game runs,
/// the PS4 went away), the copy does not stay among the save backups: it looked like a backup of
/// this PS4's own saves, one more for each try.
async fn restore_copy(st: AppState, addr: String, tid: String, folder: PathBuf) -> Response {
    let transfers = st.transfers.clone();
    let r = restore(
        State(st),
        Json(RestoreBody {
            addr: Some(addr),
            title_id: Some(tid),
            folder: Some(folder.display().to_string()),
        }),
    )
    .await;
    if !r.status().is_success() {
        crate::saves::drop_unused_copy(&transfers, &folder);
    }
    r
}

#[derive(Deserialize)]
pub struct ExportBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    usb: Option<String>,
    title_id: Option<String>,
}

/// Makes each folder below `base` on the PS4, one by one (one that is there already is fine).
pub(crate) async fn mkdirs(c: &ps4upload_ava1::Client, addr: &str, base: &str, rel: &[&str]) {
    let mut p = base.to_string();
    for part in rel {
        p = format!("{p}/{part}");
        let _ = c.fs_mkdir(addr, &p).await;
    }
}

/// `POST /api/ps4/saves/usb/export`
pub async fn export(State(st): State<AppState>, Json(b): Json<ExportBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(usb) = b.usb.as_deref().and_then(usb_ok) else {
        return bad("usb is one of /mnt/usb0 to /mnt/usb7");
    };
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return bad("title_id is like CUSA12345");
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    if !mounted_usb(&c, &addr).await.contains(&usb) {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no USB drive there");
    }
    let users = match users_of(&c, &addr).await {
        Ok(u) => u,
        Err(r) => return *r,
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
    let stamp = chrono_like_stamp();
    let folder = saves_base(&st).join(&tid).join(format!("{stamp}-to-usb"));
    if let Err((code, reason, msg)) = backup_titles(&c, &addr, &tid, &titles, &folder, &stamp).await
    {
        return api_err(code, reason, msg);
    }
    let mut ids = Vec::new();
    let mut skipped = Vec::new();
    let mut outs = Vec::new();
    for t in &titles {
        let Some(account) = users
            .iter()
            .find(|(u, _)| *u == t.user)
            .and_then(|(_, a)| a.clone())
        else {
            skipped.push(
                json!({ "user": t.user, "why": "this user has no account id (not activated)" }),
            );
            continue;
        };
        // On the drive the image is named without its sdimg_ prefix: a copy under that name.
        let out = folder.join(format!("{}-usb", t.user));
        // All of them or none: a save's image without its key on the drive is no save, and the
        // answer said the export went through.
        let copied = std::fs::create_dir_all(&out).and_then(|()| {
            for f in restorable_files(&folder.join(&t.user)) {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let usb_name = name.strip_prefix("sdimg_").unwrap_or(&name).to_string();
                std::fs::copy(&f, out.join(&usb_name))?;
            }
            Ok(())
        });
        if let Err(e) = copied {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{}: {e}", out.display()),
            );
        }
        outs.push((account, out));
    }
    // Nothing goes to the drive before every user's copy is ready.
    for (account, out) in outs {
        mkdirs(&c, &addr, usb, &["PS4", "SAVEDATA", &account, &tid]).await;
        let dest = format!("{usb}/{USB_SAVES}/{account}/{tid}");
        for f in std::fs::read_dir(&out).into_iter().flatten().flatten() {
            match st
                .transfers
                .add(Arc::clone(&c), addr.clone(), f.path(), dest.clone())
            {
                Ok(id) => ids.push(id),
                Err(e) => {
                    return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
                }
            }
        }
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "usb export {tid} to {usb}: {} uploads",
        ids.len()
    );
    Json(json!({
        "ok": true,
        "folder": folder.display().to_string(),
        "transfers": ids,
        "skipped": skipped,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct CopyBody {
    #[serde(alias = "host", alias = "console", alias = "from")]
    addr: Option<String>,
    to: Option<String>,
    title_id: Option<String>,
}

/// Each user folder of `from` paired with the folder on `to` that has the same account id.
pub fn match_users(
    from: &[(String, Option<String>)],
    to: &[(String, Option<String>)],
) -> Vec<(String, Option<String>)> {
    from.iter()
        .map(|(u, acct)| {
            let other = acct.as_ref().and_then(|a| {
                to.iter()
                    .find(|(_, b)| b.as_deref() == Some(a.as_str()))
                    .map(|(v, _)| v.clone())
            });
            (u.clone(), other)
        })
        .collect()
}

/// `POST /api/ps4/saves/copy-to`
pub async fn copy_to(State(st): State<AppState>, Json(b): Json<CopyBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(to) = crate::given_addr(b.to) else {
        return bad("to is the other PS4's address");
    };
    if to == addr {
        return bad("to is another PS4");
    }
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return bad("title_id is like CUSA12345");
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let from_users = match users_of(&c, &addr).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let to_users = match users_of(&c, &to).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let pairs = match_users(&from_users, &to_users);
    let titles: Vec<TitleSaves> = match collect(&c, &addr, Some(&tid)).await {
        Ok(t) => t,
        Err(e) => return ava1_err(&e),
    };
    if titles.is_empty() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "this title has no saves on that PS4",
        );
    }
    let stamp = chrono_like_stamp();
    let folder = saves_base(&st).join(&tid).join(format!(
        "{stamp}-from-{}",
        crate::accounts::addr_dir_name(&addr)
    ));
    if let Err((code, reason, msg)) = backup_titles(&c, &addr, &tid, &titles, &folder, &stamp).await
    {
        return api_err(code, reason, msg);
    }
    // Each user's folder takes the name of the matching user on the other PS4 (through a
    // ".tmp" name, so two renames never meet); one without a match is left out.
    let mut matched = 0;
    for (from_user, other) in &pairs {
        let src = folder.join(from_user);
        if !src.is_dir() {
            continue;
        }
        match other {
            Some(o) => {
                if std::fs::rename(&src, folder.join(format!("{o}.tmp"))).is_ok() {
                    matched += 1;
                } else {
                    // (Two users with one account.) Left under its own name, it would go to
                    // whoever has that user number on the other PS4.
                    let _ = std::fs::remove_dir_all(&src);
                }
            }
            None => {
                let _ = std::fs::remove_dir_all(&src);
            }
        }
    }
    for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(u) = name.strip_suffix(".tmp") {
            let _ = std::fs::rename(e.path(), folder.join(u));
        }
    }
    if matched == 0 {
        // Nothing in it goes anywhere: not left as a backup with no saves.
        let _ = std::fs::remove_dir_all(&folder);
        return api_err(
            StatusCode::CONFLICT,
            "no_matching_user",
            "no user on the other PS4 has the same account as a user with these saves",
        );
    }
    // The folder now holds the other PS4's user folders: its `backup.json` says so, as every
    // copy made for a restore does, instead of naming the PS4 the saves were read from and that
    // PS4's users.
    if let Err(e) = copied_manifest(&folder, &tid, &to, &addr, &stamp) {
        let _ = std::fs::remove_dir_all(&folder);
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", folder.display()),
        );
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "copy {tid} from {addr} to {to}: {matched} user(s)"
    );
    restore_copy(st, to, tid, folder).await
}

#[derive(Deserialize)]
pub struct ConvertBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The user's folder (eight hex digits), as the list gives it.
    user: Option<String>,
    title_id: Option<String>,
    to_title: Option<String>,
}

/// The saves of `from` that go into `to`: the whole ones, without the PS4's own backup copies.
/// Err: the slots `to` does not have yet.
fn convertible(from: &TitleSaves, to: &TitleSaves) -> Result<Vec<Save>, Vec<String>> {
    let own = |s: &&Save| s.complete && !s.name.starts_with("sce_bu_");
    let (whole, missing): (Vec<Save>, Vec<Save>) = from
        .saves
        .iter()
        .filter(own)
        .cloned()
        .partition(|s| to.saves.iter().any(|t| t.complete && t.name == s.name));
    if missing.is_empty() {
        Ok(whole)
    } else {
        Err(missing.into_iter().map(|s| s.name).collect())
    }
}

/// `POST /api/ps4/saves/convert`
pub async fn convert(State(st): State<AppState>, Json(b): Json<ConvertBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let (user, from, to) = (
        b.user.unwrap_or_default(),
        b.title_id.unwrap_or_default(),
        b.to_title.unwrap_or_default(),
    );
    if !is_user_dir(&user) {
        return bad("user is a user folder from the list of saves");
    }
    if !crate::games::title_id_ok(&from) || !crate::games::title_id_ok(&to) {
        return bad("title_id and to_title are like CUSA12345");
    }
    if from == to {
        return bad("to_title is another version of the game");
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let mut titles = Vec::new();
    for tid in [&from, &to] {
        match collect(&c, &addr, Some(tid)).await {
            Ok(t) => titles.push(t.into_iter().find(|t| t.user == user)),
            Err(e) => return ava1_err(&e),
        }
    }
    let (target, source) = (titles.pop().flatten(), titles.pop().flatten());
    let Some(mut source) = source else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("this user has no save of {from}"),
        );
    };
    let Some(target) = target else {
        return api_err(
            StatusCode::CONFLICT,
            "no_target_save",
            format!("this user has no save of {to} yet: start it once and save"),
        );
    };
    source.saves = match convertible(&source, &target) {
        Ok(s) if s.is_empty() => {
            return api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("this user has no whole save of {from}"),
            )
        }
        Ok(s) => s,
        Err(slots) => {
            return api_err(
                StatusCode::CONFLICT,
                "no_target_save",
                format!(
                    "{to} has no save slot {} yet: save in it first",
                    slots.join(", ")
                ),
            )
        }
    };
    let stamp = chrono_like_stamp();
    let folder = saves_base(&st)
        .join(&to)
        .join(format!("{stamp}-from-{from}"));
    if let Err((code, reason, msg)) =
        backup_titles(&c, &addr, &from, &[source], &folder, &stamp).await
    {
        return api_err(code, reason, msg);
    }
    // It restores into the other version, and says where it came from.
    let manifest = json!({
        "title_id": to,
        "console": addr,
        "copied_from_title": from,
        "created": stamp,
        "note": "A save copied from another version of the game.",
    });
    let written = serde_json::to_vec_pretty(&manifest)
        .map_err(std::io::Error::from)
        .and_then(|m| crate::settings_store::write_atomic(&folder.join("backup.json"), &m));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&folder);
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", folder.display()),
        );
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "copy {user}'s save of {from} into {to} on {addr}"
    );
    restore_copy(st, addr, to, folder).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_goes_only_into_slots_the_other_version_has() {
        let title = |tid: &str, saves: &[(&str, bool)]| TitleSaves {
            user: "10000001".into(),
            title_id: tid.into(),
            size: 0,
            mtime: None,
            saves: saves
                .iter()
                .map(|(n, whole)| Save {
                    name: n.to_string(),
                    size: 1,
                    complete: *whole,
                    mtime: None,
                })
                .collect(),
        };
        let names = |r: Result<Vec<Save>, Vec<String>>| {
            r.map(|v| v.into_iter().map(|s| s.name).collect::<Vec<_>>())
        };
        let disc = title(
            "CUSA00001",
            &[("S0", true), ("sce_bu_S0", false), ("half", false)],
        );
        // Only whole saves go, never the PS4's own backup copy.
        assert_eq!(
            names(convertible(
                &disc,
                &title("CUSA00002", &[("S0", true), ("S1", true)])
            )),
            Ok(vec!["S0".to_string()])
        );
        // A slot the other version has not got, or only half of, is named.
        for to in [&[("S1", true)][..], &[("S0", false)][..]] {
            assert_eq!(
                names(convertible(&disc, &title("CUSA00002", to))),
                Err(vec!["S0".to_string()])
            );
        }
    }

    /// Saves copied to another PS4 sit under that PS4's users, and the folder says so: restored
    /// later, it goes to the PS4 whose users it names.
    #[test]
    fn a_copy_for_another_ps4_names_that_ps4() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-copied-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // What the backup of the first PS4 wrote.
        std::fs::write(
            dir.join("backup.json"),
            br#"{"title_id":"CUSA00001","console":"192.168.1.5","titles":[{"user":"10000001"}]}"#,
        )
        .unwrap();
        copied_manifest(
            &dir,
            "CUSA00001",
            "192.168.1.9",
            "192.168.1.5",
            "20261210-101500",
        )
        .unwrap();
        let m: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("backup.json")).unwrap()).unwrap();
        assert_eq!(m["console"], "192.168.1.9");
        assert_eq!(m["copied_from"], "192.168.1.5");
        assert!(
            m.get("titles").is_none(),
            "the first PS4's users are still named: {m}"
        );
        assert_eq!(
            crate::saves::backup_title(&dir).as_deref(),
            Some("CUSA00001")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_helpers_usb_drives() {
        assert_eq!(usb_ok("/mnt/usb0/"), Some("/mnt/usb0"));
        assert_eq!(usb_ok("/mnt/usb9"), None);
        assert_eq!(usb_ok("/data"), None);
    }

    #[test]
    fn only_mounted_drives_count() {
        let v = serde_json::json!({"ok":true,"volumes":[
            {"path":"/user"},{"path":"/data"},{"path":"/mnt/usb0","total":4009132032u64}
        ]});
        assert_eq!(mounted_from(&v), vec!["/mnt/usb0"]);
        assert!(mounted_from(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn a_usb_title_folder_starts_with_its_title_id() {
        assert_eq!(folder_title("CUSA12345").as_deref(), Some("CUSA12345"));
        assert_eq!(folder_title("CUSA12345_00").as_deref(), Some("CUSA12345"));
        assert_eq!(folder_title("APOLLO"), None);
    }

    #[test]
    fn a_usb_save_is_a_name_and_its_key() {
        let files = vec![
            ("SAVEDATA00".to_string(), 1000),
            ("SAVEDATA00.bin".to_string(), 96),
            ("lonely".to_string(), 5),
        ];
        assert_eq!(
            usb_pairs(&files),
            vec![Save {
                name: "SAVEDATA00".into(),
                size: 1096,
                complete: true,
                mtime: None
            }]
        );
    }

    #[test]
    fn users_are_read_from_the_helpers_list() {
        let v = serde_json::json!({"users":[
            {"slot":1,"user_id":268435457,"state":{"account_id":"1234567890ABCDEF"}},
            {"slot":2,"user_id":268435458,"state":{"account_id":"0000000000000000"}}
        ]});
        assert_eq!(
            users_from(&v),
            vec![
                ("10000001".to_string(), Some("1234567890abcdef".to_string())),
                ("10000002".to_string(), None)
            ]
        );
    }

    #[test]
    fn users_are_matched_by_account() {
        let from = vec![
            ("10000001".to_string(), Some("aa".to_string())),
            ("10000002".to_string(), None),
        ];
        let to = vec![("1000000a".to_string(), Some("aa".to_string()))];
        assert_eq!(
            match_users(&from, &to),
            vec![
                ("10000001".to_string(), Some("1000000a".to_string())),
                ("10000002".to_string(), None)
            ]
        );
    }

    #[test]
    fn a_save_set_is_only_put_in_a_user_of_its_account() {
        let users = [
            ("10000001".to_string(), Some("1234567890abcdef".to_string())),
            ("10000002".to_string(), None),
        ];
        assert!(!belongs_to_another(&users, "10000001", "1234567890abcdef"));
        assert!(belongs_to_another(&users, "10000001", "fedcba0987654321"));
        // Not known: the person picked the user.
        assert!(!belongs_to_another(&users, "10000002", "fedcba0987654321"));
        assert!(!belongs_to_another(&users, "10000003", "fedcba0987654321"));
    }

    /// A set read from a drive for a restore that then restores nothing (here: the user has no
    /// save of the game yet; as often, a game is open) leaves no folder among the save backups,
    /// and one that goes through has a folder of its own.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_usb_import_that_restores_nothing_leaves_no_backup_folder() {
        use ps4upload_ava1::test_node::TestNode;
        let node = TestNode::start().await;
        let set = "/mnt/usb0/PS4/SAVEDATA/1234567890abcdef/CUSA00001";
        node.put(&format!("{set}/SAVE0"), vec![1; 2000]);
        node.put(&format!("{set}/SAVE0.bin"), vec![2; 96]);
        node.put("/user/home/10000001/friends.dat", vec![0]);
        let mut st = crate::tests::state(Some(node.client.clone()));
        let data = node.scratch().join("data");
        st.data_dir = Some(data.clone());
        let import = || {
            let b = json!({"addr": "127.0.0.1", "usb": "/mnt/usb0", "account": "1234567890ABCDEF",
                "folder": "CUSA00001", "to_user": "10000001"});
            import(State(st.clone()), Json(serde_json::from_value(b).unwrap()))
        };
        let folders = || -> Vec<String> {
            std::fs::read_dir(data.join("save-backups/CUSA00001"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(import().await.status(), StatusCode::BAD_REQUEST);
        assert!(folders().is_empty(), "{:?}", folders());
        // With a save to replace, twice at once: each has its own folder.
        let own = "/user/home/10000001/savedata/CUSA00001";
        node.put(&format!("{own}/sdimg_SAVE0"), vec![8; 500]);
        node.put(&format!("{own}/SAVE0.bin"), vec![9; 96]);
        let (a, b) = tokio::join!(import(), import());
        // The second safety backup of the same second may be refused; a read set never is mixed.
        assert!(a.status().is_success() || b.status().is_success());
        let from_usb: Vec<String> = folders()
            .into_iter()
            .filter(|f| f.contains("-from-usb"))
            .collect();
        for f in &from_usb {
            let dir = data.join("save-backups/CUSA00001").join(f).join("10000001");
            assert_eq!(
                std::fs::read(dir.join("sdimg_SAVE0")).unwrap(),
                vec![1; 2000]
            );
            assert_eq!(std::fs::read(dir.join("SAVE0.bin")).unwrap(), vec![2; 96]);
        }
        assert!(!from_usb.is_empty());
    }
}
