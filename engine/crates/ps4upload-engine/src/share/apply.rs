//! What the owner does with a received item: a save over one of their own (the usual restore:
//! never while a game runs, a safety backup of the PS4's saves first), cheat files to where the
//! PS4 reads them. Only when the owner asks, for one PS4 and one user.

use std::path::{Path, PathBuf};

use axum::extract::{Path as AxPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::received_dir;
use crate::saves::{self, RestoreBody, Save};
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

#[derive(Deserialize)]
pub struct ShareUseSaveBody {
    #[serde(alias = "console", alias = "host")]
    pub addr: Option<String>,
    /// The user on that PS4 whose save is replaced (the 8 hex digits of `/api/ps4/saves`).
    pub user: String,
    /// The received item.
    pub item: String,
}

/// The received saves that replace one this user has: both files whole and here, by the name of
/// a save on the PS4. `(the files to restore, the names left out)`.
pub(crate) fn usable(dir: &Path, own: &[Save]) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut left) = (Vec::new(), Vec::new());
    for f in saves::restorable_files(dir) {
        let Some(name) = f
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("sdimg_"))
        else {
            continue;
        };
        let key = dir.join(format!("{name}.bin"));
        let plain = std::fs::symlink_metadata(&key).is_ok_and(|m| m.is_file() && m.len() > 0);
        if plain && own.iter().any(|s| s.complete && s.name == name) {
            files.push(f.clone());
            files.push(key);
        } else {
            left.push(name.to_string());
        }
    }
    (files, left)
}

/// `POST /api/share/receive/{id}/use-save {addr, user, item}`: a received save over that user's
/// own save of the same game, through `saves/restore` (409 `game_running` while a game runs; the
/// PS4's saves are backed up first). What `saves/restore` answers, with `left_out`: the names of
/// received saves this user has none of. 409 `no_matching_save` when that is all of them.
pub async fn receive_use_save(
    State(st): State<AppState>,
    AxPath(id): AxPath<String>,
    Json(b): Json<ShareUseSaveBody>,
) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    if !saves::is_user_dir(&b.user) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "user is a PS4 user folder (8 hex digits)",
        );
    }
    let (dir, kind) = match received_dir(&id, &b.item) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let tid = super::received_title(&id, &b.item);
    let Some(tid) = tid.filter(|_| kind == "save") else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "that item is not a game's save",
        );
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let own = match saves::collect(&c, &addr, Some(&tid)).await {
        Ok(t) => t
            .into_iter()
            .find(|t| t.user == b.user)
            .map(|t| t.saves)
            .unwrap_or_default(),
        Err(e) => return ava1_err(&e),
    };
    let (files, left_out) = usable(&dir, &own);
    if files.is_empty() {
        return api_err(
            StatusCode::CONFLICT,
            "no_matching_save",
            "this user has no save the received one can replace: start the game once and save",
        );
    }
    // A backup folder for that user, so the restore is the usual one.
    let folder = st
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("save-backups")
        .join(&tid)
        .join(format!(
            "{}-from-friend-{}",
            saves::chrono_like_stamp(),
            crate::join_net::random_b64(3).unwrap_or_default()
        ));
    let user_dir = folder.join(&b.user);
    let made = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&user_dir)?;
        for f in &files {
            if let Some(name) = f.file_name() {
                std::fs::copy(f, user_dir.join(name))?;
            }
        }
        std::fs::write(
            folder.join("backup.json"),
            serde_json::to_vec_pretty(&json!({
                "title_id": tid, "console": addr,
                "note": "A save a friend shared.",
            }))?,
        )
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_dir_all(&folder);
        return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string());
    }
    crate::log_at!(
        Info,
        "together",
        "share: using a received save of {tid} for {}",
        b.user
    );
    let transfers = st.transfers.clone();
    let r = saves::restore(
        State(st),
        Json(RestoreBody {
            addr: Some(addr),
            title_id: Some(tid),
            folder: Some(folder.display().to_string()),
        }),
    )
    .await;
    if !r.status().is_success() {
        // Refused, or it failed (the PS4 went away, the safety backup could not be made): the
        // copy made for it goes, so no folder that was never used stays among the save backups
        // looking like one. Unless an upload already reads from it.
        saves::drop_unused_copy(&transfers, &folder);
        return r;
    }
    with_field(r, "left_out", json!(left_out)).await
}

#[derive(Deserialize)]
pub struct ShareUseCheatsBody {
    #[serde(alias = "console", alias = "host")]
    pub addr: Option<String>,
    /// The received item.
    pub item: String,
}

/// `POST /api/share/receive/{id}/use-cheats {addr, item}`: queues a received item's cheat files
/// to where the PS4 reads them, as `cheats/add` does. `{ok, files, transfers:[ids]}`; the owner
/// turns them on in the PS4's own menu.
pub async fn receive_use_cheats(
    State(st): State<AppState>,
    AxPath(id): AxPath<String>,
    Json(b): Json<ShareUseCheatsBody>,
) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let (dir, kind) = match received_dir(&id, &b.item) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if kind != "cheats" {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "that item is not cheats",
        );
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| crate::cheats::parse_name(n).is_some())
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "the cheat files are not there",
        );
    }
    let mut ids = Vec::new();
    for f in &files {
        let r = crate::cheats::queue(&st, addr.clone(), f.clone()).await;
        if !r.status().is_success() {
            return r;
        }
        let v = body_json(r).await;
        ids.extend(
            [&v["id"], &v["nexhen_id"]]
                .into_iter()
                .filter(|i| i.is_string())
                .cloned(),
        );
    }
    crate::log_at!(
        Info,
        "together",
        "share: {} received cheat file(s) queued",
        files.len()
    );
    Json(json!({"ok": true, "files": files.len(), "transfers": ids})).into_response()
}

async fn body_json(r: Response) -> Value {
    axum::body::to_bytes(r.into_body(), 1 << 20)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// A JSON answer with one more field.
async fn with_field(r: Response, field: &str, value: Value) -> Response {
    let status = r.status();
    let mut v = body_json(r).await;
    v[field] = value;
    (status, Json(v)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_received_save_replaces_only_one_the_user_has() {
        let d = super::super::manifest::tests::tmp("usable");
        for n in [
            "sdimg_A", "A.bin", "sdimg_B", "B.bin", "sdimg_C", "sdimg_D", "D.bin", "x.txt",
        ] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        let own = |name: &str, complete| Save {
            name: name.into(),
            size: 1,
            complete,
            mtime: None,
        };
        // B is not on the PS4; C has no key here; D is broken on the PS4.
        let (files, left) = usable(&d, &[own("A", true), own("C", true), own("D", false)]);
        let names: Vec<_> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["sdimg_A", "A.bin"]);
        assert_eq!(left, ["B", "C", "D"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
