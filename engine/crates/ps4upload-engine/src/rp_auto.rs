// SPDX-License-Identifier: AGPL-3.0-only
// Ported (trimmed) from PS5Upload's engine (rp_automation.rs, a part of its Remote Play streaming
// API, rp_stream_api.rs). Licensed under the GNU AGPL v3.0 (LICENSES/AGPL-3.0.txt).
//! Remote Play for a local script or agent: see the picture, hold a controller. Nothing here
//! starts a stream (rp.rs does): it works on the session that runs.
//!
//! * `GET /api/ps4/rp/frame?addr=&session=&format=png|jpeg&max_width=&after=&json=1`: the picture
//!   now. The page that shows the session (the one that attached last) is asked, since it already
//!   has the picture (`{"snapshot": {"id", "format", "max_width"?, "after_seq"?, "wait_ms"?}}` on
//!   its WebSocket), and answers with binary `[KIND_SNAPSHOT][u32 BE meta length][meta JSON]
//!   [image]`, meta `{"id", "format", "width", "height", "captured_at_ms", "frame_at_ms",
//!   "frame_seq"}` or `{"id", "error"}`. Only its answer to that request counts. With no page
//!   attached, the picture comes from the stream itself when the engine can decode one (see
//!   [`frame_without_page`]). The image comes back as it is, with `X-Frame-*` headers; `json=1`
//!   gives JSON with the image in base64.
//! * `POST /api/ps4/rp/input {addr, session, buttons, left, right, l2, r2, duration_ms}`: hold that
//!   controller state for `duration_ms` (at most MAX_HOLD_MS), then let go. It is one more
//!   controller, merged with the pages' ([`PadMix`]), never in their place. A newer input replaces
//!   the held one; `POST /api/ps4/rp/input/release {addr, session?}` lets go at once.
//!
//! Errors are the engine's `{"error": message, "reason"}`: bad_request (400), no_session (404),
//! stale_session / no_viewer / picture_off (409), busy / rate_limited (429), no_picture (503),
//! timeout / no_newer_frame (504), page_error (502). Not tried on a PS4 yet.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use ps4upload_rp::{button, ControllerState};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::rp::Session;
use crate::{api_err, AppState};

/// How long the page has to answer a frame request.
const SNAPSHOT_WAIT: Duration = Duration::from_secs(2);
/// How long the page may wait for a newer picture than `after` (inside SNAPSHOT_WAIT).
const AFTER_WAIT_MS: u64 = 1500;
/// Frame requests at most this often (5 a second): a picture costs the page an encode.
const SNAPSHOT_EVERY: Duration = Duration::from_millis(200);
/// The longest an input may be held before it is let go.
pub const MAX_HOLD_MS: u64 = 5000;
/// The width a frame request may scale to.
const MAX_WIDTH_RANGE: std::ops::RangeInclusive<u32> = 16..=7680;
/// The largest picture a page may answer with.
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

// ------------------------------------------------------------------ Controllers

/// The controllers a session merges: the pages' (the app's controller or keyboard), phones linked
/// as controllers (pad_link.rs, merged into one), and the automation one, plus what the PS4 was
/// last sent and the trigger peaks (for `rp_controller`). A Play Together guest who has the
/// session's controller drives `page` in the pages' place (room_rp.rs).
#[derive(Debug, Default, Clone, Copy)]
pub struct PadMix {
    pub page: ControllerState,
    pub phones: Option<ControllerState>,
    /// The host on another device of theirs (join_self.rs).
    pub owner: Option<ControllerState>,
    pub auto: Option<ControllerState>,
    pub sent: ControllerState,
    pub peak_l2: u8,
    pub peak_r2: u8,
}

/// The stick pushed further from the middle.
fn further(a: i16, b: i16) -> i16 {
    if (b as i32).abs() > (a as i32).abs() {
        b
    } else {
        a
    }
}

/// Two controllers as one: buttons add up, the harder trigger and the stick pushed further win,
/// the first one's finger on the touchpad, else the second's.
pub fn merge(a: &ControllerState, b: &ControllerState) -> ControllerState {
    ControllerState {
        buttons: a.buttons | b.buttons,
        l2: a.l2.max(b.l2),
        r2: a.r2.max(b.r2),
        lx: further(a.lx, b.lx),
        ly: further(a.ly, b.ly),
        rx: further(a.rx, b.rx),
        ry: further(a.ry, b.ry),
        touch: a.touch.or(b.touch),
        turbo: a.turbo | b.turbo,
        // Only a real controller (the page's) moves; the automation pad has no sensors.
        motion: a.motion.or(b.motion),
    }
}

impl PadMix {
    /// A new state from the pages (`auto` false) or the automation controller (None: let go).
    /// Returns what the PS4 should be sent now.
    pub fn set(&mut self, auto: bool, state: Option<ControllerState>) -> ControllerState {
        if auto {
            self.auto = state;
        } else {
            self.page = state.unwrap_or_default();
        }
        self.resend()
    }

    /// The phones' controllers, merged (None: no phone holds anything).
    pub fn set_phones(&mut self, state: Option<ControllerState>) -> ControllerState {
        self.phones = state;
        self.resend()
    }

    /// The host's other device (None: let go).
    pub fn set_owner(&mut self, state: Option<ControllerState>) -> ControllerState {
        self.owner = state;
        self.resend()
    }

    fn resend(&mut self) -> ControllerState {
        let mut sent = self.page;
        if let Some(p) = &self.phones {
            sent = merge(&sent, p);
        }
        if let Some(o) = &self.owner {
            sent = merge(&sent, o);
        }
        if let Some(a) = &self.auto {
            sent = merge(&sent, a);
        }
        self.sent = sent;
        self.peak_l2 = self.peak_l2.max(self.sent.l2);
        self.peak_r2 = self.peak_r2.max(self.sent.r2);
        self.sent
    }
}

/// The names a client uses for the PS4's buttons.
pub const BUTTON_NAMES: [&str; 16] = [
    "cross", "circle", "square", "triangle", "up", "down", "left", "right", "l1", "r1", "l3", "r3",
    "options", "share", "touchpad", "ps",
];

/// A button's bit by the name a client uses.
pub fn button_bit(name: &str) -> Option<u32> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "cross" | "x" => button::CROSS,
        "circle" => button::CIRCLE,
        "square" => button::SQUARE,
        "triangle" => button::TRIANGLE,
        "left" | "dpad_left" => button::DPAD_LEFT,
        "right" | "dpad_right" => button::DPAD_RIGHT,
        "up" | "dpad_up" => button::DPAD_UP,
        "down" | "dpad_down" => button::DPAD_DOWN,
        "l1" => button::L1,
        "r1" => button::R1,
        "l3" => button::L3,
        "r3" => button::R3,
        "options" => button::OPTIONS,
        "share" | "create" => button::SHARE,
        "touchpad" => button::TOUCHPAD,
        "ps" => button::PS,
        _ => return None,
    })
}

/// The names of the buttons held in `bits`.
pub fn button_names(bits: u32) -> Vec<&'static str> {
    BUTTON_NAMES
        .iter()
        .copied()
        .filter(|n| button_bit(n).is_some_and(|b| bits & b != 0))
        .collect()
}

/// A controller state as JSON: buttons by name, triggers 0-255, sticks, the touchpad.
pub fn state_json(s: &ControllerState) -> Value {
    json!({
        "buttons": button_names(s.buttons),
        "l2": s.l2,
        "r2": s.r2,
        "left": [s.lx, s.ly],
        "right": [s.rx, s.ry],
        "touch": s.touch,
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct InputReq {
    #[serde(default, alias = "console", alias = "host")]
    pub addr: Option<String>,
    #[serde(default)]
    pub session: Option<u64>,
    #[serde(default)]
    pub buttons: Vec<String>,
    /// Left stick [x, y], each -1..1 (right and down positive).
    #[serde(default)]
    pub left: Option<[f64; 2]>,
    #[serde(default)]
    pub right: Option<[f64; 2]>,
    /// Triggers 0..1.
    #[serde(default)]
    pub l2: Option<f64>,
    #[serde(default)]
    pub r2: Option<f64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

fn axis(v: f64) -> Option<i16> {
    (v.is_finite() && (-1.0..=1.0).contains(&v)).then(|| (v * 32767.0).round() as i16)
}

fn trigger(v: f64) -> Option<u8> {
    (v.is_finite() && (0.0..=1.0).contains(&v)).then(|| (v * 255.0).round() as u8)
}

/// The controller state and hold an input asks for, or the field that is wrong.
pub fn parse_input(r: &InputReq) -> Result<(ControllerState, u64), String> {
    let mut s = ControllerState::default();
    for b in &r.buttons {
        s.buttons |= button_bit(b).ok_or_else(|| format!("unknown button `{b}`"))?;
    }
    if let Some([x, y]) = r.left {
        s.lx = axis(x).ok_or("left: each of x and y is -1 to 1")?;
        s.ly = axis(y).ok_or("left: each of x and y is -1 to 1")?;
    }
    if let Some([x, y]) = r.right {
        s.rx = axis(x).ok_or("right: each of x and y is -1 to 1")?;
        s.ry = axis(y).ok_or("right: each of x and y is -1 to 1")?;
    }
    if let Some(v) = r.l2 {
        s.l2 = trigger(v).ok_or("l2 is 0 to 1")?;
    }
    if let Some(v) = r.r2 {
        s.r2 = trigger(v).ok_or("r2 is 0 to 1")?;
    }
    let ms = r.duration_ms.unwrap_or(100);
    if !(1..=MAX_HOLD_MS).contains(&ms) {
        return Err(format!("duration_ms is 1 to {MAX_HOLD_MS}"));
    }
    Ok((s, ms))
}

// ------------------------------------------------------------------ Snapshots

struct Pending {
    id: u64,
    viewer: u64,
    answer: oneshot::Sender<Answer>,
}

/// What the page said: its metadata, and the image when there is one.
#[derive(Debug)]
struct Answer {
    meta: Value,
    image: Bytes,
}

/// A session's automation state: the frame request in flight, the last one's time, and which
/// input hold is current.
#[derive(Default)]
pub struct AutoState {
    pending: Mutex<Option<Pending>>,
    last_request: Mutex<Option<Instant>>,
    next_request: AtomicU64,
    hold: AtomicU64,
}

/// Clears the frame request `id` when dropped, if it is still the one in flight.
struct PendingGuard<'a> {
    auto: &'a AutoState,
    id: u64,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut p) = self.auto.pending.lock() {
            if p.as_ref().is_some_and(|p| p.id == self.id) {
                *p = None;
            }
        }
    }
}

impl AutoState {
    /// The page `viewer` no longer shows the session: a request it was asked is dropped (the
    /// waiting client hears no_viewer at once rather than a timeout).
    pub fn viewer_gone(&self, viewer: u64) {
        if let Ok(mut g) = self.pending.lock() {
            if g.as_ref().is_some_and(|p| p.viewer == viewer) {
                *g = None;
            }
        }
    }

    /// The page `viewer` answered (`payload` without the kind byte). Kept only when it is the
    /// page that was asked and the id is the one asked for.
    pub fn page_answered(&self, viewer: u64, payload: Bytes) -> bool {
        let Some(answer) = parse_answer(payload) else {
            return false;
        };
        let Some(id) = answer.meta.get("id").and_then(Value::as_u64) else {
            return false;
        };
        let Ok(mut g) = self.pending.lock() else {
            return false;
        };
        if !g.as_ref().is_some_and(|p| p.viewer == viewer && p.id == id) {
            return false;
        }
        match g.take() {
            Some(p) => p.answer.send(answer).is_ok(),
            None => false,
        }
    }
}

/// `[u32 BE meta length][meta JSON][image]`.
fn parse_answer(b: Bytes) -> Option<Answer> {
    if b.len() < 4 || b.len() > MAX_SNAPSHOT_BYTES {
        return None;
    }
    let n = u32::from_be_bytes(b[..4].try_into().ok()?) as usize;
    let end = 4usize.checked_add(n)?;
    if end > b.len() {
        return None;
    }
    let meta: Value = serde_json::from_slice(&b[4..end]).ok()?;
    if !meta.is_object() {
        return None;
    }
    Some(Answer {
        meta,
        image: b.slice(end..),
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The running session with `addr` (and, when named, with this id); otherwise the answer.
pub fn session_for(
    st: &AppState,
    addr: Option<&str>,
    session: Option<u64>,
) -> Result<Arc<Session>, Box<Response>> {
    let addr = match addr.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => a.to_string(),
        None => match st.rp.running() {
            Some(s) => s.addr.clone(),
            None => return Err(Box::new(no_session())),
        },
    };
    let Some(s) = st
        .rp
        .get(&addr)
        .filter(|s| s.shared.phase() != crate::rp_ws::Phase::Idle)
    else {
        return Err(Box::new(no_session()));
    };
    if let Some(id) = session {
        if id != s.id {
            return Err(Box::new(
                (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": format!(
                            "Session {id} is not the one running with this PS4 (that is {}).",
                            s.id
                        ),
                        "reason": "stale_session",
                        "session": s.id,
                    })),
                )
                    .into_response(),
            ));
        }
    }
    Ok(s)
}

fn no_session() -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "no_session",
        "No Remote Play session is running with this PS4. Start one first.",
    )
}

#[derive(Debug, Default, Deserialize)]
pub struct FrameQuery {
    #[serde(default, alias = "console", alias = "host")]
    addr: Option<String>,
    #[serde(default)]
    session: Option<u64>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    max_width: Option<u32>,
    /// A `frame_id` from an earlier answer: wait (a little) for a newer picture than that one.
    #[serde(default)]
    after: Option<String>,
    #[serde(default)]
    json: Option<String>,
}

/// `GET /api/ps4/rp/frame`.
pub async fn frame(State(st): State<AppState>, Query(q): Query<FrameQuery>) -> Response {
    let format = match q.format.as_deref().unwrap_or("png") {
        "png" => "png",
        "jpeg" | "jpg" => "jpeg",
        _ => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "format is png or jpeg",
            )
        }
    };
    let max_width = match q.max_width {
        None | Some(0) => None,
        Some(w) if MAX_WIDTH_RANGE.contains(&w) => Some(w),
        Some(_) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "max_width is 16 to 7680, or 0 for the stream's own size",
            )
        }
    };
    let as_json = matches!(q.json.as_deref(), Some("1" | "true"));
    let session = match session_for(&st, q.addr.as_deref(), q.session) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    session.touch();
    let Some((viewer, ctl)) = session.shared.last_viewer() else {
        return frame_without_page(&st, &session, format, max_width, as_json).await;
    };
    // `after` names a picture as "<viewer>.<seq>": only the same page can tell newer from older;
    // a picture from another page is newer by definition.
    let after_seq = q.after.as_deref().and_then(|a| {
        let (v, s) = a.split_once('.')?;
        (v.parse::<u64>().ok()? == viewer).then_some(s.parse::<u64>().ok()?)
    });
    let auto = &session.shared.auto;
    let id = auto.next_request.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, rx) = oneshot::channel();
    {
        let Ok(mut p) = auto.pending.lock() else {
            return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lock");
        };
        if p.is_some() {
            return api_err(
                StatusCode::TOO_MANY_REQUESTS,
                "busy",
                "Another picture is being taken. One at a time.",
            );
        }
        let Ok(mut last) = auto.last_request.lock() else {
            return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lock");
        };
        if let Some(t) = *last {
            let since = t.elapsed();
            if since < SNAPSHOT_EVERY {
                let wait = (SNAPSHOT_EVERY - since).as_millis() as u64 + 1;
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({
                        "error": "At most five pictures a second.",
                        "reason": "rate_limited",
                        "retry_ms": wait,
                    })),
                )
                    .into_response();
            }
        }
        *last = Some(Instant::now());
        *p = Some(Pending {
            id,
            viewer,
            answer: tx,
        });
    }
    // However this request ends, its place is given up.
    let _pending = PendingGuard { auto, id };
    let mut ask = json!({ "id": id, "format": format });
    if let Some(w) = max_width {
        ask["max_width"] = w.into();
    }
    if let Some(s) = after_seq {
        ask["after_seq"] = s.into();
        ask["wait_ms"] = AFTER_WAIT_MS.into();
    }
    if ctl
        .try_send(json!({ "snapshot": ask }).to_string())
        .is_err()
    {
        auto.viewer_gone(viewer);
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "The app's Remote Play screen is busy. Try again.",
        );
    }
    let answer = match tokio::time::timeout(SNAPSHOT_WAIT, rx).await {
        Ok(Ok(a)) => a,
        Ok(Err(_)) => {
            return api_err(
                StatusCode::CONFLICT,
                "no_viewer",
                "The app's Remote Play screen closed before it gave a picture.",
            )
        }
        Err(_) => {
            // A page that stopped drawing (a hidden window): the stream may still give one.
            return frame_without_page(&st, &session, format, max_width, as_json).await;
        }
    };
    if answer.meta.get("error").and_then(Value::as_str) == Some("no_picture") {
        return frame_without_page(&st, &session, format, max_width, as_json).await;
    }
    respond(&session, viewer, answer, as_json)
}

/// No page gives a picture: ask the engine's own decoder (Go live's ffmpeg), when there is one.
async fn frame_without_page(
    st: &AppState,
    session: &Arc<Session>,
    format: &'static str,
    max_width: Option<u32>,
    as_json: bool,
) -> Response {
    match crate::frame_decode::from_session(st, session, format, max_width).await {
        Ok((image, meta)) => respond(
            session,
            0,
            Answer {
                meta,
                image: Bytes::from(image),
            },
            as_json,
        ),
        Err(r) => *r,
    }
}

/// The page's answer as the client gets it.
fn respond(session: &Session, viewer: u64, a: Answer, as_json: bool) -> Response {
    let m = &a.meta;
    if let Some(e) = m.get("error").and_then(Value::as_str) {
        return match e {
            "no_picture" => api_err(
                StatusCode::SERVICE_UNAVAILABLE,
                "no_picture",
                "There is no picture yet: the stream has not shown one.",
            ),
            "no_newer_frame" => api_err(
                StatusCode::GATEWAY_TIMEOUT,
                "no_newer_frame",
                "No newer picture came in time: the picture may be still.",
            ),
            other => api_err(
                StatusCode::BAD_GATEWAY,
                "page_error",
                format!("The app could not give the picture: {other}"),
            ),
        };
    }
    let format = match m.get("format").and_then(Value::as_str) {
        Some("jpeg") => "jpeg",
        Some("png") => "png",
        _ => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "page_error",
                "The app's picture has no known format.",
            )
        }
    };
    if a.image.is_empty() {
        return api_err(
            StatusCode::BAD_GATEWAY,
            "page_error",
            "The app's picture was empty.",
        );
    }
    let num = |k: &str| m.get(k).and_then(Value::as_u64);
    let width = num("width").unwrap_or(0);
    let height = num("height").unwrap_or(0);
    let captured = num("captured_at_ms");
    let frame_at = num("frame_at_ms");
    // Both on the page's clock: how old the picture was when it was taken.
    let age = match (captured, frame_at) {
        (Some(c), Some(f)) => Some(c.saturating_sub(f)),
        _ => None,
    };
    let frame_id = num("frame_seq").map(|s| format!("{viewer}.{s}"));
    if as_json {
        return Json(json!({
            "addr": session.addr,
            "session": session.id,
            "format": format,
            "width": width,
            "height": height,
            "captured_at_ms": captured,
            "frame_at_ms": frame_at,
            "frame_age_ms": age,
            "frame_id": frame_id,
            "engine_at_ms": now_ms(),
            "image_base64": base64::engine::general_purpose::STANDARD.encode(&a.image),
        }))
        .into_response();
    }
    let mime = if format == "png" {
        "image/png"
    } else {
        "image/jpeg"
    };
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let mut put = |k: &'static str, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(HeaderName::from_static(k), v);
        }
    };
    put("x-frame-session", session.id.to_string());
    put("x-frame-width", width.to_string());
    put("x-frame-height", height.to_string());
    if let Some(c) = captured {
        put("x-frame-captured-at", c.to_string());
    }
    if let Some(f) = frame_at {
        put("x-frame-at", f.to_string());
    }
    if let Some(a) = age {
        put("x-frame-age-ms", a.to_string());
    }
    if let Some(id) = frame_id {
        put("x-frame-id", id);
    }
    (h, a.image).into_response()
}

// ------------------------------------------------------------------ Input

/// `POST /api/ps4/rp/input`.
pub async fn input(State(st): State<AppState>, Json(r): Json<InputReq>) -> Response {
    // Input must name its session: a replacement session is never driven by mistake.
    if r.session.is_none() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "session is needed: the id from GET /api/ps4/rp/session",
        );
    }
    if r.addr.as_deref().is_none_or(|a| a.trim().is_empty()) {
        return crate::missing_addr();
    }
    let session = match session_for(&st, r.addr.as_deref(), r.session) {
        Ok(s) => s,
        Err(resp) => return *resp,
    };
    let (state, ms) = match parse_input(&r) {
        Ok(v) => v,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, "bad_request", e),
    };
    session.touch();
    let hold = hold(&session, state, Duration::from_millis(ms));
    let sent = now_ms();
    Json(json!({
        "ok": true,
        "addr": session.addr,
        "session": session.id,
        "hold": hold,
        "sent_at_ms": sent,
        "release_at_ms": sent + ms,
    }))
    .into_response()
}

/// Hold `state` as the automation controller for `d`, then let go unless a newer hold or a
/// release came meanwhile. Returns the hold's number.
pub fn hold(session: &Arc<Session>, state: ControllerState, d: Duration) -> u64 {
    let auto = &session.shared.auto;
    let n = auto.hold.fetch_add(1, Ordering::SeqCst) + 1;
    session.auto_pad(Some(state));
    let s = session.clone();
    tokio::spawn(async move {
        tokio::time::sleep(d).await;
        if s.shared.auto.hold.load(Ordering::SeqCst) == n {
            s.auto_pad(None);
        }
    });
    n
}

#[derive(Debug, Default, Deserialize)]
pub struct ReleaseReq {
    #[serde(default, alias = "console", alias = "host")]
    addr: Option<String>,
    #[serde(default)]
    session: Option<u64>,
}

/// `POST /api/ps4/rp/input/release`.
pub async fn release(State(st): State<AppState>, Json(r): Json<ReleaseReq>) -> Response {
    let session = match session_for(&st, r.addr.as_deref(), r.session) {
        Ok(s) => s,
        Err(resp) => return *resp,
    };
    session.shared.auto.hold.fetch_add(1, Ordering::SeqCst);
    session.auto_pad(None);
    Json(json!({ "ok": true, "session": session.id })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controllers_merge_without_taking_each_others_place() {
        let page = ControllerState {
            buttons: button::CROSS,
            l2: 100,
            lx: -2000,
            ry: 500,
            touch: Some([10, 20]),
            ..Default::default()
        };
        let auto = ControllerState {
            buttons: button::DPAD_UP,
            l2: 50,
            r2: 255,
            lx: 1000,
            ry: -30000,
            ..Default::default()
        };
        let m = merge(&page, &auto);
        assert_eq!(m.buttons, button::CROSS | button::DPAD_UP);
        assert_eq!((m.l2, m.r2), (100, 255));
        assert_eq!((m.lx, m.ry), (-2000, -30000));
        assert_eq!(m.touch, Some([10, 20]));
        // The extremes do not overflow.
        let a = ControllerState {
            lx: i16::MIN,
            ..Default::default()
        };
        let b = ControllerState {
            lx: i16::MAX,
            ..Default::default()
        };
        assert_eq!(merge(&a, &b).lx, i16::MIN);
    }

    #[test]
    fn the_mix_lets_go_of_one_controller_only() {
        let mut mix = PadMix::default();
        let page = ControllerState {
            buttons: button::CIRCLE,
            l2: 128,
            ..Default::default()
        };
        assert_eq!(mix.set(false, Some(page)), page);
        let auto = ControllerState {
            buttons: button::OPTIONS,
            ..Default::default()
        };
        assert_eq!(
            mix.set(true, Some(auto)).buttons,
            button::CIRCLE | button::OPTIONS
        );
        assert_eq!(mix.set(true, None), page);
        assert_eq!(mix.set(false, None), ControllerState::default());
        assert_eq!(mix.peak_l2, 128);
    }

    #[test]
    fn inputs_parse_by_name_and_range() {
        let r = InputReq {
            buttons: vec!["Cross".into(), "up".into(), "share".into()],
            left: Some([1.0, -1.0]),
            r2: Some(0.5),
            duration_ms: Some(250),
            ..Default::default()
        };
        let (s, ms) = parse_input(&r).unwrap();
        assert_eq!(s.buttons, button::CROSS | button::DPAD_UP | button::SHARE);
        assert_eq!((s.lx, s.ly), (32767, -32767));
        assert_eq!(s.r2, 128);
        assert_eq!(ms, 250);
        assert_eq!(parse_input(&InputReq::default()).unwrap().1, 100);
        for bad in [
            InputReq {
                buttons: vec!["jump".into()],
                ..Default::default()
            },
            InputReq {
                left: Some([1.5, 0.0]),
                ..Default::default()
            },
            InputReq {
                l2: Some(-0.1),
                ..Default::default()
            },
            InputReq {
                r2: Some(f64::NAN),
                ..Default::default()
            },
            InputReq {
                duration_ms: Some(0),
                ..Default::default()
            },
            InputReq {
                duration_ms: Some(MAX_HOLD_MS + 1),
                ..Default::default()
            },
        ] {
            assert!(parse_input(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn button_names_go_both_ways() {
        let all = BUTTON_NAMES
            .iter()
            .fold(0, |acc, n| acc | button_bit(n).unwrap());
        assert_eq!(all, 0xffff);
        assert_eq!(button_names(all), BUTTON_NAMES.to_vec());
        assert_eq!(button_names(button::L1 | button::PS), vec!["l1", "ps"]);
    }

    #[test]
    fn a_page_answer_counts_only_for_the_request_asked() {
        let auto = AutoState::default();
        let (tx, mut rx) = oneshot::channel();
        *auto.pending.lock().unwrap() = Some(Pending {
            id: 7,
            viewer: 2,
            answer: tx,
        });
        let answer = |id: u64| {
            let meta = json!({ "id": id, "format": "png", "width": 4 }).to_string();
            let mut b = (meta.len() as u32).to_be_bytes().to_vec();
            b.extend_from_slice(meta.as_bytes());
            b.extend_from_slice(b"\x89PNG");
            Bytes::from(b)
        };
        // Another page, or another request: not taken.
        assert!(!auto.page_answered(3, answer(7)));
        assert!(!auto.page_answered(2, answer(8)));
        assert!(!auto.page_answered(2, Bytes::from_static(b"\0\0\0\x09{}")));
        assert!(auto.page_answered(2, answer(7)));
        let a = rx.try_recv().unwrap();
        assert_eq!(a.meta["width"], 4);
        assert_eq!(&a.image[..], b"\x89PNG");
        // The page leaving drops what it was asked.
        let (tx, _rx) = oneshot::channel();
        *auto.pending.lock().unwrap() = Some(Pending {
            id: 9,
            viewer: 5,
            answer: tx,
        });
        auto.viewer_gone(5);
        assert!(auto.pending.lock().unwrap().is_none());
    }
}
