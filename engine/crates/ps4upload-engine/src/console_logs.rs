//! The PS4 kernel's log and clock, read through the helper: `log.syslog` (the kernel's message
//! buffer, what dmesg shows; reading it takes nothing away), `log.klog` (/dev/klog: what is queued
//! there, taken from it) `time.get` and `time.set`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, AppState};

/// The most of a log one call answers (the helper's own cap) and the default.
pub const LOG_MAX: u64 = 192 << 10;
pub const LOG_DEFAULT: u64 = 64 << 10;
/// A clock this far from the computer's is worth fixing (the Hardware health check).
pub const CLOCK_OFF_S: i64 = 120;

#[derive(Deserialize)]
pub struct LogQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub max_bytes: Option<u64>,
}

/// The kernel's message buffer through the helper: its newest `max` bytes, from a whole line.
pub(crate) async fn syslog_text(
    c: &Client,
    addr: &str,
    max: u64,
) -> Result<String, ava1::Ava1Error> {
    let body = json!({ "max_bytes": max.clamp(1, LOG_MAX) }).to_string();
    let b = c
        .call(
            addr,
            gen::METHOD_LOG_SYSLOG,
            body.as_bytes(),
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

async fn log_route(st: AppState, q: LogQuery, method: u16) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let max = q.max_bytes.unwrap_or(LOG_DEFAULT).clamp(1, LOG_MAX);
    let body = json!({ "max_bytes": max }).to_string();
    match c
        .call(&addr, method, body.as_bytes(), ps4upload_ava1::CALL_TIMEOUT)
        .await
    {
        Ok(b) => Json(json!({
            "text": String::from_utf8_lossy(&b),
            "bytes": b.len(),
            "max_bytes": max,
        }))
        .into_response(),
        Err(e) => ava1_err(&e),
    }
}

/// `GET /api/ps4/syslog?addr=&max_bytes=65536` → `{text, bytes, max_bytes}`: the newest text of
/// the PS4 kernel's message buffer (what dmesg shows), at most 192 KiB, from a whole line.
pub async fn syslog(State(st): State<AppState>, Query(q): Query<LogQuery>) -> Response {
    log_route(st, q, gen::METHOD_LOG_SYSLOG).await
}

/// `GET /api/ps4/klog?addr=&max_bytes=` → `{text, bytes, max_bytes}`: what /dev/klog has queued
/// now (read without waiting; those lines are then gone from /dev/klog, so a log server reading
/// it misses them). Another reader holds it: 409 `busy`.
pub async fn klog(State(st): State<AppState>, Query(q): Query<LogQuery>) -> Response {
    log_route(st, q, gen::METHOD_LOG_KLOG).await
}

/// `text` with each run of the same line as one, and how often it came.
pub(crate) fn fold_repeats(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let mut n = 1;
        while lines.next_if_eq(&line).is_some() {
            n += 1;
        }
        out.push_str(line);
        if n > 1 && !line.is_empty() {
            out.push_str(&format!(" (the same line {n} times)"));
        }
        out.push('\n');
    }
    out
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// The PS4's clock against this computer's: seconds the PS4 is ahead (negative: behind).
pub fn clock_offset(ps4_unix: i64, computer_unix: i64) -> i64 {
    ps4_unix - computer_unix
}

/// `GET /api/ps4/time?addr=` → `{ps4_unix, computer_unix, offset_s, off, uptime_s}`: the PS4's
/// clock (the kernel's) and how far it is from this computer's; `off` when more than 2 minutes.
/// Nothing is set: the PS4's own Settings › Date and Time fixes it.
pub async fn time(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let reply = match c
        .call(&addr, gen::METHOD_TIME_GET, b"{}", Duration::from_secs(5))
        .await
    {
        Ok(b) => b,
        Err(e) => return ava1_err(&e),
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let v: Value = serde_json::from_slice(&reply).unwrap_or(Value::Null);
    let Some(ps4) = v.get("unix").and_then(Value::as_i64) else {
        return api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            "the helper's answer was not readable",
        );
    };
    let offset = clock_offset(ps4, now);
    Json(json!({
        "ps4_unix": ps4,
        "computer_unix": now,
        "offset_s": offset,
        "off": offset.abs() > CLOCK_OFF_S,
        "uptime_s": v.get("uptime_s").and_then(Value::as_i64),
    }))
    .into_response()
}

/// `POST /api/ps4/time/sync {addr}` → `{ok:true, before, unix}`: sets the PS4's clock to this
/// computer's. Saves and trophies made from then on carry the new time. Not tested on a PS4 yet.
pub async fn time_sync(State(st): State<AppState>, Json(q): Json<AddrQuery>) -> Response {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ps4upload_core::clog!(Info, "helper", "the PS4's clock is set to this computer's");
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_TIME_SET, json!({ "unix": now })).await
}

#[cfg(test)]
mod tests {

    #[test]
    fn runs_of_one_line_are_folded_and_nothing_else() {
        assert_eq!(
            super::fold_repeats("a\na\na\nb\na\n\n\nc"),
            "a (the same line 3 times)\nb\na\n\nc\n"
        );
        assert_eq!(super::fold_repeats(""), "");
    }
    #[test]
    fn offsets() {
        assert_eq!(super::clock_offset(1_000, 900), 100);
        assert_eq!(super::clock_offset(900, 1_000), -100);
    }
}
