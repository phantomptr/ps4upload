//! The web UI's settings, kept in the engine so that every browser that opens the page has the
//! same set-up (screens pinned on one computer were missing on another).
//! `GET /api/shared/prefs` and `PUT /api/shared/prefs`.
//!
//! What a key holds is the app's business: text, and when it was last changed. The document has a
//! revision; a save names the one it was made from and is refused (409) when another browser saved
//! since: that one then reads it again and merges, key by key, the newer change. Kept in
//! `<data dir>/shared-prefs.json`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

pub const FILE: &str = "shared-prefs.json";
const MAX_KEYS: usize = 100;
const MAX_KEY: usize = 100;
/// One value's bytes, at most.
const MAX_VALUE: usize = 64 << 10;

/// One setting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedPref {
    /// Its value; null when it was taken away.
    pub v: Option<String>,
    /// When it was changed, in milliseconds since 1970 by the browser's clock.
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SharedPrefs {
    /// 0: never saved.
    pub rev: u64,
    pub keys: BTreeMap<String, SharedPref>,
}

/// One read or save at a time.
static TURN: Mutex<()> = Mutex::new(());

fn read(dir: &Path) -> std::io::Result<SharedPrefs> {
    match std::fs::read(dir.join(FILE)) {
        // A file that does not read starts over: each browser still has its own copy.
        Ok(b) => Ok(serde_json::from_slice(&b).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SharedPrefs::default()),
        Err(e) => Err(e),
    }
}

/// Saves `keys` made from `base_rev`: the new revision, or `None` when someone else saved since.
fn save(
    dir: &Path,
    base_rev: u64,
    keys: BTreeMap<String, SharedPref>,
) -> std::io::Result<Option<u64>> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if read(dir)?.rev != base_rev {
        return Ok(None);
    }
    let doc = SharedPrefs {
        rev: base_rev + 1,
        keys,
    };
    let bytes = serde_json::to_vec_pretty(&doc)?;
    crate::settings_store::write_atomic(&dir.join(FILE), &bytes)?;
    Ok(Some(doc.rev))
}

fn no_folder() -> Response {
    api_err(
        StatusCode::SERVICE_UNAVAILABLE,
        "internal",
        "the engine has no data folder to keep settings in",
    )
}

fn failed(e: std::io::Error) -> Response {
    api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
}

/// `GET /api/shared/prefs` — `{rev, keys:{name:{v, at}}}`; `rev` 0 when never saved.
pub async fn get(State(st): State<AppState>) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    match tokio::task::spawn_blocking(move || read(&dir)).await {
        Ok(Ok(doc)) => Json(doc).into_response(),
        Ok(Err(e)) => failed(e),
        Err(e) => failed(std::io::Error::other(e)),
    }
}

#[derive(Deserialize)]
pub struct SharedPrefsPut {
    /// The revision these were made from.
    pub base_rev: u64,
    /// Every setting kept, not only the changed ones.
    pub keys: BTreeMap<String, SharedPref>,
}

/// `PUT /api/shared/prefs {base_rev, keys}` — `{rev}`. Another browser saved since `base_rev`:
/// 409 `changed`.
pub async fn put(State(st): State<AppState>, Json(b): Json<SharedPrefsPut>) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    let bad = b.keys.len() > MAX_KEYS
        || b.keys.iter().any(|(k, p)| {
            k.is_empty()
                || k.len() > MAX_KEY
                || p.v.as_ref().is_some_and(|v| v.len() > MAX_VALUE)
        });
    if bad {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("up to {MAX_KEYS} settings of up to {MAX_VALUE} bytes"),
        );
    }
    match tokio::task::spawn_blocking(move || save(&dir, b.base_rev, b.keys)).await {
        Ok(Ok(Some(rev))) => Json(json!({ "rev": rev })).into_response(),
        Ok(Ok(None)) => api_err(
            StatusCode::CONFLICT,
            "changed",
            "another browser saved meanwhile: read them again",
        ),
        Ok(Err(e)) => failed(e),
        Err(e) => failed(std::io::Error::other(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_made_from_an_old_revision_is_refused() {
        let dir = std::env::temp_dir().join(format!("ps4u-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let one = |v: &str| {
            BTreeMap::from([(
                "pinned".to_string(),
                SharedPref {
                    v: Some(v.into()),
                    at: 5,
                },
            )])
        };
        assert_eq!(read(&dir).unwrap(), SharedPrefs::default());
        assert_eq!(save(&dir, 0, one("a")).unwrap(), Some(1));
        assert_eq!(save(&dir, 0, one("b")).unwrap(), None);
        assert_eq!(read(&dir).unwrap().keys, one("a"));
        assert_eq!(save(&dir, 1, one("b")).unwrap(), Some(2));
        std::fs::write(dir.join(FILE), b"not json").unwrap();
        assert_eq!(read(&dir).unwrap().rev, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
