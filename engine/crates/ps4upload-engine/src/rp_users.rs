// SPDX-License-Identifier: AGPL-3.0-only
// Ported from PS5Upload's engine (rp_user_watch.rs and consoles_api.rs). Licensed under the GNU
// AGPL v3.0 (LICENSES/AGPL-3.0.txt).
//! Remote Play as one of several PS4 users, and who is signed in on the PS4.
//!
//! A pairing is made for one PSN account, and a session signs in the user it was made for. So a
//! PS4 may have several pairings here, one per user (rp.rs keeps them); one of them is chosen, the
//! one Start, Wake and Wake & sign in use: the one paired or picked last.
//!
//! * `GET /api/ps4/rp/status?addr=` lists them: `users: [{"id", "name", "chosen", "account_known"}]`. `id` is a
//!   short fingerprint of the pairing, never a key.
//! * `POST /api/ps4/rp/user {addr, user}` picks one. `user`, here and in a start or a forget, is
//!   its id, its name (any case), "user N", N (from 1) or its PSN account id.
//! * `GET /api/ps4/rp/signed-in?addr=`: the user in front on the PS4 and those on it, and which
//!   are paired here (through the helper).
//!
//! While a session runs, the user in front is looked at every [`EVERY`]: the PS4 ends Remote Play
//! when a controller at it takes the session's own user, and the page is told when that is so
//! (`same_user_in_front` with the stats, `same_user` with the end). Only the PS4's local user
//! numbers are logged, never a name or an account id. Not tested on a PS4 yet.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::rp::{addr_of, AddrArg, Session, Stored, LOG};
use crate::{api_err, AppState};

/// How often the helper is asked while a session runs.
const EVERY: Duration = Duration::from_secs(10);
/// How long the end of a taken-over stream waits for the helper before the page hears the end.
const END_READ_WAIT: Duration = Duration::from_millis(2500);
/// What the console says when it ends a session because its user went to another controller.
pub(crate) const TAKEN_OVER: &str = "Server shutting down";

// ------------------------------------------------------------------ The paired users

/// A short, stable name for a pairing: 8 hex digits of its key's SHA-256.
pub(crate) fn pairing_id(regist_key_hex: &str) -> String {
    let d = Sha256::digest(regist_key_hex.trim().to_ascii_lowercase().as_bytes());
    d[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// How a user is named where only names go: the name, else "user N" (from 1).
fn display_name(i: usize, s: &Stored) -> String {
    if s.user_name.trim().is_empty() {
        format!("user {}", i + 1)
    } else {
        s.user_name.trim().to_string()
    }
}

/// The user `wanted` names: a pairing id, an account id, a name (any case), "user N", or N.
fn find(users: &[Stored], wanted: &str) -> Option<usize> {
    let w = wanted.trim();
    let by = |f: &dyn Fn(usize, &Stored) -> bool| {
        users
            .iter()
            .enumerate()
            .find(|(i, s)| f(*i, s))
            .map(|(i, _)| i)
    };
    by(&|_, s| pairing_id(&s.creds.regist_key) == w)
        .or_else(|| by(&|_, s| !s.account_id.is_empty() && s.account_id == w))
        .or_else(|| by(&|i, s| display_name(i, s).eq_ignore_ascii_case(w)))
        .or_else(|| {
            let n: usize = w.parse().ok()?;
            (1..=users.len()).contains(&n).then(|| n - 1)
        })
}

fn chosen(users: &[Stored]) -> Option<usize> {
    (0..users.len()).max_by_key(|i| (users[*i].chosen_at, users[*i].paired_at))
}

/// Why no pairing was found.
pub(crate) enum NoUser {
    NotPaired,
    /// Paired, but not as the user asked for: the names of those that are.
    NoSuchUser(Vec<String>),
}

/// The pairing with the PS4 at `addr` for `user`, or the chosen one when that is left out; with
/// the name it goes by.
pub(crate) fn pick(dir: &Path, addr: &str, user: Option<&str>) -> Result<(Stored, String), NoUser> {
    let mut users = crate::rp::stored_for(dir, addr);
    let i = match user.map(str::trim).filter(|u| !u.is_empty()) {
        None => chosen(&users).ok_or(NoUser::NotPaired)?,
        Some(_) if users.is_empty() => return Err(NoUser::NotPaired),
        Some(w) => find(&users, w).ok_or_else(|| {
            NoUser::NoSuchUser(
                users
                    .iter()
                    .enumerate()
                    .map(|(i, s)| display_name(i, s))
                    .collect(),
            )
        })?,
    };
    let name = display_name(i, &users[i]);
    Ok((users.swap_remove(i), name))
}

/// The paired users as anyone may see them.
pub(crate) fn view(dir: &Path, addr: &str) -> Vec<Value> {
    let users = crate::rp::stored_for(dir, addr);
    let on = chosen(&users);
    users
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "id": pairing_id(&s.creds.regist_key),
                "name": display_name(i, s),
                "chosen": on == Some(i),
                // Which account it was made for is kept: the PS4 can be asked whether it has it.
                "account_known": !s.account_id.is_empty(),
            })
        })
        .collect()
}

/// The 409 for a user who is not paired.
pub(crate) fn no_such_user(names: &[String]) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "No paired user of this PS4 goes by that. Sign in to that user on the PS4, then pair.",
            "reason": "no_such_user",
            "users": names,
        })),
    )
        .into_response()
}

#[derive(Deserialize, Default)]
pub struct UserBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// Its id or name as the status lists it, or its number there (from 1).
    user: Option<String>,
}

/// `POST /api/ps4/rp/user {addr, user}` → `{ok, users}`: who Remote Play with this PS4 plays as
/// from the next start on.
pub async fn choose(State(st): State<AppState>, Json(b): Json<UserBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some(user) = b.user.filter(|u| !u.trim().is_empty()) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "user is required");
    };
    let Some(dir) = st.data_dir.as_deref() else {
        return *crate::rp::no_data_dir();
    };
    match pick(dir, &addr, Some(&user)) {
        Ok((s, _)) => {
            if let Err(e) = crate::rp::mark_chosen(dir, &s) {
                return api_err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    format!("the choice could not be saved: {e}"),
                );
            }
            Json(json!({ "ok": true, "users": view(dir, &addr) })).into_response()
        }
        Err(NoUser::NotPaired) => crate::rp::not_registered(),
        Err(NoUser::NoSuchUser(names)) => no_such_user(&names),
    }
}

// ------------------------------------------------------------------ Who is signed in

/// An account id as the helper's user list has it (16 hex digits, the number) as the pairing
/// uses it (base64 of its 8 bytes, lowest first). None for none.
pub(crate) fn account_b64(hex: &str) -> Option<String> {
    let v = u64::from_str_radix(hex.trim(), 16)
        .ok()
        .filter(|v| *v != 0)?;
    Some(base64::engine::general_purpose::STANDARD.encode(v.to_le_bytes()))
}

/// The user in front and those on the PS4, from the helper's two answers.
fn signed_in_json(readiness: &Value, users: &Value, paired: &[Stored]) -> Value {
    let front = readiness["foreground"].as_i64().filter(|u| *u > 0);
    let pairing_of = |account: &str| {
        paired
            .iter()
            .find(|s| !account.is_empty() && s.account_id == account)
            .map(|s| pairing_id(&s.creds.regist_key))
    };
    let list: Vec<Value> = users["users"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| {
            let account = u["state"]["account_id"]
                .as_str()
                .and_then(account_b64)
                .unwrap_or_default();
            json!({
                "user_id": u["user_id"],
                "name": u["name"],
                "in_front": front.is_some() && u["user_id"].as_i64() == front,
                // It has a PlayStation account, which Remote Play pairs with.
                "has_account": !account.is_empty(),
                "paired": pairing_of(&account),
            })
        })
        .collect();
    let account = readiness["account_id"].as_str().unwrap_or("");
    let name = list
        .iter()
        .find(|u| u["in_front"] == true)
        .map(|u| u["name"].clone())
        .unwrap_or(Value::Null);
    json!({
        "ok": true,
        "signed_in": front.is_some(),
        "user_id": front,
        "name": name,
        "has_account": !account.is_empty(),
        "paired": pairing_of(account),
        "users": list,
    })
}

/// `GET /api/ps4/rp/signed-in?addr=` → `{ok, signed_in, user_id, name, has_account, paired,
/// users: [{user_id, name, in_front, has_account, paired}]}`: who is signed in on the PS4, and
/// who of its users Remote Play is paired as here (`paired`: the pairing's id, null when not;
/// null too for one made before this engine kept accounts). Read through the helper.
pub async fn signed_in(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let addr = match addr_of(q) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let call = |m: u16| crate::api::text_call_value(&st, Some(addr.clone()), m, json!({}));
    let readiness = match call(gen::METHOD_RP_READINESS).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    // The names are extra: without them the rest still answers.
    let users = call(gen::METHOD_USER_LIST).await.unwrap_or(Value::Null);
    let paired = st
        .data_dir
        .as_deref()
        .map(|d| crate::rp::stored_for(d, &addr))
        .unwrap_or_default();
    Json(signed_in_json(&readiness, &users, &paired)).into_response()
}

/// The name of the user with this account (base64) on the PS4, through the helper.
pub(crate) async fn name_of_account(st: &AppState, addr: &str, account: &str) -> Option<String> {
    let v =
        crate::api::text_call_value(st, Some(addr.to_string()), gen::METHOD_USER_LIST, json!({}))
            .await
            .ok()?;
    v["users"].as_array()?.iter().find(|u| {
        u["state"]["account_id"]
            .as_str()
            .and_then(account_b64)
            .as_deref()
            == Some(account.trim())
    })?["name"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

/// The online ID of the user with this account (base64) on the PS4, through the helper.
pub(crate) async fn online_id_of_account(
    st: &AppState,
    addr: &str,
    account: &str,
) -> Option<String> {
    let call = |m: u16, b: Value| crate::api::text_call_value(st, Some(addr.to_string()), m, b);
    let v = call(gen::METHOD_USER_LIST, json!({})).await.ok()?;
    let slot = v["users"].as_array()?.iter().find(|u| {
        u["state"]["account_id"]
            .as_str()
            .and_then(account_b64)
            .as_deref()
            == Some(account.trim())
    })?["slot"]
        .as_u64()?;
    let v = call(gen::METHOD_PROFILE_NP_STATE, json!({ "slot": slot }))
        .await
        .ok()?;
    v["online_id"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

// ------------------------------------------------------------------ During a session

/// One reading: the user in front (0: nobody) and its account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Front {
    user: i64,
    account: String,
}

impl Front {
    fn from_readiness(v: &Value) -> Option<Self> {
        let user = v["foreground"].as_i64()?;
        Some(Front {
            user: user.max(0),
            account: v["account_id"].as_str().unwrap_or("").to_string(),
        })
    }
}

/// Who a session plays as, and what its watch saw.
#[derive(Default)]
pub(crate) struct Watch {
    /// The paired user, as the status lists it.
    pub name: String,
    pub id: String,
    /// The account it was paired as (base64), when known.
    pub account: String,
    seen: Mutex<(Option<Front>, Option<Front>)>,
}

impl Watch {
    pub(crate) fn of(s: &Stored, name: String) -> Self {
        Watch {
            name,
            id: pairing_id(&s.creds.regist_key),
            account: s.account_id.clone(),
            seen: Mutex::default(),
        }
    }

    /// The user in front when the session started is the one it plays as. None: not known.
    pub(crate) fn same_at_start(&self) -> Option<bool> {
        let g = self.seen.lock().ok()?;
        same_front(&self.account, g.0.as_ref())
    }
}

fn same_front(account: &str, start: Option<&Front>) -> Option<bool> {
    if account.is_empty() {
        return None;
    }
    start.map(|f| f.user > 0 && f.account == account)
}

/// Why the PS4 likely ended a stream it called taken over, from the stream's own user: `picked`
/// (it came to the front in the stream's last moments: someone picked it at the PS4) or
/// `in_front` (it is in front, and already was: the likely cause, not a certain one).
fn verdict(account: &str, last: Option<&Front>, end: Option<&Front>) -> Option<&'static str> {
    let end = end?;
    if account.is_empty() || end.user == 0 || end.account != account {
        return None;
    }
    match last {
        Some(l) if l.user != end.user => Some("picked"),
        _ => Some("in_front"),
    }
}

/// Reads who is in front while `s` runs: at the start, then every [`EVERY`].
pub(crate) fn watch(st: &AppState, s: &Arc<Session>) {
    if st.client.is_none() {
        return;
    }
    let (st, s) = (st.clone(), s.clone());
    tokio::spawn(async move {
        loop {
            if s.shared.phase() == crate::rp_ws::Phase::Idle {
                return;
            }
            let read = crate::api::text_call_value(
                &st,
                Some(s.addr.clone()),
                gen::METHOD_RP_READINESS,
                json!({}),
            )
            .await
            .ok()
            .as_ref()
            .and_then(Front::from_readiness);
            if let (Some(now), Some(w)) = (read, s.user()) {
                note(&s.addr, w, now);
                s.shared.set_same_user(w.same_at_start() == Some(true));
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

fn note(addr: &str, w: &Watch, now: Front) {
    let Ok(mut g) = w.seen.lock() else {
        return;
    };
    let before = g.1.as_ref().or(g.0.as_ref()).map(|f| f.user);
    if before != Some(now.user) {
        ps4upload_core::clog!(
            Info,
            LOG,
            "{addr}: the PS4's user in front: 0x{:08x} (was {})",
            now.user,
            before.map_or("not read".into(), |u| format!("0x{u:08x}"))
        );
    }
    if g.0.is_none() {
        g.0 = Some(now);
    } else {
        g.1 = Some(now);
    }
}

/// The session ended with `end`: when the PS4 took its user over and the user in front is the
/// stream's own, the end says so (`same_user`). Reads the PS4, for a moment at most.
pub(crate) fn note_same_user(s: &Session, end: &mut Value) {
    if end["stage"] != "ended" || end["reason"] != TAKEN_OVER {
        return;
    }
    let Some(w) = s.user().filter(|w| !w.account.is_empty()) else {
        return;
    };
    let read = crate::room_rp::helper_call(
        &s.addr,
        gen::METHOD_RP_READINESS,
        b"{}".to_vec(),
        END_READ_WAIT,
    );
    let now = match read {
        Some(Ok(b)) => serde_json::from_slice::<Value>(&b)
            .ok()
            .as_ref()
            .and_then(Front::from_readiness),
        _ => None,
    };
    let last = w.seen.lock().ok().and_then(|g| g.1.clone());
    if let Some(v) = verdict(&w.account, last.as_ref(), now.as_ref()) {
        end["same_user"] = v.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANNA: &str = "AQIDBAUGBwg=";

    fn front(user: i64, account: &str) -> Front {
        Front {
            user,
            account: account.into(),
        }
    }

    #[test]
    fn an_account_id_is_the_same_both_ways() {
        // Bytes 01..08, as the registry holds them: the list's number reads them backwards.
        assert_eq!(account_b64("0807060504030201").as_deref(), Some(ANNA));
        assert_eq!(account_b64("0000000000000000"), None);
        assert_eq!(account_b64("nope"), None);
    }

    #[test]
    fn only_the_streams_own_user_in_front_explains_a_takeover() {
        let (a, b) = (front(1, ANNA), front(2, "x"));
        assert_eq!(verdict(ANNA, Some(&b), Some(&a)), Some("picked"));
        assert_eq!(verdict(ANNA, Some(&a), Some(&a)), Some("in_front"));
        assert_eq!(verdict(ANNA, None, Some(&a)), Some("in_front"));
        assert_eq!(verdict(ANNA, Some(&a), Some(&b)), None);
        assert_eq!(verdict(ANNA, Some(&b), None), None);
        assert_eq!(verdict("", Some(&b), Some(&front(1, ""))), None);
        assert_eq!(same_front(ANNA, Some(&a)), Some(true));
        assert_eq!(same_front(ANNA, Some(&front(0, ""))), Some(false));
        assert_eq!(same_front("", Some(&a)), None);
        assert_eq!(same_front(ANNA, None), None);
    }

    #[test]
    fn who_is_signed_in_and_who_is_paired() {
        let paired = [Stored {
            addr: "192.0.2.10".into(),
            account_id: ANNA.into(),
            ..Default::default()
        }];
        let users = json!({"ok": true, "users": [
            {"slot": 1, "user_id": 7, "name": "Anna", "state": {"account_id": "0807060504030201"}},
            {"slot": 2, "user_id": 8, "name": "Ben", "state": {"account_id": "0000000000000000"}},
        ]});
        let v = signed_in_json(
            &json!({"foreground": 7, "account_id": ANNA}),
            &users,
            &paired,
        );
        assert_eq!(
            (v["signed_in"].as_bool(), v["name"].as_str()),
            (Some(true), Some("Anna"))
        );
        assert_eq!(v["paired"], pairing_id(""));
        assert_eq!(v["users"][1]["has_account"], false);
        assert!(v["users"][1]["paired"].is_null());
        assert!(!v.to_string().contains(ANNA), "no account id goes out");
        let v = signed_in_json(
            &json!({"foreground": -1, "account_id": ""}),
            &Value::Null,
            &paired,
        );
        assert_eq!(
            (
                v["signed_in"].as_bool(),
                v["users"].as_array().map(Vec::len)
            ),
            (Some(false), Some(0))
        );
    }
}
