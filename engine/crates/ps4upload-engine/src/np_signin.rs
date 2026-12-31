//! Offline PlayStation Network sign-in (Users › Sign in to PlayStation Network (offline)).
//!
//! The sign-in itself is np-fake-signin's PS4 build, fetched from its releases when asked (never
//! bundled). Before it is sent, the helper keeps on the PS4 everything that build overwrites (see
//! the helper's np_signin.h: the registry keys at slot 1's and the user's offset, auth.dat,
//! config.dat, account.dat, token.dat), and the engine keeps a copy of that backup in its data
//! folder. `/restore` puts the PS4's backup back. Not tested on a PS4 yet.

use std::path::PathBuf;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

/// The catalog entry of the sign-in payload.
pub const CATALOG_ID: &str = "np-fake-signin";
const DIR: &str = "np-backups";

/// Why a known file must not be sent to a PS4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrongBuild {
    /// A PS5 build.
    Ps5,
    /// An older PS4 build, from the project's earlier releases: use the newest.
    Outdated,
}

impl WrongBuild {
    fn as_str(self) -> &'static str {
        match self {
            WrongBuild::Ps5 => "ps5_build",
            WrongBuild::Outdated => "outdated",
        }
    }
}

/// A published file of np-fake-signin, by size and SHA-256 (as its releases list them).
pub struct KnownFile {
    pub version: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub why: WrongBuild,
}

const fn known(
    version: &'static str,
    size: u64,
    sha256: &'static str,
    why: WrongBuild,
) -> KnownFile {
    KnownFile {
        version,
        size,
        sha256,
        why,
    }
}

/// The 1.4 PS4 build (118,336 bytes, SHA-256 d375e0ad…) is the one to use and is not listed.
pub const KNOWN_WRONG: &[KnownFile] = &[
    known(
        "1.1",
        119_872,
        "6a38ee251b2252ae6752bf23f4f22d970d449731cfe69c1f513f18670efd5314",
        WrongBuild::Ps5,
    ),
    known(
        "1.0",
        119_816,
        "f143d6d3558eca7d52f4edb7482789bc1beb198438b554066cb87e89d04fc503",
        WrongBuild::Ps5,
    ),
    known(
        "0.2",
        119_856,
        "4e8230459d8fed3505ce119856c4e40f3a194d7195cdd630e297460944af0354",
        WrongBuild::Ps5,
    ),
    known(
        "0.1",
        120_264,
        "ac4f014fca0c464991eb12b11939ffa84d55f59f1446965b52f0502cb4d2dad1",
        WrongBuild::Ps5,
    ),
    known(
        "1.1",
        101_120,
        "78f25ae8cc7aa29b7ed9e2e3433a38bfaab57e1f1079b055988d4e71c2d7a7c9",
        WrongBuild::Outdated,
    ),
    known(
        "1.0",
        101_064,
        "a1d4e20cae8ddbd4187007ae367fc81c2ab7682889ce797d50d94bcb747f5f4f",
        WrongBuild::Outdated,
    ),
    known(
        "0.2",
        101_152,
        "5256c515e8698eb6aaccd0814660b4069df6dd996efa1a1b0aabdca2dc230610",
        WrongBuild::Outdated,
    ),
    known(
        "0.1",
        101_064,
        "1f9223109879a7d04e9fbd61dcea773a7d29511590c642c89411d140555dd4b4",
        WrongBuild::Outdated,
    ),
];

/// The 1.4 PS4 build's SHA-256: the one this was written against.
pub const KNOWN_GOOD_SHA256: &str =
    "d375e0ad450ef6b030baa4390e8450b29517e6e7144cdcdf834dc2bb4f9bc126";

/// What a file is: `{file, size, sha256, elf, known_good, wrong:null|{version, why}}`.
pub fn describe(path: &str, bytes: &[u8]) -> Value {
    let sha = crate::payload_catalog::sha256_hex(bytes);
    let file = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let mut wrong = KNOWN_WRONG
        .iter()
        .find(|k| k.size == bytes.len() as u64 && k.sha256 == sha)
        .map(|k| json!({ "version": k.version, "why": k.why.as_str() }));
    // The PS5 build of any version, by its file name (its releases name the two builds -ps4/-ps5).
    if wrong.is_none() && file.to_ascii_lowercase().contains("ps5") {
        wrong = Some(json!({ "version": null, "why": WrongBuild::Ps5.as_str() }));
    }
    json!({
        "file": file,
        "size": bytes.len(),
        "sha256": sha,
        "elf": ps4upload_core::payload::is_elf(bytes),
        "known_good": sha == KNOWN_GOOD_SHA256,
        "wrong": wrong,
    })
}

/// Reads a local .elf (at most a payload's size): its bytes, or the answer to give.
async fn read_elf(path: &str) -> Result<Vec<u8>, Box<Response>> {
    let bad = |m: String| Box::new(api_err(StatusCode::BAD_REQUEST, "bad_request", m));
    if !path.to_ascii_lowercase().ends_with(".elf") {
        return Err(bad("the sign-in file is a .elf".into()));
    }
    let meta = tokio::fs::metadata(path).await.map_err(|e| {
        Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{path}: {e}"),
        ))
    })?;
    if !meta.is_file() || meta.len() > ps4upload_core::payload::PAYLOAD_MAX_BYTES {
        return Err(bad(format!("{path} is not a payload file")));
    }
    let bytes = tokio::fs::read(path).await.map_err(|e| {
        Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{path}: {e}"),
        ))
    })?;
    if !ps4upload_core::payload::is_elf(&bytes) {
        return Err(bad("not an ELF file".into()));
    }
    Ok(bytes)
}

#[derive(Deserialize)]
pub struct StateQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
}

fn slot_ok(slot: Option<u32>) -> Result<u32, Box<Response>> {
    slot.filter(|s| (1..=16).contains(s)).ok_or_else(|| {
        Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "slot is the user's slot, 1 to 16",
        ))
    })
}

/// `GET /api/ps4/np/state?addr=&slot=` → the helper's `{ok, slot, user_id, activated,
/// signed_in, online_id, dob, sub_account, offline_adult, age, login_flag, files:{auth_dat,
/// config_dat, account_dat, token_dat}, backup, backup_slot}`: the user's sign-in state, read
/// from the registry and the files (unreadable numbers are null).
pub async fn state(State(st): State<AppState>, Query(q): Query<StateQuery>) -> Response {
    let slot = match slot_ok(q.slot) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    crate::api::text_call_pub(
        &st,
        q.addr,
        gen::METHOD_PROFILE_NP_STATE,
        json!({ "slot": slot }),
    )
    .await
}

/// `POST /api/ps4/np/fetch` → `{tag, file, path, size, sha256, info}`: the newest release's PS4
/// build, downloaded and kept under Payloads › sources (np-fake-signin), with what it is (`info`
/// as `/check` gives it). The releases cannot be reached: 502 `repos_unreachable`.
pub async fn fetch(State(st): State<AppState>) -> Response {
    let v = match crate::payload_catalog::fetch_catalog_newest(&st, CATALOG_ID).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let info = match tokio::fs::read(&v.path).await {
        Ok(b) => describe(&v.path, &b),
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{}: {e}", v.path),
            )
        }
    };
    Json(json!({
        "tag": v.tag,
        "file": v.file,
        "path": v.path,
        "size": v.size,
        "sha256": v.sha256,
        "info": info,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct CheckBody {
    pub path: Option<String>,
}

/// `POST /api/ps4/np/check {path}` → `{file, size, sha256, elf, known_good, wrong}`: what a local
/// .elf is, before it is sent. `wrong` names a build that must not go to a PS4 (a PS5 build, or an
/// older PS4 one) with its version.
pub async fn check(Json(b): Json<CheckBody>) -> Response {
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "missing path");
    };
    match read_elf(&path).await {
        Ok(bytes) => Json(describe(&path, &bytes)).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct SigninBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
    /// The sign-in file on this computer (from `/fetch`, or one the user picked).
    pub path: Option<String>,
    /// The ELF loader's port (9021 when left out).
    pub port: Option<u32>,
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Where this PS4's sign-in backups go: `<data>/np-backups/<addr>` (the address made a safe name).
fn backup_dir(st: &AppState, addr: &str) -> Option<PathBuf> {
    let root = st.data_dir.as_deref()?.join(DIR);
    crate::accounts::join_plain(&root, &crate::accounts::addr_dir_name(addr))
}

/// `POST /api/ps4/np/signin {addr, slot, path, port?}` → `{ok, slot, user_id, backup:{created,
/// copy}, sent:{bytes, port}, sha256}`. In order: the file must be an ELF and not a known wrong
/// build (400 `wrong_build`); the helper keeps on the PS4 what the sign-in overwrites (the user
/// must be the one using the PS4, 409 `not_foreground`, and activated, 409 `not_activated`; a
/// backup it cannot take, 409 `io`: nothing is sent); the engine keeps a copy of that backup
/// (`copy`, a file name in its data folder, "" when the backup was too big to answer with); then
/// the file goes to the ELF loader. The PS4 must be restarted afterwards.
pub async fn signin(State(st): State<AppState>, Json(b): Json<SigninBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr.clone()) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let slot = match slot_ok(b.slot) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "missing path");
    };
    let bytes = match read_elf(&path).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let info = describe(&path, &bytes);
    if !info["wrong"].is_null() {
        let mut body = json!({
            "error": "this file is not the PS4 build to use: fetch the newest one",
            "reason": "wrong_build",
        });
        body["wrong"] = info["wrong"].clone();
        return (StatusCode::BAD_REQUEST, Json(body)).into_response();
    }
    let Some(dir) = backup_dir(&st, &addr) else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder for a copy of the backup",
        );
    };
    let v = match crate::api::text_call_value(
        &st,
        Some(addr.clone()),
        gen::METHOD_PROFILE_NP_BACKUP,
        json!({ "slot": slot }),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let uid = v["user_id"].as_u64().unwrap_or(0);
    let text = v["text"].as_str().unwrap_or("");
    let mut copy = String::new();
    if !text.is_empty() {
        let name = format!("0x{uid:08X}-{}.txt", now_ms());
        let file = dir.join(&name);
        // The user's sign-in files are in it: readable by this user only.
        let written = std::fs::create_dir_all(&dir).and_then(|_| {
            crate::room_env::write_private(&file, text.as_bytes()).map_err(std::io::Error::other)
        });
        if let Err(e) = written {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("the copy of the backup could not be written, so nothing was sent: {e}"),
            );
        }
        copy = name;
    }
    ps4upload_core::clog!(
        Info,
        "np",
        "sign-in for slot {slot} on {addr}: backup {} on the PS4, sending {} ({})",
        if v["created"] == json!(true) {
            "taken"
        } else {
            "kept"
        },
        info["file"].as_str().unwrap_or(""),
        info["sha256"].as_str().unwrap_or("")
    );
    let send = crate::payloads::send(
        State(st.clone()),
        Json(crate::payloads::SendBody {
            addr: Some(addr.clone()),
            path: Some(path),
            port: b.port,
            force: false,
            confirm: false,
            raw: false,
        }),
    )
    .await;
    if !send.status().is_success() {
        return send;
    }
    let sent: Value = match axum::body::to_bytes(send.into_body(), 64 * 1024).await {
        Ok(b) => serde_json::from_slice(&b).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    Json(json!({
        "ok": true,
        "slot": slot,
        "user_id": uid,
        "backup": { "created": v["created"], "copy": copy },
        "sent": { "bytes": sent["bytes"], "port": sent["port"] },
        "sha256": info["sha256"],
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct RestoreBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
}

/// `POST /api/ps4/np/restore {addr, slot}` → the helper's `{ok, slot, user_id, written, failed,
/// skipped}`: puts back what the PS4's backup holds (every value readable before the sign-in;
/// `skipped` ones were not, and stay as the sign-in wrote them), removes the files that were not
/// there before, and keeps the backup as `.restored`. No backup: 404 `not_found`. Part of it
/// could not be put back: 409 `io`, the backup kept for another try. Restart the PS4 afterwards.
pub async fn restore(State(st): State<AppState>, Json(b): Json<RestoreBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let slot = match slot_ok(b.slot) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    ps4upload_core::clog!(Info, "np", "undo sign-in for slot {slot} on {addr}");
    crate::api::text_call_pub(
        &st,
        Some(addr),
        gen::METHOD_PROFILE_NP_RESTORE,
        json!({ "slot": slot }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_builds_are_named() {
        let v = describe("/x/np-fake-signin-ps5.elf", b"\x7FELF");
        assert_eq!(v["wrong"]["why"], "ps5_build");
        let v = describe("/x/np-fake-signin-ps4.elf", b"\x7FELF");
        assert!(v["wrong"].is_null());
        assert_eq!(v["elf"], true);
        assert_eq!(v["known_good"], false);
        assert_eq!(v["size"], 4);
        for k in KNOWN_WRONG {
            assert_eq!(k.sha256.len(), 64);
            assert!(k.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        assert_eq!(KNOWN_GOOD_SHA256.len(), 64);
    }
}
