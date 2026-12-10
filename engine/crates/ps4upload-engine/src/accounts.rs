//! The PS4's local users and offline account activation (`user.list`, `profile.activate`).
//!
//! Activation writes three registry keys of one user (the account id, `NP/env` = "np",
//! `login_flag` = 6), as the public PS4 offline activators do (see the helper's accounts.h). The
//! engine keeps a backup of what was there first, in its data folder, before anything is
//! written; the helper reads each write back and puts the old values back when one does not
//! stick (and says when it could not); and a backup can be put back (`/restore`). A user that already has an account id is
//! left alone unless `replace` is asked for, so a real PSN account is never overwritten by
//! accident.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

const DIR: &str = "account-backups";

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `GET /api/ps4/users?addr=` → `{ok:true, users:[{slot, user_id, name, state:{account_id,
/// np_env, login_flag}, activated}]}`: the PS4's local users (registry slots 1-16), read only.
pub async fn list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_USER_LIST, json!({})).await
}

/// 16 lowercase hex digits (the 64-bit id), or None.
pub fn id_ok(hex: &str) -> bool {
    hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()) && hex.bytes().any(|b| b != b'0')
}

/// A new account id: random, never zero.
pub fn new_id() -> Option<String> {
    let b: [u8; 8] = ava1::keys::random_bytes().ok()?;
    let v = u64::from_le_bytes(b) | 1;
    Some(format!("{v:016x}"))
}

/// A PS4's address as one folder name: letters, digits, '.' and '-' kept, anything else '_', and
/// leading dots made '_' too, so "." or ".." (or any name starting with a dot) never names a
/// folder above or hidden in the one it is joined to. Never empty.
pub(crate) fn addr_dir_name(addr: &str) -> String {
    let mut safe: String = addr
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dots = safe.len() - safe.trim_start_matches('.').len();
    safe.replace_range(..dots, &"_".repeat(dots));
    if safe.is_empty() {
        safe.push('_');
    }
    safe
}

/// `root`/`name`, only when `name` is one plain folder or file name (no separator, not "." or
/// "..").
pub(crate) fn join_plain(root: &Path, name: &str) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(std::path::Component::Normal(n)), None) => Some(root.join(n)),
        _ => None,
    }
}

/// Where this PS4's backups go: `<data>/account-backups/<addr>` (the address made a safe name).
fn backup_dir(st: &AppState, addr: &str) -> Option<PathBuf> {
    let root = st.data_dir.as_deref()?.join(DIR);
    join_plain(&root, &addr_dir_name(addr))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn write_json(path: &Path, v: &Value) -> std::io::Result<()> {
    crate::settings_store::write_atomic(path, &serde_json::to_vec_pretty(v).unwrap_or_default())
}

/// A backup's file name: `<unix ms>-slot<N>.json`, nothing else.
pub fn backup_name_ok(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    let Some((ms, slot)) = stem.split_once("-slot") else {
        return false;
    };
    !ms.is_empty()
        && ms.bytes().all(|b| b.is_ascii_digit())
        && slot.parse::<u32>().is_ok_and(|s| (1..=16).contains(&s))
}

#[derive(Deserialize)]
pub struct ActivateBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub slot: Option<u32>,
    /// 16 hex digits; a new random one when left out.
    pub account_id: Option<String>,
    /// Write over an account id the user already has (a PSN account's own: it stops working).
    #[serde(default)]
    pub replace: bool,
    /// The user the app listed in that slot: another one there now is refused (409
    /// `user_changed`).
    pub user_id: Option<i64>,
}

/// `POST /api/ps4/users/activate {addr, slot, account_id?, replace?, user_id?}` → `{ok:true, slot,
/// user_id, before, after, backup}`: offline activation of one local user. What the three keys held is
/// saved first as `backup` (in the engine's data folder; no data folder: 503). A user that
/// already has an account id: 409 `already_activated` unless `replace`. No user in that slot:
/// 404 `not_found`; another user than `user_id`: 409 `user_changed`. A write the PS4 refused or
/// that did not read back: 409 `refused` and the old values put back; when the helper could not
/// put them all back, 409 `rollback_failed` with `backup` (Undo with it). Either way the backup
/// keeps what the helper read before (`before`) and whether it was put back (`rolled_back`).
pub async fn activate(State(st): State<AppState>, Json(b): Json<ActivateBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr.clone()) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let Some(slot) = b.slot.filter(|s| (1..=16).contains(s)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "slot is the user's slot, 1 to 16",
        );
    };
    let id = match b.account_id.as_deref().map(str::trim) {
        Some(h) if id_ok(h) => h.to_ascii_lowercase(),
        Some(_) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "account_id is 16 hex digits, not all zero",
            )
        }
        None => match new_id() {
            Some(h) => h,
            None => {
                return api_err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "no random source",
                )
            }
        },
    };
    let Some(dir) = backup_dir(&st, &addr) else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder for the backup taken before any change",
        );
    };
    // What the PS4 has now: the user must be there, and is left alone when already activated.
    let users = match crate::api::text_call_value(
        &st,
        Some(addr.clone()),
        gen::METHOD_USER_LIST,
        json!({}),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(user) = users
        .get("users")
        .and_then(Value::as_array)
        .and_then(|l| {
            l.iter()
                .find(|u| u["slot"].as_u64() == Some(u64::from(slot)))
        })
        .cloned()
    else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no user in that slot on the PS4",
        );
    };
    if b.user_id
        .is_some_and(|want| user["user_id"].as_i64() != Some(want))
    {
        return api_err(
            StatusCode::CONFLICT,
            "user_changed",
            "another user is in that slot now: look at the list again. Nothing was changed",
        );
    }
    let had = user["state"]["account_id"].as_str().filter(|h| id_ok(h));
    if had.is_some() && !b.replace {
        return api_err(
            StatusCode::CONFLICT,
            "already_activated",
            "this user already has an account id (maybe a PSN account's): nothing was changed",
        );
    }
    let file = dir.join(format!("{}-slot{slot}.json", now_ms()));
    let mut backup = json!({
        "addr": addr,
        "slot": slot,
        "user": user,
        "account_id_written": id,
        "taken_unix_ms": now_ms() as u64,
    });
    if let Err(e) = write_json(&file, &backup) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the backup could not be written, so nothing was changed: {e}"),
        );
    }
    ps4upload_core::clog!(
        Info,
        "accounts",
        "activate slot {slot} on {addr} (backup {})",
        file.display()
    );
    let mut call = json!({ "op": "activate", "slot": slot, "account_id": id });
    if let Some(uid) = user["user_id"].as_i64() {
        call["user_id"] = json!(uid);
    }
    let v = match crate::api::text_call_raw(
        &st,
        Some(addr.clone()),
        gen::METHOD_PROFILE_ACTIVATE,
        call,
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    if v.get("ok") != Some(&Value::Bool(true)) {
        return activate_failed(&file, &name, backup, &v);
    }
    backup["before"] = v["before"].clone();
    backup["after"] = v["after"].clone();
    let _ = write_json(&file, &backup);
    let mut out = v;
    out["backup"] = json!(name);
    Json(out).into_response()
}

/// The helper's refusal of an activation: what it read before goes into the backup (the undo),
/// and the answer says plainly when the old values could not all be put back.
fn activate_failed(file: &Path, name: &str, mut backup: Value, v: &Value) -> Response {
    let err = v["err"].as_str().unwrap_or("");
    let code = v["code"].as_str().unwrap_or("");
    if v["before"].is_object() {
        backup["before"] = v["before"].clone();
        backup["failed"] = json!(err);
        backup["rolled_back"] = v["rolled_back"].clone();
        let _ = write_json(file, &backup);
    }
    ps4upload_core::clog!(
        Warn,
        "accounts",
        "activate refused ({err} {code}), rolled back: {}",
        v["rolled_back"]
    );
    if v["rolled_back"] == Value::Bool(false) {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!("the PS4 did not take the change (code {code}), and what was there before could not all be put back: use Undo with this backup"),
                "reason": "rollback_failed",
                "code": code,
                "backup": name,
                "before": v["before"],
            })),
        )
            .into_response();
    }
    match err {
        "bad_request" => api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the helper did not take that request",
        ),
        "no_user" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no user in that slot on the PS4",
        ),
        "changed" => api_err(
            StatusCode::CONFLICT,
            "user_changed",
            "another user is in that slot now: look at the list again. Nothing was changed",
        ),
        "refused" | "readback_mismatch" => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!("the PS4 did not keep the change (code {code}): what was there before was put back"),
                "reason": "refused",
                "code": code,
                "backup": name,
            })),
        )
            .into_response(),
        _ => api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            format!("the helper said: {err}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct RestoreBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// A backup's name from `/api/ps4/users/backups`.
    pub backup: Option<String>,
}

/// `POST /api/ps4/users/restore {addr, backup}` → the helper's `{ok:true, slot, before, after}`:
/// puts back what the three keys held when the backup was taken (only those that could be read
/// then: a key the PS4 did not have stays as it is now; a user who had no account id has none
/// again). No such backup: 404 `not_found`. Another user is in that slot now than the one the
/// backup was taken of: 409 `changed`, nothing written. `account_id_kept: true`: an older
/// helper could not clear the account id; send the helper again and repeat.
pub async fn restore(State(st): State<AppState>, Json(b): Json<RestoreBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr.clone()) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let name = b.backup.unwrap_or_default();
    let Some(dir) = backup_dir(&st, &addr).filter(|_| backup_name_ok(&name)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "backup is a name from the list",
        );
    };
    let Some(Ok(raw)) = join_plain(&dir, &name).map(std::fs::read) else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no such backup of this PS4",
        );
    };
    let Ok(saved) = serde_json::from_slice::<Value>(&raw) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "that backup is not readable",
        );
    };
    let slot = saved["slot"].as_u64().unwrap_or(0);
    let state = if saved["before"].is_object() {
        &saved["before"]
    } else {
        &saved["user"]["state"]
    };
    let body = restore_call(slot, &saved["user"]["user_id"], state);
    let Some(body) = body else {
        return api_err(
            StatusCode::CONFLICT,
            "nothing_to_restore",
            "the backup holds no value the PS4 had then: nothing to put back",
        );
    };
    ps4upload_core::clog!(
        Info,
        "accounts",
        "restore slot {slot} on {addr} from {name}"
    );
    let no_id = body["account_id"] == NO_ID;
    match crate::api::text_call_value(
        &st,
        Some(addr.clone()),
        gen::METHOD_PROFILE_ACTIVATE,
        body.clone(),
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        // A helper from before 0.0.8 does not take "no account id" (it answers before writing
        // anything): the rest goes back, and the answer says the id stayed.
        Err(r) if no_id && r.status() == StatusCode::BAD_REQUEST => {
            let mut rest = body;
            if let Some(o) = rest.as_object_mut() {
                o.remove("account_id");
            }
            if !has_values(&rest) {
                return *r;
            }
            match crate::api::text_call_value(&st, Some(addr), gen::METHOD_PROFILE_ACTIVATE, rest)
                .await
            {
                Ok(mut v) => {
                    v["account_id_kept"] = json!(true);
                    Json(v).into_response()
                }
                Err(r) => *r,
            }
        }
        Err(r) => *r,
    }
}

/// Sixteen zeros: a user who has no account id (never activated).
const NO_ID: &str = "0000000000000000";

fn has_values(call: &Value) -> bool {
    ["account_id", "np_env", "login_flag"]
        .iter()
        .any(|k| !call[*k].is_null())
}

/// The helper's restore call for what a backup holds (`state`: its three values as read then),
/// or None when it holds none. The account id goes back also when the user had none (zeros), so
/// an undo of a first activation leaves no made-up id behind; `user_id` (the user the backup was
/// taken of) makes the helper refuse when someone else is in that slot now.
fn restore_call(slot: u64, user_id: &Value, state: &Value) -> Option<Value> {
    let mut body = json!({ "op": "restore", "slot": slot });
    if let Some(uid) = user_id.as_i64() {
        body["user_id"] = json!(uid);
    }
    if let Some(h) = state["account_id"]
        .as_str()
        .filter(|h| id_ok(h) || *h == NO_ID)
    {
        body["account_id"] = json!(h);
    }
    if let Some(e) = state["np_env"].as_str() {
        body["np_env"] = json!(e);
    }
    if let Some(f) = state["login_flag"].as_i64() {
        body["login_flag"] = json!(f);
    }
    has_values(&body).then_some(body)
}

/// `GET /api/ps4/users/backups?addr=` → `{backups:[{name, slot, user, taken_unix_ms,
/// account_id_written}]}`, newest first: the account backups the engine keeps for this PS4.
pub async fn backups(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let mut out = Vec::new();
    if let Some(dir) = backup_dir(&st, &addr) {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !backup_name_ok(&name) {
                continue;
            }
            let Some(v) = std::fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            out.push(json!({
                "name": name,
                "slot": v["slot"],
                "user": v["user"]["name"],
                "taken_unix_ms": v["taken_unix_ms"],
                "account_id_written": v["account_id_written"],
                "before": if v["before"].is_object() { v["before"].clone() } else { v["user"]["state"].clone() },
            }));
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v["taken_unix_ms"].as_u64().unwrap_or(0)));
    Json(json!({ "backups": out })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names() {
        assert!(id_ok("0123456789abcdef"));
        assert!(!id_ok("0000000000000000"));
        assert!(!id_ok("0123"));
        assert!(!id_ok("0123456789abcdeg"));
        let n = new_id().unwrap();
        assert!(id_ok(&n), "{n}");
        assert!(backup_name_ok("1765000000000-slot1.json"));
        assert!(!backup_name_ok("../x-slot1.json"));
        assert!(!backup_name_ok("1-slot17.json"));
        assert!(!backup_name_ok("1-slot1.txt"));
    }

    #[test]
    fn an_undo_puts_back_no_account_id_too_and_names_the_user() {
        // A first activation: the user had no id (zeros), the usual env and flag.
        let before = json!({ "account_id": NO_ID, "np_env": "np", "login_flag": 0 });
        let call = restore_call(2, &json!(268435458), &before).unwrap();
        assert_eq!(call["account_id"], NO_ID, "the made-up id must not stay");
        assert_eq!(call["user_id"], 268435458);
        assert_eq!(
            (&call["np_env"], &call["login_flag"]),
            (&json!("np"), &json!(0))
        );
        // What could not be read then is left out; nothing readable: nothing to do.
        let partial = json!({ "account_id": null, "np_env": null, "login_flag": 3 });
        let call = restore_call(1, &Value::Null, &partial).unwrap();
        assert!(call.get("account_id").is_none() && call.get("user_id").is_none());
        assert!(restore_call(1, &json!(1), &json!({ "account_id": "zz" })).is_none());
    }

    #[test]
    fn an_address_never_names_a_folder_outside() {
        assert_eq!(addr_dir_name("192.168.1.20"), "192.168.1.20");
        assert_eq!(addr_dir_name(".."), "__");
        assert_eq!(addr_dir_name("."), "_");
        assert_eq!(addr_dir_name("../../etc"), "___.._etc");
        assert_eq!(addr_dir_name(""), "_");
        assert_eq!(addr_dir_name(".hidden"), "_hidden");
        assert_eq!(addr_dir_name("ps4.local:9130"), "ps4.local_9130");
        let root = Path::new("/data/account-backups");
        for a in ["..", ".", "../x", "a/b", "a\\b", "/etc", ""] {
            let p = join_plain(root, &addr_dir_name(a)).unwrap();
            assert_eq!(p.parent(), Some(root), "{a}");
        }
        assert!(join_plain(root, "..").is_none());
        assert!(join_plain(root, "a/b").is_none());
        assert!(join_plain(root, "/etc").is_none());
    }
}
