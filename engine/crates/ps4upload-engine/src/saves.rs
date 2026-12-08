//! Save data on the PS4: `GET /api/ps4/saves` and `POST /api/ps4/saves/backup`.
//!
//! The PS4 keeps each user's saves under `/user/home/<user id>/savedata/<title id>/` as pairs:
//! `sdimg_<name>` (the encrypted save image) and `<name>.bin` (its key). Checked on a PS4 Pro,
//! FW 9.00. A backup copies a title's files, as they are, to a folder on this computer, read-only
//! on the PS4 (`fs.read` with `FSR_UNSAFE`: the home folders are outside the ones the helper
//! writes to). A copy made this way goes back to the same PS4 and user; it is not decrypted.

use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::{api_err, ava1_err, kind_name, missing_addr, need_addr, no_client, AppState};

const HOME: &str = "/user/home";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Save {
    /// The save's name (`Settings` for `sdimg_Settings` + `Settings.bin`).
    pub name: String,
    /// Bytes of the image and its key together.
    pub size: u64,
    /// Both files are there.
    pub complete: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TitleSaves {
    pub user: String,
    pub title_id: String,
    pub saves: Vec<Save>,
    pub size: u64,
}

/// A PS4 user folder: eight hex digits (10c8cf6e).
pub fn is_user_dir(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Groups a title folder's file names and sizes into saves.
pub fn group_saves(files: &[(String, u64)]) -> Vec<Save> {
    let mut out: Vec<Save> = Vec::new();
    let size_of = |n: &str| files.iter().find(|(f, _)| f == n).map(|(_, s)| *s);
    for (f, s) in files {
        if let Some(name) = f.strip_prefix("sdimg_") {
            let key = size_of(&format!("{name}.bin"));
            out.push(Save {
                name: name.to_string(),
                size: s + key.unwrap_or(0),
                complete: key.is_some(),
            });
        }
    }
    // A key with no image: listed, so a broken save is visible.
    for (f, s) in files {
        if let Some(name) = f.strip_suffix(".bin") {
            if size_of(&format!("sdimg_{name}")).is_none() {
                out.push(Save {
                    name: name.to_string(),
                    size: *s,
                    complete: false,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

async fn list_dir(
    c: &Client,
    addr: &str,
    path: &str,
) -> Result<Vec<(String, &'static str, u64)>, ava1::Ava1Error> {
    let mut out = Vec::new();
    let mut offset = 0u32;
    loop {
        let r = c.fs_list(addr, path, offset, 500).await?;
        offset += r.entries.len() as u32;
        for e in r.entries {
            out.push((e.name, kind_name(e.kind), e.size));
        }
        if r.more == 0 {
            return Ok(out);
        }
    }
}

async fn collect(
    c: &Client,
    addr: &str,
    only: Option<&str>,
) -> Result<Vec<TitleSaves>, ava1::Ava1Error> {
    let mut out = Vec::new();
    for (user, kind, _) in list_dir(c, addr, HOME).await? {
        if kind != "dir" || !is_user_dir(&user) {
            continue;
        }
        let root = format!("{HOME}/{user}/savedata");
        let Ok(titles) = list_dir(c, addr, &root).await else {
            continue;
        };
        for (tid, kind, _) in titles {
            if kind != "dir" || !crate::games::title_id_ok(&tid) || only.is_some_and(|o| o != tid) {
                continue;
            }
            let files: Vec<(String, u64)> = list_dir(c, addr, &format!("{root}/{tid}"))
                .await?
                .into_iter()
                .filter(|(_, k, _)| *k == "file")
                .map(|(n, _, s)| (n, s))
                .collect();
            let saves = group_saves(&files);
            if saves.is_empty() {
                continue;
            }
            out.push(TitleSaves {
                size: saves.iter().map(|s| s.size).sum(),
                user: user.clone(),
                title_id: tid,
                saves,
            });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct SavesQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/saves?addr=` → `{"titles":[{user, title_id, size, saves:[{name, size, complete}]}]}`.
pub async fn list(State(st): State<AppState>, Query(q): Query<SavesQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match collect(&c, &addr, None).await {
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

/// Copies one console file to `to`, in pieces; returns the bytes written.
async fn copy_file(c: &Client, addr: &str, from: &str, to: &Path) -> Result<u64, String> {
    let mut f = tokio::fs::File::create(to)
        .await
        .map_err(|e| format!("{}: {e}", to.display()))?;
    let mut off = 0u64;
    loop {
        let r = c
            .fs_read_flags(addr, from, off, gen::FS_READ_MAX, gen::FSR_UNSAFE)
            .await
            .map_err(|e| format!("{from}: {e}"))?;
        f.write_all(&r.data).await.map_err(|e| e.to_string())?;
        off += r.data.len() as u64;
        if r.eof != 0 || r.data.is_empty() {
            break;
        }
    }
    f.flush().await.map_err(|e| e.to_string())?;
    Ok(off)
}

/// `POST /api/ps4/saves/backup {addr, title_id, dest?}` → `{ok, title_id, folder, files, bytes}`:
/// every save of that title (each user that has one) into `<dest>/<title>/<date-time>/<user>/`,
/// with `backup.json` describing it. Read-only on the PS4.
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
        None => st
            .data_dir
            .clone()
            .unwrap_or_else(std::env::temp_dir)
            .join("save-backups"),
    };
    let stamp = chrono_like_stamp();
    let folder = base.join(&tid).join(&stamp);
    let mut files = 0u32;
    let mut bytes = 0u64;
    for t in &titles {
        let dir = folder.join(&t.user);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{}: {e}", dir.display()),
            );
        }
        for s in &t.saves {
            for name in [format!("sdimg_{}", s.name), format!("{}.bin", s.name)] {
                let from = format!("{HOME}/{}/savedata/{tid}/{name}", t.user);
                match copy_file(&c, &addr, &from, &dir.join(&name)).await {
                    Ok(n) => {
                        files += 1;
                        bytes += n;
                    }
                    Err(_) if !s.complete => {} // the half that is missing
                    Err(e) => return api_err(StatusCode::BAD_GATEWAY, "unreachable", e),
                }
            }
        }
    }
    let manifest = json!({
        "title_id": tid,
        "console": addr,
        "created": stamp,
        "titles": titles,
        "note": "PS4 save data as stored on the console (encrypted image + key). It goes back to the same PS4 and user.",
    });
    let _ = std::fs::write(
        folder.join("backup.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    );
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

/// "20261208-093000" in UTC from the system clock (no date crate needed).
fn chrono_like_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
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
    fn groups_image_and_key() {
        let files = vec![
            ("sdimg_Settings".to_string(), 3_145_728),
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
                    complete: false
                },
                Save {
                    name: "SAVE0".into(),
                    size: 10,
                    complete: false
                },
                Save {
                    name: "Settings".into(),
                    size: 3_145_824,
                    complete: true
                },
            ]
        );
    }

    #[test]
    fn stamp_shape() {
        let s = chrono_like_stamp();
        assert_eq!(s.len(), 15);
        assert_eq!(&s[8..9], "-");
        assert!(s.starts_with("20"));
    }
}
