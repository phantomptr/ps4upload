//! Settings backups: copies of an app's settings, kept by the engine in
//! `<data dir>/settings-backups`. The app saves one a day, and one before a sync or a restore
//! changes several settings at once; the newest [`KEEP`] stay. On a server the data folder is the
//! container's volume, so the web page's backups outlive the browser.
//!
//! * `GET  /api/settings-backup`          -> `{backups:[{id,at,reason,device,keys,bytes}]}` newest first
//! * `GET  /api/settings-backup/get?id=`  -> the bundle
//! * `POST /api/settings-backup` `{reason,bundle}` -> `{id}`
//!
//! (`/api/settings/backup` is something else: the engine's own settings files.)
//!
//! A bundle is `{meta: {generated_at_ms, reason, device}, local_storage: {key: string}}`. What
//! wakes a PS4 and signs in to it is kept by the engine elsewhere and is never one of the app's
//! settings. Any key whose name says it holds a secret is taken out before the bundle reaches the
//! disk, and again when it is read (a file put there by hand).
use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::shared_prefs::{is_secret, no_folder};
use crate::{api_err, AppState};

const KEEP: usize = 14;
/// A bundle larger than this is refused (it would be something other than settings).
const MAX_BYTES: usize = 8 * 1024 * 1024;

const DIR: &str = "settings-backups";

/// Takes the keys that hold a secret out of a bundle.
fn drop_secrets(bundle: &mut Value) {
    if let Some(keys) = bundle
        .get_mut("local_storage")
        .and_then(Value::as_object_mut)
    {
        keys.retain(|k, _| !is_secret(k));
    }
}

#[derive(Serialize)]
struct Entry {
    id: String,
    at: u64,
    reason: String,
    device: String,
    keys: usize,
    bytes: u64,
}

/// `<ms>-<reason>.json`; the reason is a short [a-z-] word.
fn valid_id(id: &str) -> bool {
    let Some(stem) = id.strip_suffix(".json") else {
        return false;
    };
    let mut parts = stem.splitn(2, '-');
    let at = parts.next().unwrap_or("");
    let reason = parts.next().unwrap_or("");
    !at.is_empty()
        && at.bytes().all(|b| b.is_ascii_digit())
        && reason.len() <= 24
        && reason.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

/// The backups in `folder`, newest first: the ids start with the time.
fn entries(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut v: Vec<(PathBuf, String)> = std::fs::read_dir(folder)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    valid_id(&n).then(|| (e.path(), n))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|(_, n)| {
        std::cmp::Reverse(
            n.split('-')
                .next()
                .and_then(|t| t.parse::<u64>().ok())
                .unwrap_or(0),
        )
    });
    v
}

fn list_now(folder: &Path) -> Value {
    let out: Vec<Entry> = entries(folder)
        .into_iter()
        .filter_map(|(p, id)| {
            let text = std::fs::read(&p).ok()?;
            let v: Value = serde_json::from_slice(&text).ok()?;
            let s = |k: &str| v["meta"][k].as_str().unwrap_or("").to_string();
            Some(Entry {
                at: v["meta"]["generated_at_ms"].as_u64().unwrap_or(0),
                reason: s("reason"),
                device: s("device"),
                keys: v["local_storage"].as_object().map_or(0, |m| m.len()),
                bytes: text.len() as u64,
                id,
            })
        })
        .collect();
    json!({ "backups": out })
}

/// Why a backup was not saved or read.
enum Fail {
    Bad(&'static str),
    Missing,
    Io(std::io::Error),
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        Fail::Io(e)
    }
}

fn save_now(folder: &Path, reason: &str, mut bundle: Value, now_ms: u64) -> Result<Value, Fail> {
    if !bundle.get("local_storage").is_some_and(Value::is_object) {
        return Err(Fail::Bad("that is not a settings bundle"));
    }
    drop_secrets(&mut bundle);
    let mut reason: String = reason
        .chars()
        .filter(|c| c.is_ascii_lowercase() || *c == '-')
        .take(24)
        .collect();
    if reason.is_empty() {
        reason = "manual".to_string();
    }
    let body = serde_json::to_vec(&bundle).map_err(std::io::Error::from)?;
    if body.len() > MAX_BYTES {
        return Err(Fail::Bad("the bundle is too large to be settings"));
    }
    std::fs::create_dir_all(folder)?;
    // Two in the same millisecond: the later one takes the next free id, never overwrites.
    let mut at = now_ms;
    let mut id = format!("{at}-{reason}.json");
    while folder.join(&id).exists() {
        at += 1;
        id = format!("{at}-{reason}.json");
    }
    crate::settings_store::write_atomic(&folder.join(&id), &body)?;
    for (p, _) in entries(folder).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(p);
    }
    Ok(json!({ "id": id }))
}

fn get_now(folder: &Path, id: &str) -> Result<Value, Fail> {
    if !valid_id(id) {
        return Err(Fail::Missing);
    }
    let bytes = match std::fs::read(folder.join(id)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Fail::Missing),
        Err(e) => return Err(e.into()),
    };
    let mut bundle: Value = serde_json::from_slice(&bytes).map_err(std::io::Error::from)?;
    drop_secrets(&mut bundle);
    Ok(bundle)
}

async fn answer(
    st: AppState,
    f: impl FnOnce(&Path) -> Result<Value, Fail> + Send + 'static,
) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    let folder = dir.join(DIR);
    match tokio::task::spawn_blocking(move || f(&folder)).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(Fail::Bad(why))) => api_err(StatusCode::BAD_REQUEST, "bad_request", why),
        Ok(Err(Fail::Missing)) => api_err(StatusCode::NOT_FOUND, "not_found", "no such backup"),
        Ok(Err(Fail::Io(e))) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "save_failed",
            e.to_string(),
        ),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// `GET /api/settings-backup` — `{backups:[{id,at,reason,device,keys,bytes}]}`, newest first: the
/// copies of the app's settings this engine keeps.
pub async fn list(State(st): State<AppState>) -> Response {
    answer(st, |folder| Ok(list_now(folder))).await
}

#[derive(Deserialize)]
pub struct SettingsBackupSave {
    /// Why: `daily`, `before-sync`, `before-restore` or `manual`.
    reason: String,
    /// `{meta: {generated_at_ms, reason, device}, local_storage: {key: string}}`.
    bundle: Value,
}

/// `POST /api/settings-backup {reason, bundle}` — `{id}`: keeps a copy of the app's settings (the
/// newest 14 stay).
pub async fn save(State(st): State<AppState>, Json(req): Json<SettingsBackupSave>) -> Response {
    let now = crate::logs::now_ms();
    answer(st, move |folder| {
        save_now(folder, &req.reason, req.bundle, now)
    })
    .await
}

#[derive(Deserialize)]
pub struct SettingsBackupQuery {
    /// A backup's `id`.
    id: String,
}

/// `GET /api/settings-backup/get?id=` — one copy, as it was saved.
pub async fn get(State(st): State<AppState>, Query(q): Query<SettingsBackupQuery>) -> Response {
    answer(st, move |folder| get_now(folder, &q.id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!("ps4u-sbackup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn bundle() -> Value {
        json!({
            "meta": { "generated_at_ms": 5, "reason": "daily", "device": "Mac" },
            "local_storage": { "ps4upload.lang": "de", "ps4upload.rooms.passes": "hush" },
        })
    }

    fn save_ok(d: &Path, at: u64) -> String {
        match save_now(d, "daily", bundle(), at) {
            Ok(v) => v["id"].as_str().unwrap().to_string(),
            Err(_) => panic!("not saved"),
        }
    }

    #[test]
    fn a_saved_bundle_holds_no_secret_and_reads_back() {
        let d = folder("secret");
        let id = save_ok(&d, 100);
        let on_disk = std::fs::read_to_string(d.join(&id)).unwrap();
        assert!(!on_disk.contains("hush"), "{on_disk}");
        let Ok(got) = get_now(&d, &id) else {
            panic!("not read")
        };
        assert_eq!(got["local_storage"]["ps4upload.lang"], "de");
        // One put there by hand is served without it too.
        std::fs::write(d.join("7-manual.json"), bundle().to_string()).unwrap();
        let Ok(got) = get_now(&d, "7-manual.json") else {
            panic!("not read")
        };
        assert!(!got.to_string().contains("hush"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_newest_fourteen_stay() {
        let d = folder("keep");
        for at in 1..=20 {
            save_ok(&d, at);
        }
        // Two in the same millisecond are two.
        assert_eq!(save_ok(&d, 20), "21-daily.json");
        let list = list_now(&d);
        let ids: Vec<&str> = list["backups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), KEEP);
        assert_eq!((ids[0], ids[13]), ("21-daily.json", "8-daily.json"));
        assert_eq!(list["backups"][0]["device"], "Mac");
        assert_eq!(list["backups"][0]["keys"], 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_is_not_a_bundle_is_refused() {
        let d = folder("bad");
        assert!(matches!(
            save_now(&d, "daily", json!({"x": 1}), 1),
            Err(Fail::Bad(_))
        ));
        assert!(matches!(get_now(&d, "../x.json"), Err(Fail::Missing)));
        assert!(matches!(get_now(&d, "1-daily.json"), Err(Fail::Missing)));
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        assert!(valid_id("1729800000000-daily.json"));
        assert!(valid_id("1729800000000-before-sync.json"));
        for bad in [
            "../x.json",
            "1729-../../etc.json",
            "1729-daily",
            "-daily.json",
            "abc-daily.json",
            "1729-Daily.json",
            "1729-a/b.json",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
