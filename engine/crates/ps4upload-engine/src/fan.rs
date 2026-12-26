//! The temperature at which a PS4's fan speeds up (`hw.fan_threshold`, method 76), and the
//! setting the engine keeps per PS4 so it can set it again: the PS4 forgets it when it loses
//! power, so each time the engine first sees a newly started helper on a PS4 with a saved
//! setting, it sends it again.
//!
//! The helper takes 60 to 79 °C only (79 is the PS4's own setting): a lower number makes the fan
//! louder and the PS4 cooler, and the PS4 never runs hotter than it does on its own. Its own
//! overheating protection stays.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

pub const MIN_C: i64 = 60;
pub const MAX_C: i64 = 79;
/// The PS4's own threshold (the public fan-control tools' "default"; README credits).
pub const DEFAULT_C: i64 = 79;
pub const FILE: &str = "fan-threshold.json";

fn file(st: &AppState) -> Option<PathBuf> {
    st.data_dir.as_deref().map(|d| d.join(FILE))
}

/// The saved settings, by PS4 address (in memory when the engine has no data folder).
fn memory() -> &'static Mutex<BTreeMap<String, i64>> {
    static M: OnceLock<Mutex<BTreeMap<String, i64>>> = OnceLock::new();
    M.get_or_init(Mutex::default)
}

fn load(path: Option<&Path>) -> BTreeMap<String, i64> {
    match path {
        Some(p) => {
            crate::settings_store::read_or_aside(p, &crate::settings_store::FAN).unwrap_or_default()
        }
        None => memory().lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

fn store(path: Option<&Path>, all: &BTreeMap<String, i64>) -> std::io::Result<()> {
    match path {
        Some(p) => {
            let body = serde_json::to_vec(all).unwrap_or_default();
            crate::settings_store::write(p, &crate::settings_store::FAN, &body)?;
        }
        None => *memory().lock().unwrap_or_else(|e| e.into_inner()) = all.clone(),
    }
    Ok(())
}

/// The saved setting for a PS4, if any.
pub fn saved(st: &AppState, addr: &str) -> Option<i64> {
    load(file(st).as_deref()).get(addr).copied()
}

fn set_saved(st: &AppState, addr: &str, celsius: Option<i64>) {
    let path = file(st);
    let mut all = load(path.as_deref());
    match celsius {
        Some(c) => all.insert(addr.to_string(), c),
        None => all.remove(addr),
    };
    let _ = store(path.as_deref(), &all);
}

fn same_ps4(a: &str, b: &str) -> bool {
    let host = ps4upload_ava1::client::host_of;
    host(a).eq_ignore_ascii_case(&host(b))
}

/// Whether a setting is saved for the PS4 at `addr`.
pub(crate) fn has(st: &AppState, addr: &str) -> bool {
    load(file(st).as_deref()).keys().any(|k| same_ps4(k, addr))
}

/// The PS4 at `from` is at `to` now: its setting goes there (console_move.rs).
pub(crate) fn move_console(st: &AppState, from: &str, to: &str) -> std::io::Result<()> {
    let path = file(st);
    let (theirs, mut all): (BTreeMap<_, _>, BTreeMap<_, _>) = load(path.as_deref())
        .into_iter()
        .partition(|(k, _)| same_ps4(k, from));
    let Some(c) = theirs.into_values().next() else {
        return Ok(());
    };
    all.insert(to.to_string(), c);
    store(path.as_deref(), &all)
}

/// The helper's answer to `hw.fan_threshold`, `{ok:true,...}` or an HTTP error.
async fn call(st: &AppState, addr: &str, body: Value) -> Result<Value, Box<Response>> {
    crate::api::text_call_value(
        st,
        Some(addr.to_string()),
        gen::METHOD_HW_FAN_THRESHOLD,
        body,
    )
    .await
}

fn out_of_range() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "bad_request",
        format!("celsius is {MIN_C} to {MAX_C}"),
    )
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `GET /api/ps4/fan?addr=` → `{saved, ps4, min, max, default}`: the engine's saved setting
/// (null: none, the PS4 keeps its own) and what the PS4's fan controller says now (null when it
/// did not say).
pub async fn get(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let ps4 = match call(&st, &addr, json!({ "op": "get" })).await {
        Ok(v) => v.get("celsius").cloned().unwrap_or(Value::Null),
        // A helper that cannot read it (or an older one) still lets the saved setting show.
        Err(r) if r.status() == StatusCode::NOT_IMPLEMENTED => return *r,
        Err(_) => Value::Null,
    };
    Json(json!({
        "saved": saved(&st, &addr),
        "ps4": ps4,
        "min": MIN_C,
        "max": MAX_C,
        "default": DEFAULT_C,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct SetBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub celsius: Option<i64>,
}

/// `POST /api/ps4/fan {addr, celsius}` → `{ok:true, celsius, before, read_back, saved}`: sets
/// the threshold (60 to 79 °C) and saves it, to be set again after the PS4 restarts.
pub async fn set(State(st): State<AppState>, Json(b): Json<SetBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let Some(c) = b.celsius.filter(|c| (MIN_C..=MAX_C).contains(c)) else {
        return out_of_range();
    };
    ps4upload_core::clog!(Info, "fan", "threshold {c} C on {addr}");
    match call(&st, &addr, json!({ "op": "set", "celsius": c })).await {
        Ok(mut v) => {
            set_saved(&st, &addr, Some(c));
            v["saved"] = json!(c);
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

/// `POST /api/ps4/fan/default {addr}` → `{ok:true, celsius: 79, ...}`: back to the PS4's own
/// setting (79 °C), and nothing saved any more.
pub async fn default(State(st): State<AppState>, Json(b): Json<AddrQuery>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    ps4upload_core::clog!(
        Info,
        "fan",
        "threshold back to the PS4's {DEFAULT_C} C on {addr}"
    );
    set_saved(&st, &addr, None);
    match call(&st, &addr, json!({ "op": "set", "celsius": DEFAULT_C })).await {
        Ok(mut v) => {
            v["saved"] = Value::Null;
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

/// Tries of the saved setting on one helper before it is left alone.
const TRIES: u32 = 3;

/// Helpers (by PS4 and instance) the saved setting was already sent to, and how often it was
/// tried ([`TRIES`]: no more).
fn applied() -> &'static Mutex<HashMap<(String, u64), u32>> {
    static A: OnceLock<Mutex<HashMap<(String, u64), u32>>> = OnceLock::new();
    A.get_or_init(Mutex::default)
}

/// Called with each helper status the engine reads: the first time it sees helper `instance` on
/// a PS4 with a saved setting, it sends that setting (in the background; a failure is logged).
pub fn reapply(st: &AppState, addr: &str, instance: u64) {
    let Some(c) = saved(st, addr) else {
        return;
    };
    let key = (addr.to_string(), instance);
    let tried = {
        let mut all = applied().lock().unwrap_or_else(|e| e.into_inner());
        match all.insert(key.clone(), TRIES) {
            Some(n) if n >= TRIES => return,
            n => n.unwrap_or(0) + 1,
        }
    };
    let (st, addr) = (st.clone(), addr.to_string());
    tokio::spawn(async move {
        match call(&st, &addr, json!({ "op": "set", "celsius": c })).await {
            Ok(_) => {
                ps4upload_core::clog!(Info, "fan", "saved threshold {c} C set again on {addr}")
            }
            Err(_) => {
                ps4upload_core::clog!(Warn, "fan", "saved threshold {c} C not set on {addr}");
                // Asked again with the next status, a few times.
                let mut all = applied().lock().unwrap_or_else(|e| e.into_inner());
                all.insert(key, tried);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_settings_round_trip() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-fan-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(FILE);
        let mut all = BTreeMap::new();
        all.insert("10.0.0.5".to_string(), 65);
        store(Some(&path), &all).unwrap();
        assert_eq!(load(Some(&path)).get("10.0.0.5"), Some(&65));
        let _ = std::fs::remove_dir_all(&dir);
        const { assert!(MIN_C < MAX_C && MAX_C == DEFAULT_C) };
    }
}
