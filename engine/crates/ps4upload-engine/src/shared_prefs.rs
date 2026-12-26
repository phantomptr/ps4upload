//! The app's settings, kept in the engine so that every browser that opens the page has the same
//! set-up (screens pinned on one computer were missing on another).
//! `GET /api/shared/prefs` and `PUT /api/shared/prefs`. The desktop and phone apps mirror theirs
//! here too, so `/api/settings` (settings_api.rs: the typed view) answers the same everywhere.
//!
//! What a key holds is the app's business: text, and when it was last changed. The document has a
//! revision; a save names the one it was made from and is refused (409) when another browser saved
//! since: that one then reads it again and merges, key by key, the newer change. Kept in
//! `<data dir>/shared-prefs.json`. A setting whose name says it holds a secret is never kept
//! ([`is_secret`]).
//!
//! Between devices that each have their own engine, the settings go through the PS4 they use: its
//! helper keeps small documents (payload/src/mesh.c), read and written with `GET` and
//! `POST /api/mesh/doc`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::client::{classify, CALL_TIMEOUT, UNSUPPORTED};
use ps4upload_ava1::gen;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const FILE: &str = "shared-prefs.json";
const MAX_KEYS: usize = 100;
const MAX_KEY: usize = 100;
/// One value's bytes, at most.
const MAX_VALUE: usize = 64 << 10;
/// The whole document's, as [`update`] keeps it.
pub(crate) const MAX_BYTES: usize = 256 << 10;

/// Words in a name that say it holds a password, a key or what wakes a PS4: such a setting is
/// never kept here or in a settings backup.
const SECRET_WORDS: &[&str] = &[
    "token",
    "password",
    "passcode",
    "passes",
    "secret",
    "credential",
    "regist",
    "pairing",
    "rp_key",
    "rpkey",
    "wake_",
    "pad.rt.",
    // What lets a remembered device in to play as this person (client join/selfCode.ts).
    "upload.self.",
];

/// Whether a setting's name says it holds a secret.
pub(crate) fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| name.contains(w))
}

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

pub(crate) fn read(dir: &Path) -> std::io::Result<SharedPrefs> {
    let path = dir.join(FILE);
    match std::fs::read(&path) {
        // A file that does not read starts over, and is kept beside it: each browser still has
        // its own copy.
        Ok(b) => Ok(serde_json::from_slice(&b).unwrap_or_else(|e| {
            crate::settings_store::set_aside(&path, &e.to_string());
            SharedPrefs::default()
        })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SharedPrefs::default()),
        Err(e) => Err(e),
    }
}

/// Saves `keys` made from `base_rev`: the new revision, or `None` when someone else saved since.
fn save(
    dir: &Path,
    base_rev: u64,
    mut keys: BTreeMap<String, SharedPref>,
) -> std::io::Result<Option<u64>> {
    keys.retain(|k, _| !is_secret(k));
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

/// Why [`update`] changed nothing.
#[derive(Debug)]
pub(crate) enum UpdateError {
    /// The document's size in bytes after the change: over [`MAX_BYTES`], or one value over
    /// [`MAX_VALUE`].
    TooLarge(usize),
    Failed(std::io::Error),
}

/// Changes the settings as they are now. A refused change leaves them as they were.
pub(crate) fn update(
    dir: &Path,
    change: impl FnOnce(&mut BTreeMap<String, SharedPref>),
) -> Result<SharedPrefs, UpdateError> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut doc = read(dir).map_err(UpdateError::Failed)?;
    change(&mut doc.keys);
    doc.rev += 1;
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| UpdateError::Failed(e.into()))?;
    let values = doc.keys.values().filter_map(|p| p.v.as_ref());
    if bytes.len() > MAX_BYTES || values.map(String::len).any(|n| n > MAX_VALUE) {
        return Err(UpdateError::TooLarge(bytes.len()));
    }
    crate::settings_store::write_atomic(&dir.join(FILE), &bytes).map_err(UpdateError::Failed)?;
    Ok(doc)
}

pub(crate) fn no_folder() -> Response {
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
/// 409 `changed`. A setting whose name says it holds a secret is left out.
pub async fn put(State(st): State<AppState>, Json(b): Json<SharedPrefsPut>) -> Response {
    let Some(dir) = st.data_dir else {
        return no_folder();
    };
    let bad = b.keys.len() > MAX_KEYS
        || b.keys.iter().any(|(k, p)| {
            k.is_empty() || k.len() > MAX_KEY || p.v.as_ref().is_some_and(|v| v.len() > MAX_VALUE)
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

// ---- the documents a PS4 keeps ----

/// The most one AVA1 request carries (SPEC.md 7.4). A longer one would end the connection.
const REQUEST_MAX: usize = 56 << 10;

#[derive(Deserialize)]
pub struct DocQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The document's name: lower-case letters, digits, `-` and `_`.
    name: String,
}

#[derive(Deserialize)]
pub struct DocPut {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The document's name: lower-case letters, digits, `-` and `_`.
    name: String,
    /// The revision this was made from (0: never written).
    base: u64,
    /// The document.
    doc: Map<String, Value>,
}

/// One call about a document. `"supported":false`: the helper is from before it kept any.
async fn doc_call(st: &AppState, addr: &str, method: u16, body: &Value) -> Response {
    let Some(c) = &st.client else {
        return no_client();
    };
    let body = body.to_string();
    if body.len() > REQUEST_MAX {
        return api_err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            format!("a PS4 keeps documents of up to {} KB", REQUEST_MAX >> 10),
        );
    }
    let got = match c.call(addr, method, body.as_bytes(), CALL_TIMEOUT).await {
        Ok(b) => b,
        Err(e) if classify(&e).reason == UNSUPPORTED => {
            return Json(json!({ "supported": false })).into_response()
        }
        Err(e) => return ava1_err(&e),
    };
    match serde_json::from_slice::<Value>(&got) {
        Ok(mut v) if v["ok"] == true => {
            v["supported"] = json!(true);
            Json(v).into_response()
        }
        Ok(v) => {
            let why = v["err"].as_str().unwrap_or("refused");
            api_err(StatusCode::CONFLICT, why, format!("the PS4 said no: {why}"))
        }
        Err(_) => api_err(
            StatusCode::BAD_GATEWAY,
            "unreadable_answer",
            "the PS4's answer could not be read",
        ),
    }
}

/// `GET /api/mesh/doc?addr=&name=` — `{"supported":true,"rev","doc"}`: a document the devices on
/// the PS4 share through it; `doc` null and `rev` 0 when never written. `"supported":false`: the
/// helper is from before it kept any.
pub async fn doc_get(State(st): State<AppState>, Query(q): Query<DocQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let body = json!({ "name": q.name });
    doc_call(&st, &addr, gen::METHOD_MESH_DOC_GET, &body).await
}

/// `POST /api/mesh/doc {addr, name, base, doc}` — `{"supported":true,"saved":true,"rev"}`, or
/// `"saved":false` with the `rev` and `doc` there now when another device wrote since `base`.
pub async fn doc_put(State(st): State<AppState>, Json(b): Json<DocPut>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let body = json!({ "name": b.name, "base": b.base, "doc": b.doc });
    doc_call(&st, &addr, gen::METHOD_MESH_DOC_PUT, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_says_secret_is_never_kept() {
        for name in [
            "ps4upload.rooms.passes",
            "ps4upload.join.token.abc",
            "ps4upload.pad.rt.room",
            "ps4upload.self.v1",
            "wake_credential",
            "wake_regist_key",
            "rp.passcode",
            "rooms.Password",
        ] {
            assert!(is_secret(name));
        }
        for fine in [
            "nav.pinned",
            "files.folders",
            "payloads",
            "payloads.playlist",
            "ps4upload.rp.keymap.v1",
            "ps4upload.rp.controller.v1",
        ] {
            assert!(!is_secret(fine), "{fine}");
        }
        let dir = crate::test_tmp::temp_path(format!("ps4u-prefs-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pref = || SharedPref {
            v: Some("x".into()),
            at: 1,
        };
        let keys = BTreeMap::from([
            ("nav.pinned".into(), pref()),
            ("join.token.a".into(), pref()),
        ]);
        save(&dir, 0, keys).unwrap();
        let kept = read(&dir).unwrap().keys;
        assert!(kept.contains_key("nav.pinned") && kept.len() == 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_that_is_too_large_changes_nothing() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-prefs-large-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let set = |v: String| {
            update(&dir, |keys| {
                keys.insert("saves.folder".into(), SharedPref { v: Some(v), at: 1 });
            })
        };
        assert_eq!(set("/a".into()).unwrap().rev, 1);
        assert!(matches!(
            set("x".repeat(MAX_VALUE + 1)),
            Err(UpdateError::TooLarge(_))
        ));
        let kept = read(&dir).unwrap();
        assert_eq!(
            (kept.rev, kept.keys["saves.folder"].v.as_deref()),
            (1, Some("/a"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_made_from_an_old_revision_is_refused() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-prefs-{}", std::process::id()));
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
