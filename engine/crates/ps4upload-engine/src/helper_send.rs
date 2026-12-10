//! One gate for every payload send (`POST /api/payload/send`, `POST /api/ps4/payloads/send`),
//! the helper's log mirrored into the engine's log, and the raw helper call
//! (`POST /api/mgmt/call`).
//!
//! The gate, in order:
//! - **The loader lock**: one send per PS4 at a time (409 `busy`, `payloads::Sending`).
//! - **The cooldown**: the helper again to the same PS4 within [`DEFAULT_COOLDOWN`] (two
//!   minutes; `PS4UPLOAD_HELPER_COOLDOWN_S`), while the last one answers there, is refused with
//!   429 `cooldown` and `retry_after_s`. A helper that just started needs that long to settle;
//!   sending another on top of it is what takes a PS4 down. One that never came up (a wrong
//!   loader port, say) is no reason to wait.
//! - **Work on the PS4**: the helper is not replaced while an upload, a queue item, an install or
//!   a folder scan runs on that PS4 (409 `console_busy`, `running` says what): replacing it would
//!   cut them off. With no helper answering (the PS4 restarted), an install or a scan is no reason.
//!
//! `force` (`?force=1`, or `"force": true` in the body) passes the cooldown and the work check,
//! never the loader lock. Other payloads (not the helper) only take the loader lock: they do not
//! replace the helper.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(120);
pub const COOLDOWN_ENV: &str = "PS4UPLOAD_HELPER_COOLDOWN_S";

/// When the helper was last sent to each PS4 (host, lower case).
#[derive(Default)]
pub struct Gate {
    last_helper: Mutex<HashMap<String, Instant>>,
}

fn key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

impl Gate {
    /// Seconds left before the helper may go to `addr` again (0: it may).
    pub fn cooldown_left(&self, addr: &str, cooldown: Duration) -> u64 {
        let g = self.last_helper.lock().unwrap_or_else(|e| e.into_inner());
        g.get(&key(addr))
            .map(|t| cooldown.saturating_sub(t.elapsed()))
            .filter(|d| !d.is_zero())
            .map_or(0, |d| d.as_secs().max(1))
    }

    /// A helper went to `addr` now.
    pub fn sent(&self, addr: &str) {
        self.last_helper
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key(addr), Instant::now());
    }
}

fn gate() -> &'static Gate {
    static G: OnceLock<Gate> = OnceLock::new();
    G.get_or_init(Gate::default)
}

/// The cooldown: `PS4UPLOAD_HELPER_COOLDOWN_S`, else two minutes.
pub fn cooldown() -> Duration {
    std::env::var(COOLDOWN_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_COOLDOWN, Duration::from_secs)
}

/// What runs on `addr` now that replacing the helper would cut off.
pub fn running_on(st: &AppState, addr: &str) -> Vec<&'static str> {
    let host = key(addr);
    let mut out = Vec::new();
    if st.transfers.busy_on(addr) {
        out.push("upload");
    }
    if st.queue.running_on(addr) {
        out.push("queue");
    }
    if crate::install_runs::running_on(&host) {
        out.push("install");
    }
    if st
        .scans
        .all()
        .iter()
        .any(|s| key(&s.addr) == host && s.summary()["state"] == "running")
    {
        out.push("scan");
    }
    out
}

/// A PS4 is never this computer: a loopback address is a stand-in (the tests' own), which the
/// cooldown and the work check leave alone.
fn is_loopback(addr: &str) -> bool {
    let host = key(addr);
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The gate for a send of `image` to `addr` (the loader lock is the caller's): `Err` is the
/// answer to give instead.
pub async fn check(
    st: &AppState,
    addr: &str,
    image: &[u8],
    force: bool,
) -> Result<(), Box<Response>> {
    let may_wait = !force
        && ps4upload_core::payload::is_helper_image(image)
        && !is_loopback(addr)
        && (gate().cooldown_left(addr, cooldown()) > 0 || !running_on(st, addr).is_empty());
    // The cooldown is for a helper that came up: one that never answered is no reason to wait.
    let answers = may_wait && helper_answers(st, addr).await;
    check_with(st, addr, image, force, answers)
}

/// Whether a helper listens on `addr` now (its AVA1 port opens within a second).
async fn helper_answers(st: &AppState, addr: &str) -> bool {
    let host = ps4upload_ava1::client::host_of(addr);
    let port = st.lifecycle.helper_port;
    matches!(
        tokio::time::timeout(
            Duration::from_secs(1),
            tokio::net::TcpStream::connect((host.as_str(), port))
        )
        .await,
        Ok(Ok(_))
    )
}

/// [`check`] with the answer to "does a helper listen there now" given.
pub fn check_with(
    st: &AppState,
    addr: &str,
    image: &[u8],
    force: bool,
    helper_up: bool,
) -> Result<(), Box<Response>> {
    if force || !ps4upload_core::payload::is_helper_image(image) || is_loopback(addr) {
        return Ok(());
    }
    let left = gate().cooldown_left(addr, cooldown());
    if left > 0 && helper_up {
        return Err(Box::new(
            (
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, left.to_string())],
            Json(json!({
                "error": format!(
                    "the helper was sent to this PS4 moments ago: wait {left} s for it to settle \
                     (or send with force)"
                ),
                "reason": "cooldown",
                "code": "cooldown",
                "retry_after_s": left,
            })),
        )
                .into_response(),
        ));
    }
    let mut running = running_on(st, addr);
    if !helper_up {
        // Uploads and queue items notice by themselves within seconds, and may only have made
        // the helper slow to answer; the others are followed for minutes more.
        running.retain(|r| matches!(*r, "upload" | "queue"));
    }
    if !running.is_empty() {
        return Err(Box::new(
            (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!(
                    "this PS4 is busy ({}): sending the helper now would cut that off; wait for it \
                     to end (or send with force)",
                    running.join(", ")
                ),
                "reason": "console_busy",
                "code": "console_busy",
                "running": running,
            })),
        )
                .into_response(),
        ));
    }
    Ok(())
}

/// The helper went to `addr` within the cooldown, whether or not it answers yet: a send nobody
/// asked for by name (host_helper.rs) waits that long.
pub(crate) fn sent_lately(addr: &str) -> bool {
    gate().cooldown_left(addr, cooldown()) > 0
}

#[cfg(test)]
pub(crate) fn after_send_for_test(addr: &str) {
    gate().sent(addr);
}

/// After a send: a helper starts the cooldown and the log mirror.
pub fn after_send(st: &AppState, addr: &str, helper: bool) {
    if helper {
        gate().sent(addr);
        mirror(st, addr);
    }
}

// ── The helper's log in the engine's log ────────────────────────────────────────────────────

/// The helper's log mirrored (its `stderr.log`).
pub const MIRRORED_LOG: &str = "/data/ps4upload/stderr.log";
/// How often the mirror reads the helper's log.
const MIRROR_EVERY: Duration = Duration::from_secs(10);
/// Failed reads in a row before the mirror stops (the next status or send starts it again).
const MIRROR_GIVE_UP: u32 = 6;
/// At most this much is read per look.
const MIRROR_CHUNK: u32 = 64 << 10;
pub const MIRROR_ENV: &str = "PS4UPLOAD_HELPER_LOG_MIRROR";

fn mirrored() -> &'static Mutex<HashSet<String>> {
    static M: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// Complete lines in `buf` (what follows the last newline stays for next time).
pub fn take_lines(buf: &mut Vec<u8>) -> Vec<String> {
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else {
        return Vec::new();
    };
    let rest = buf.split_off(end + 1);
    let lines = String::from_utf8_lossy(buf)
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    *buf = rest;
    lines
}

/// Starts mirroring `addr`'s helper log into the engine's log (`helper` lines), once per PS4.
/// Only what the helper writes from now on is copied. Off with `PS4UPLOAD_HELPER_LOG_MIRROR=0`.
pub fn mirror(st: &AppState, addr: &str) {
    if std::env::var(MIRROR_ENV).is_ok_and(|v| v.trim() == "0") {
        return;
    }
    let Some(client) = st.client.clone() else {
        return;
    };
    let host = key(addr);
    if !mirrored()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(host.clone())
    {
        return;
    }
    let addr = addr.to_string();
    if tokio::runtime::Handle::try_current().is_err() {
        mirrored()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&host);
        return;
    }
    tokio::spawn(async move {
        let mut offset: Option<u64> = None;
        let mut pending = Vec::new();
        let mut failures = 0u32;
        while failures < MIRROR_GIVE_UP {
            let size = match client.fs_stat(&addr, MIRRORED_LOG).await {
                Ok(s) => s.size,
                Err(_) => {
                    failures += 1;
                    tokio::time::sleep(MIRROR_EVERY).await;
                    continue;
                }
            };
            failures = 0;
            let from = match offset {
                // First look: only what comes next.
                None => size,
                // A new helper started a new log.
                Some(o) if o > size => {
                    pending.clear();
                    0
                }
                Some(o) => o,
            };
            let mut at = from;
            if size > at {
                if let Ok(r) = client
                    .fs_read(
                        &addr,
                        MIRRORED_LOG,
                        at,
                        MIRROR_CHUNK.min((size - at) as u32),
                    )
                    .await
                {
                    at += r.data.len() as u64;
                    pending.extend_from_slice(&r.data);
                    for line in take_lines(&mut pending) {
                        ps4upload_core::clog!(Info, "helper", "{host}: {line}");
                    }
                    if pending.len() > 16 << 10 {
                        pending.clear();
                    }
                }
            }
            offset = Some(at);
            tokio::time::sleep(MIRROR_EVERY).await;
        }
        mirrored()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&host);
    });
}

// ── The raw helper call ──────────────────────────────────────────────────────────────────────

/// The methods the PS4 helper serves, by name (MGMT_METHODS.md).
pub const METHODS: &[(&str, u16)] = &[
    ("node.status", 4),
    ("node.shutdown", 5),
    ("log.klog", 7),
    ("log.syslog", 8),
    ("net.reach", 10),
    ("fs.volumes", 32),
    ("fs.list", 33),
    ("fs.stat", 34),
    ("fs.mkdir", 35),
    ("fs.rename", 36),
    ("fs.chmod", 37),
    ("fs.read", 38),
    ("fs.write", 39),
    ("fs.freespace", 44),
    ("app.launch", 50),
    ("app.lifecycle", 53),
    ("proc.list", 58),
    ("proc.kill", 60),
    ("hw.temps", 73),
    ("hw.fan_threshold", 76),
    ("power.control", 80),
    ("time.get", 82),
    ("profile.activate", 90),
    ("profile.apply_avatar", 91),
    ("profile.set_local_username", 93),
    ("user.list", 94),
    ("user.delete", 96),
    ("notif.list", 122),
    ("notif.clear", 124),
    ("toast.send", 125),
    ("rp.readiness", 139),
    ("usb.eject", 144),
    ("net.ports", 147),
    ("profile.np_state", 182),
    ("profile.np_backup", 183),
    ("profile.np_restore", 184),
    ("log.level", 197),
    ("reg.read", 208),
    ("install.cancel", 213),
    ("pkg.install", 400),
];

#[derive(Deserialize)]
pub struct CallBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// A method number (`400`) or name (`"pkg.install"`).
    pub method: Option<Value>,
    /// The request: JSON (sent as its text), or a string sent as it is.
    pub body: Option<Value>,
    /// The request as base64, for a method whose body is binary (instead of `body`).
    pub body_b64: Option<String>,
    /// How long to wait for the answer (default 30 s, at most 120 s).
    pub timeout_ms: Option<u64>,
}

fn method_of(v: &Value) -> Option<u16> {
    match v {
        Value::Number(n) => n.as_u64().and_then(|n| u16::try_from(n).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok().or_else(|| {
            METHODS
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(s.trim()))
                .map(|(_, n)| *n)
        }),
        _ => None,
    }
}

/// `POST /api/mgmt/call {addr, method, body?|body_b64?, timeout_ms?}` → `{ok:true, method,
/// json?, text?, b64}`: one helper method, called as it is. For diagnosis and for what the API
/// has no route for yet; the helper's own checks still apply.
pub async fn call(State(st): State<AppState>, Json(b): Json<CallBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some(method) = b.method.as_ref().and_then(method_of) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "method is a number (400) or a name (pkg.install)",
        );
    };
    let body = match (&b.body_b64, &b.body) {
        (Some(s), _) => match base64::engine::general_purpose::STANDARD.decode(s.trim()) {
            Ok(v) => v,
            Err(_) => {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "body_b64 is not base64",
                )
            }
        },
        (None, Some(Value::String(s))) => s.as_bytes().to_vec(),
        (None, Some(v)) => v.to_string().into_bytes(),
        (None, None) => Vec::new(),
    };
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let timeout = Duration::from_millis(b.timeout_ms.unwrap_or(30_000).clamp(100, 120_000));
    ps4upload_core::clog!(Info, "mgmt", "raw call {method} to {addr}");
    match c.call(&addr, method, &body, timeout).await {
        Ok(reply) => {
            let text = std::str::from_utf8(&reply).ok();
            let parsed = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
            Json(json!({
                "ok": true,
                "method": method,
                "name": METHODS.iter().find(|(_, n)| *n == method).map(|(s, _)| *s),
                "json": parsed,
                "text": if parsed.is_none() { text } else { None },
                "b64": base64::engine::general_purpose::STANDARD.encode(&reply),
            }))
            .into_response()
        }
        Err(e) => crate::ava1_err(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cooldown_counts_from_the_last_helper_send_per_ps4() {
        let g = Gate::default();
        assert_eq!(g.cooldown_left("10.0.0.5", Duration::from_secs(60)), 0);
        g.sent("10.0.0.5:9021");
        let left = g.cooldown_left("10.0.0.5", Duration::from_secs(60));
        assert!((59..=60).contains(&left), "{left}");
        assert_eq!(g.cooldown_left("10.0.0.6", Duration::from_secs(60)), 0);
        assert_eq!(g.cooldown_left("10.0.0.5", Duration::ZERO), 0);
    }

    #[test]
    fn lines_are_taken_whole() {
        let mut b = b"one\ntwo\nthr".to_vec();
        assert_eq!(take_lines(&mut b), ["one", "two"]);
        assert_eq!(b, b"thr");
        b.extend_from_slice(b"ee\n\n");
        assert_eq!(take_lines(&mut b), ["three"]);
        assert!(b.is_empty());
        let mut none = b"partial".to_vec();
        assert!(take_lines(&mut none).is_empty());
    }

    #[test]
    fn methods_are_named_or_numbered() {
        assert_eq!(method_of(&json!(400)), Some(400));
        assert_eq!(method_of(&json!("400")), Some(400));
        assert_eq!(method_of(&json!("pkg.install")), Some(400));
        assert_eq!(method_of(&json!("NODE.STATUS")), Some(4));
        assert_eq!(method_of(&json!("nope")), None);
        assert_eq!(method_of(&json!(70_000)), None);
        let mut seen = HashSet::new();
        for (name, n) in METHODS {
            assert!(seen.insert(*n), "{name} has the number of another");
        }
    }
}
