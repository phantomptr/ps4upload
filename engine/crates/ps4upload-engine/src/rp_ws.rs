// SPDX-License-Identifier: AGPL-3.0-only
// Ported (trimmed) from PS5Upload's engine (rp_stream_api.rs), which carries the AGPL-3.0-only
// Remote Play streaming code. Licensed under the GNU AGPL v3.0 (LICENSES/AGPL-3.0.txt).
//! Remote Play over a WebSocket: `GET /api/ps4/rp/ws?addr=` attaches a page to the session that
//! `POST /api/ps4/rp/start` opened with that PS4.
//!
//! Engine → page:
//!
//! * binary records, `[u8 kind][u8 flags][u64 BE engine µs][payload]` (a 10-byte header):
//!   kind 0 = the video header (Annex-B SPS/PPS), 1 = one H.264 access unit (Annex-B; flags bit 0
//!   = a keyframe), 3 = the 14-byte audio header (channels, bits, rate BE, frame size BE),
//!   4 = one Opus packet. The time is when the engine had it, counted from the session's start.
//! * text JSON: `{"stage": "idle"|"starting"|"waking"|"streaming"|"ending", "error"?}`,
//!   `{"rumble": [strong, weak]}` (0-255), `{"light": [r, g, b]}`, `{"stats": {...}}` once a
//!   second, `{"pong": t}`.
//!
//! Page → engine: text JSON `{"pad": {buttons, l2, r2, lx, ly, rx, ry, touch?}}`,
//! `{"keyframe": true}`, `{"stop": true}`, `{"ping": t}`; or binary pad state, 20 bytes:
//! `['P'][u32 LE buttons][u8 l2][u8 r2][i16 LE lx, ly, rx, ry][u8 touching][u16 LE x][u16 LE y]`.
//!
//! The session belongs to the engine, not to the socket: a page that leaves only detaches (the
//! pad is let go). Not tried on a PS4 yet.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::SinkExt;
use ps4upload_rp::{ControllerState, Progress, StreamSink};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::rp::AddrArg;
use crate::{api_err, AppState};

pub const KIND_VIDEO_HEADER: u8 = 0;
pub const KIND_VIDEO: u8 = 1;
pub const KIND_AUDIO_HEADER: u8 = 3;
pub const KIND_AUDIO: u8 = 4;
pub const FLAG_KEYFRAME: u8 = 1;
/// The binary record's header: kind, flags, time.
pub const RECORD_HEADER: usize = 10;
/// The binary pad state's first byte and length.
pub const PAD_TAG: u8 = b'P';
pub const PAD_LEN: usize = 20;

/// Where a session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Starting,
    Streaming,
    Ending,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Starting => "starting",
            Phase::Streaming => "streaming",
            Phase::Ending => "ending",
        }
    }
}

/// What goes out to the pages.
#[derive(Debug, Clone)]
pub enum Out {
    Bin(Bytes),
    Text(String),
    /// The last word: the session is over (idle), with its error.
    End(String),
}

/// What the stream thread and the pages share.
pub struct Shared {
    phase: Mutex<Phase>,
    error: Mutex<Option<String>>,
    tx: broadcast::Sender<Out>,
    video_header: Mutex<Option<Bytes>>,
    audio_header: Mutex<Option<Bytes>>,
    keyframe: AtomicBool,
    stop: AtomicBool,
    t0: Instant,
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub fn new() -> Self {
        Shared {
            phase: Mutex::new(Phase::Starting),
            error: Mutex::new(None),
            tx: broadcast::channel(512).0,
            video_header: Mutex::new(None),
            audio_header: Mutex::new(None),
            keyframe: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            t0: Instant::now(),
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().map(|p| *p).unwrap_or(Phase::Idle)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }

    fn stage_text(&self) -> String {
        let mut v = json!({ "stage": self.phase().as_str() });
        if let Some(e) = self.error() {
            v["error"] = json!(e);
        }
        v.to_string()
    }

    fn set_phase(&self, p: Phase) {
        if let Ok(mut g) = self.phase.lock() {
            if *g == p {
                return;
            }
            *g = p;
        }
        let t = self.stage_text();
        let _ = self.tx.send(if p == Phase::Idle {
            Out::End(t)
        } else {
            Out::Text(t)
        });
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.set_phase(Phase::Ending);
    }

    pub fn stop_requested(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The stream thread is done: idle, with what went wrong.
    pub fn finish(&self, error: Option<String>) {
        if let Ok(mut e) = self.error.lock() {
            *e = error;
        }
        self.set_phase(Phase::Idle);
    }

    fn micros(&self) -> u64 {
        self.t0.elapsed().as_micros() as u64
    }

    fn send_text(&self, v: Value) {
        let _ = self.tx.send(Out::Text(v.to_string()));
    }
}

/// One binary record: `[kind][flags][u64 BE µs][payload]`.
pub fn record(kind: u8, flags: u8, micros: u64, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(RECORD_HEADER + payload.len());
    v.push(kind);
    v.push(flags);
    v.extend_from_slice(&micros.to_be_bytes());
    v.extend_from_slice(payload);
    v
}

/// True when an Annex-B H.264 access unit holds an IDR picture (the decoder can start there).
pub fn is_keyframe(au: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 < au.len() {
        if au[i] == 0 && au[i + 1] == 0 && au[i + 2] == 1 {
            match au[i + 3] & 0x1f {
                5 => return true,
                1 => return false,
                _ => {}
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    false
}

/// A 20-byte binary pad state (see the module notes), or None.
pub fn parse_pad_binary(b: &[u8]) -> Option<ControllerState> {
    if b.len() != PAD_LEN || b[0] != PAD_TAG {
        return None;
    }
    let u16le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let i16le = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
    Some(ControllerState {
        buttons: u32::from_le_bytes([b[1], b[2], b[3], b[4]]),
        l2: b[5],
        r2: b[6],
        lx: i16le(7),
        ly: i16le(9),
        rx: i16le(11),
        ry: i16le(13),
        touch: (b[15] != 0).then(|| [u16le(16), u16le(18)]),
        turbo: 0,
    })
}

/// What a page sent as text.
#[derive(Debug, PartialEq)]
pub enum ClientMsg {
    Pad(ControllerState),
    Keyframe,
    Stop,
    Ping(Value),
}

/// A page's text message, or None when it is nothing we know.
pub fn parse_client_text(s: &str) -> Option<ClientMsg> {
    let v: Value = serde_json::from_str(s).ok()?;
    if let Some(p) = v.get("pad") {
        return serde_json::from_value::<ControllerState>(p.clone())
            .ok()
            .map(|mut st| {
                st.turbo = 0;
                ClientMsg::Pad(st)
            });
    }
    if v.get("keyframe") == Some(&Value::Bool(true)) {
        return Some(ClientMsg::Keyframe);
    }
    if v.get("stop") == Some(&Value::Bool(true)) {
        return Some(ClientMsg::Stop);
    }
    v.get("ping").map(|t| ClientMsg::Ping(t.clone()))
}

/// A browser page may attach only from the app's own origins; a client with no Origin (not a
/// browser) may too, since the API is on loopback.
pub fn origin_ok(headers: &HeaderMap) -> bool {
    match headers.get(header::ORIGIN).map(|o| o.to_str()) {
        None => true,
        Some(Ok(o)) => crate::ALLOWED_ORIGINS.contains(&o),
        Some(Err(_)) => false,
    }
}

/// The stream's output, into [`Shared`]; the pad queue in.
pub struct WsSink {
    shared: Arc<Shared>,
    input: mpsc::Receiver<ControllerState>,
}

impl WsSink {
    pub fn new(shared: Arc<Shared>, input: mpsc::Receiver<ControllerState>) -> Self {
        WsSink { shared, input }
    }
}

impl StreamSink for WsSink {
    fn progress(&mut self, p: Progress) {
        match p {
            Progress::Waking => self.shared.send_text(json!({ "stage": "waking" })),
            Progress::FirstFrame(_) => self.shared.set_phase(Phase::Streaming),
            Progress::Stats(s) => self.shared.send_text(json!({ "stats": s })),
            _ => {}
        }
    }

    fn video(&mut self, au: &[u8], header: bool) -> bool {
        let t = self.shared.micros();
        if header {
            let b = Bytes::from(record(KIND_VIDEO_HEADER, 0, t, au));
            if let Ok(mut h) = self.shared.video_header.lock() {
                *h = Some(b.clone());
            }
            let _ = self.shared.tx.send(Out::Bin(b));
            return true;
        }
        if self.shared.phase() == Phase::Starting {
            self.shared.set_phase(Phase::Streaming);
        }
        let flags = if is_keyframe(au) { FLAG_KEYFRAME } else { 0 };
        let _ = self
            .shared
            .tx
            .send(Out::Bin(Bytes::from(record(KIND_VIDEO, flags, t, au))));
        true
    }

    fn audio(&mut self, frame: &[u8], header: bool) -> bool {
        let t = self.shared.micros();
        if header {
            let b = Bytes::from(record(KIND_AUDIO_HEADER, 0, t, frame));
            if let Ok(mut h) = self.shared.audio_header.lock() {
                *h = Some(b.clone());
            }
            let _ = self.shared.tx.send(Out::Bin(b));
        } else if frame.len() > 2 {
            // The frame index (u16 BE) first, then one Opus packet: the page needs only the packet.
            let _ =
                self.shared
                    .tx
                    .send(Out::Bin(Bytes::from(record(KIND_AUDIO, 0, t, &frame[2..]))));
        }
        true
    }

    fn input(&mut self) -> Option<ControllerState> {
        self.input.try_recv().ok()
    }

    fn rumble(&mut self, left: u8, right: u8) {
        self.shared.send_text(json!({ "rumble": [left, right] }));
    }

    fn light_bar(&mut self, rgb: [u8; 3]) {
        self.shared.send_text(json!({ "light": rgb }));
    }

    fn stopped(&mut self) -> bool {
        self.shared.stop_requested()
    }

    fn wants_keyframe(&mut self) -> bool {
        self.shared.keyframe.swap(false, Ordering::Relaxed)
    }
}

/// `GET /api/ps4/rp/ws?addr=`: attach to the session with that PS4 (see the module notes).
pub async fn ws(
    State(st): State<AppState>,
    Query(q): Query<AddrArg>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !origin_ok(&headers) {
        return api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "only the app may open Remote Play",
        );
    }
    let addr = match crate::rp::addr_of(q) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let session = st.rp.get(&addr);
    upgrade
        .on_upgrade(move |socket| attach(socket, session))
        .into_response()
}

async fn attach(mut socket: WebSocket, session: Option<Arc<crate::rp::Session>>) {
    let Some(session) = session.clone().filter(|s| s.shared.phase() != Phase::Idle) else {
        let msg = match session {
            Some(s) => s.shared.stage_text(),
            None => json!({ "stage": "idle" }).to_string(),
        };
        let _ = socket.send(Message::Text(msg.into())).await;
        let _ = socket.close().await;
        return;
    };
    let shared = session.shared.clone();
    let mut rx = shared.tx.subscribe();
    // Where it is, then the headers a decoder needs, then a keyframe to start from.
    let mut first = vec![Out::Text(shared.stage_text())];
    for h in [&shared.video_header, &shared.audio_header] {
        if let Some(b) = h.lock().ok().and_then(|g| g.clone()) {
            first.push(Out::Bin(b));
        }
    }
    shared.keyframe.store(true, Ordering::Relaxed);
    for o in first {
        if send(&mut socket, o).await.is_err() {
            return;
        }
    }
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Ok(o) => {
                    let idle = matches!(o, Out::End(_));
                    if send(&mut socket, o).await.is_err() || idle {
                        break;
                    }
                }
                // This page fell behind: skip to a fresh keyframe.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    shared.keyframe.store(true, Ordering::Relaxed);
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Text(t))) => match parse_client_text(t.as_str()) {
                    Some(ClientMsg::Pad(p)) => {
                        session.input(p);
                    }
                    Some(ClientMsg::Keyframe) => shared.keyframe.store(true, Ordering::Relaxed),
                    Some(ClientMsg::Stop) => {
                        session.stop();
                    }
                    Some(ClientMsg::Ping(t)) => {
                        let pong = json!({ "pong": t }).to_string();
                        if socket.send(Message::Text(pong.into())).await.is_err() {
                            break;
                        }
                    }
                    None => {}
                },
                Some(Ok(Message::Binary(b))) => {
                    if let Some(p) = parse_pad_binary(&b) {
                        session.input(p);
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            },
        }
    }
    // The page left: let go of the pad so nothing stays held on the console.
    session.input(ControllerState::default());
    let _ = socket.close().await;
}

async fn send(socket: &mut WebSocket, o: Out) -> Result<(), axum::Error> {
    match o {
        Out::Bin(b) => socket.send(Message::Binary(b)).await,
        Out::Text(t) | Out::End(t) => socket.send(Message::Text(t.into())).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_kind_flags_time_payload() {
        let r = record(KIND_VIDEO, FLAG_KEYFRAME, 0x0102_0304_0506_0708, &[9, 9]);
        assert_eq!(r, [1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9]);
        assert_eq!(record(KIND_AUDIO, 0, 0, &[]).len(), RECORD_HEADER);
    }

    #[test]
    fn keyframes_are_idr_access_units() {
        // SPS, PPS, IDR slice.
        let idr = [0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3];
        assert!(is_keyframe(&idr));
        // An access unit delimiter, then a non-IDR slice.
        let p = [0, 0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x41, 3];
        assert!(!is_keyframe(&p));
        assert!(!is_keyframe(&[]));
    }

    #[test]
    fn a_binary_pad_state_reads_back() {
        let mut b = vec![PAD_TAG];
        b.extend_from_slice(&(1u32 | 1 << 15).to_le_bytes());
        b.extend_from_slice(&[200, 10]);
        for v in [-32768i16, 32767, 0, -5] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(1);
        b.extend_from_slice(&1919u16.to_le_bytes());
        b.extend_from_slice(&941u16.to_le_bytes());
        let p = parse_pad_binary(&b).unwrap();
        assert_eq!(p.buttons, 1 | 1 << 15);
        assert_eq!((p.l2, p.r2), (200, 10));
        assert_eq!((p.lx, p.ly, p.rx, p.ry), (-32768, 32767, 0, -5));
        assert_eq!(p.touch, Some([1919, 941]));
        b[15] = 0;
        assert_eq!(parse_pad_binary(&b).unwrap().touch, None);
        assert!(parse_pad_binary(&b[..19]).is_none());
        b[0] = b'Q';
        assert!(parse_pad_binary(&b).is_none());
    }

    #[test]
    fn page_messages_parse() {
        assert_eq!(
            parse_client_text(r#"{"pad":{"buttons":3,"l2":255,"lx":-100,"turbo":9}}"#),
            Some(ClientMsg::Pad(ControllerState {
                buttons: 3,
                l2: 255,
                lx: -100,
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_client_text(r#"{"keyframe":true}"#),
            Some(ClientMsg::Keyframe)
        );
        assert_eq!(parse_client_text(r#"{"stop":true}"#), Some(ClientMsg::Stop));
        assert_eq!(
            parse_client_text(r#"{"ping":12.5}"#),
            Some(ClientMsg::Ping(json!(12.5)))
        );
        assert_eq!(parse_client_text("{}"), None);
        assert_eq!(parse_client_text("not json"), None);
        assert_eq!(parse_client_text(r#"{"pad":{"lx":99999}}"#), None);
    }

    #[test]
    fn only_the_apps_pages_may_attach() {
        let mut h = HeaderMap::new();
        assert!(origin_ok(&h));
        h.insert(header::ORIGIN, "tauri://localhost".parse().unwrap());
        assert!(origin_ok(&h));
        h.insert(header::ORIGIN, "https://example.com".parse().unwrap());
        assert!(!origin_ok(&h));
    }

    #[test]
    fn the_sink_frames_video_and_audio_and_tracks_the_phase() {
        let shared = Arc::new(Shared::new());
        let mut rx = shared.tx.subscribe();
        let (_tx, inrx) = mpsc::channel();
        let mut sink = WsSink::new(shared.clone(), inrx);
        assert!(sink.video(&[0, 0, 1, 0x67, 1], true));
        assert_eq!(shared.phase(), Phase::Starting);
        assert!(sink.video(&[0, 0, 1, 0x65, 1], false));
        assert_eq!(shared.phase(), Phase::Streaming);
        assert!(sink.audio(&[0, 7, 0xfc, 0xff], false));
        let Out::Bin(h) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((h[0], h[1]), (KIND_VIDEO_HEADER, 0));
        let Out::Text(t) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(t, r#"{"stage":"streaming"}"#);
        let Out::Bin(v) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((v[0], v[1]), (KIND_VIDEO, FLAG_KEYFRAME));
        let Out::Bin(a) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(&a[..2], &[KIND_AUDIO, 0]);
        assert_eq!(&a[RECORD_HEADER..], &[0xfc, 0xff]);
        shared.request_stop();
        assert!(sink.stopped());
        shared.finish(Some("x".into()));
        assert_eq!(shared.phase(), Phase::Idle);
        assert_eq!(shared.error().as_deref(), Some("x"));
    }
}
