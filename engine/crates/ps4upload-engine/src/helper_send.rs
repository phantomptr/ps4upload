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
//!   Nor while another device has work there (`others` says whose and what).
//! - **A newer helper**: one that runs there is not replaced with an older one (409
//!   `helper_newer`): every device would lose what it does.
//!
//! The other devices are told just before the helper is replaced (a `restart` event, mesh_api.rs).
//! `GET /api/ps4/helper/check` answers all of this without sending anything.
//!
//! `force` (`?force=1`, or `"force": true` in the body) passes the cooldown and the work check,
//! never the loader lock. `confirm` is what a person says yes to: the work (theirs and other
//! devices') and the older helper, never the cooldown. Other payloads (not the helper) only take the loader lock: they do not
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
    // An upload that waits for its PS4 to come back is helped by a new helper, not cut off.
    if !st.transfers.stuck_on(addr) {
        if st.transfers.busy_on(addr) {
            out.push("upload");
        }
        if st.queue.running_on(addr) {
            out.push("queue");
        }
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

/// What the sender said of the checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Nothing: every check counts.
    No,
    /// A person was told what the send cuts off and said yes: only the cooldown counts.
    Confirmed,
    /// No check counts.
    Force,
}

impl Pass {
    pub fn new(confirm: bool, force: bool) -> Pass {
        match (force, confirm) {
            (true, _) => Pass::Force,
            (_, true) => Pass::Confirmed,
            _ => Pass::No,
        }
    }
}

/// What a send of the helper would replace on a PS4.
#[derive(Default)]
pub struct Replaced {
    /// The version that runs there, when it says.
    pub version: Option<String>,
    /// The other devices with work there (mesh_api.rs).
    pub others: Vec<Value>,
    /// What the helper itself says it is in the middle of, whoever asked for it ([`cut_off`]).
    pub busy: Vec<&'static str>,
}

/// The work in a helper's own `busy` that ends with it. (Uploads are not in it: this engine's
/// are in [`running_on`], and others' are what `others` says.)
fn cut_off(busy: &Value) -> Vec<&'static str> {
    ["install", "extract", "saves"]
        .into_iter()
        .filter(|k| busy[*k].as_u64().is_some_and(|n| n > 0))
        .collect()
}

/// Whether the helper copies, moves, deletes or restores files now: that ends with it, and its
/// `busy` does not say so. (Uploads and downloads are jobs of other kinds.)
async fn works_on_files(st: &AppState, addr: &str) -> bool {
    const COPY: u8 = 3;
    const OPERATION: u8 = 4;
    let Some(c) = &st.client else { return false };
    c.job_list(addr).await.is_ok_and(|jobs| {
        jobs.iter()
            .any(|j| j.state == 0 && matches!(j.kind, COPY | OPERATION))
    })
}

/// What runs on `addr`, asked of its helper (bounded: a few seconds).
pub(crate) async fn replaced(st: &AppState, addr: &str) -> Replaced {
    let status = match &st.client {
        Some(c) => c.node_status(addr).await.ok(),
        None => None,
    };
    match status {
        Some(s) => {
            let mut busy = crate::busy_of(&s).map(|b| cut_off(&b)).unwrap_or_default();
            // An unpacking or a save is a job there too, and has its own name.
            if busy.is_empty() && works_on_files(st, addr).await {
                busy.push("files");
            }
            Replaced {
                others: crate::mesh_api::others_busy(st, addr).await,
                busy,
                version: Some(s.version),
            }
        }
        // One that has not let this engine in still says its version.
        None => Replaced {
            version: crate::find_helper::version_line(
                &ps4upload_ava1::client::host_of(addr),
                crate::find_helper::Ports::of(st),
            )
            .await,
            ..Replaced::default()
        },
    }
}

/// `1.2.3` (or `1.2.3-beta.1`) as numbers.
fn numbers(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v
        .trim()
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// Whether replacing `running` with `ours` goes back to an older helper.
fn downgrade(running: Option<&str>, ours: Option<&str>) -> Option<Value> {
    let (running, ours) = (running?, ours?);
    (numbers(running)? > numbers(ours)?).then(|| json!({ "running": running, "ours": ours }))
}

/// The gate for a send of `image` to `addr` (the loader lock is the caller's): `Err` is the
/// answer to give instead.
pub async fn check(
    st: &AppState,
    addr: &str,
    image: &[u8],
    pass: Pass,
) -> Result<(), Box<Response>> {
    if pass == Pass::Force || !ps4upload_core::payload::is_helper_image(image) || is_loopback(addr)
    {
        return Ok(());
    }
    // The cooldown is for a helper that came up: one that never answered is no reason to wait.
    let answers = helper_answers(st, addr).await;
    let there = if answers {
        replaced(st, addr).await
    } else {
        Replaced::default()
    };
    check_replacing(st, addr, image, pass, answers, &there)
}

/// Tells the other devices that the helper on `addr` is about to be replaced by `image`.
pub async fn announce(st: &AppState, addr: &str, image: &[u8]) {
    if ps4upload_core::payload::is_helper_image(image)
        && !is_loopback(addr)
        && helper_answers(st, addr).await
    {
        let v = ps4upload_core::payload::helper_version_in(image);
        crate::mesh_api::announce_restart(st, addr, v.as_deref()).await;
    }
}

#[derive(Deserialize)]
pub struct CheckQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/helper/check?addr=` — what sending this engine's helper would replace there:
/// the running helper, the work it would cut off (this engine's and other devices'), and whether
/// it goes back to an older one. Sends nothing.
pub async fn check_route(
    State(st): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<CheckQuery>,
) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    let up = helper_answers(&st, &addr).await;
    let there = if up {
        replaced(&st, &addr).await
    } else {
        Replaced::default()
    };
    let ours = match crate::helper_image(&st).await {
        Ok(b) => ps4upload_core::payload::helper_version_in(&b),
        Err(_) => None,
    };
    Json(json!({
        "ok": true,
        "helper_running": up,
        "running_version": there.version,
        "our_version": ours,
        "downgrade": downgrade(there.version.as_deref(), ours.as_deref()),
        "running": running_with(&st, &addr, up, &there),
        "others": there.others,
        "cooldown_s": if up { gate().cooldown_left(&addr, cooldown()) } else { 0 },
    }))
    .into_response()
}

/// [`running_on`], as far as a helper that answers (or not) there matters.
fn running_now(st: &AppState, addr: &str, helper_up: bool) -> Vec<&'static str> {
    let mut running = running_on(st, addr);
    if !helper_up {
        // Uploads and queue items notice by themselves within seconds, and may only have made
        // the helper slow to answer; the others are followed for minutes more.
        running.retain(|r| matches!(*r, "upload" | "queue"));
    }
    running
}

/// [`running_now`], and what the helper there says it does itself.
fn running_with(st: &AppState, addr: &str, helper_up: bool, there: &Replaced) -> Vec<&'static str> {
    let mut running = running_now(st, addr, helper_up);
    for b in &there.busy {
        if !running.contains(b) {
            running.push(b);
        }
    }
    running
}

/// Whether a helper listens on `addr` now (its AVA1 port opens within a second).
pub(crate) async fn helper_answers(st: &AppState, addr: &str) -> bool {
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
    let pass = Pass::new(false, force);
    check_replacing(st, addr, image, pass, helper_up, &Replaced::default())
}

/// [`check_with`], with what the send would replace.
pub fn check_replacing(
    st: &AppState,
    addr: &str,
    image: &[u8],
    pass: Pass,
    helper_up: bool,
    there: &Replaced,
) -> Result<(), Box<Response>> {
    if pass == Pass::Force || !ps4upload_core::payload::is_helper_image(image) || is_loopback(addr)
    {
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
    if pass == Pass::Confirmed {
        return Ok(());
    }
    let running = running_with(st, addr, helper_up, there);
    let ours = ps4upload_core::payload::helper_version_in(image);
    let older = downgrade(there.version.as_deref(), ours.as_deref());
    let (reason, error) = if !running.is_empty() {
        (
            "console_busy",
            format!(
                "this PS4 is busy ({}): sending the helper now would cut that off; wait for it \
                 to end (or send with force)",
                running.join(", ")
            ),
        )
    } else if !there.others.is_empty() {
        let who: Vec<&str> = there
            .others
            .iter()
            .filter_map(|o| o["name"].as_str().filter(|n| !n.is_empty()))
            .collect();
        (
            "console_busy",
            format!(
                "another device is using this PS4{}: sending the helper now would cut that off; \
                 wait for it to end (or send with force)",
                if who.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", who.join(", "))
                }
            ),
        )
    } else if let Some(d) = &older {
        (
            "helper_newer",
            format!(
                "a newer helper ({}) runs on this PS4: sending this one ({}) would take it away \
                 from every device; update this app instead (or send with force)",
                d["running"].as_str().unwrap_or(""),
                d["ours"].as_str().unwrap_or("")
            ),
        )
    } else {
        return Ok(());
    };
    Err(Box::new(
        (
            StatusCode::CONFLICT,
            Json(json!({
                "error": error,
                "reason": reason,
                "code": reason,
                "running": running,
                "others": there.others,
                "downgrade": older,
            })),
        )
            .into_response(),
    ))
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

/// Whether a line only says that a path somebody asked about is not there (`[ava1] rpc method 34
/// -> status 12, 23 byte cause: fs_stat_failed_errno_2`): every look for something that may not
/// exist writes one, and they filled the log.
fn only_not_there(line: &str) -> bool {
    line.starts_with("[ava1] rpc method ")
        && line
            .split_once(" byte cause: ")
            .is_some_and(|(_, cause)| cause.ends_with("_errno_2") && !cause.contains(' '))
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
                    let lines = take_lines(&mut pending);
                    for line in lines.iter().filter(|l| !only_not_there(l)) {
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
    ("shell.exec", 87),
    ("net.interfaces", 9),
    ("power.telemetry", 81),
    ("time.set", 83),
    ("periph.control", 86),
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
    fn only_a_path_that_is_not_there_is_left_out_of_the_mirror() {
        assert!(only_not_there(
            "[ava1] rpc method 34 -> status 12, 22 byte cause: fs_stat_failed_errno_2"
        ));
        for kept in [
            "[ava1] rpc method 34 -> status 12, 23 byte cause: fs_stat_failed_errno_28",
            "[ava1] rpc method 34 -> status 12, 22 byte cause: fs_stat_failed_errno_5",
            "[ava1] rpc method 34 -> status 12, 0 byte cause: ",
            "[ava1] rpc method 34 -> status 12, 22 byte cause: fs_stat_failed_errno_2 [ava1] x",
            "copy failed: fs_stat_failed_errno_2",
            "",
        ] {
            assert!(!only_not_there(kept), "{kept}");
        }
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
