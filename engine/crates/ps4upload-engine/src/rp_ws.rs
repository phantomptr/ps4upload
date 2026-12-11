// SPDX-License-Identifier: AGPL-3.0-only
// Ported (trimmed) from PS5Upload's engine (rp_stream_api.rs, rp_keyboard.rs), which carries the
// AGPL-3.0-only Remote Play streaming code. Licensed under the GNU AGPL v3.0
// (LICENSES/AGPL-3.0.txt).
//! Remote Play over a WebSocket: `GET /api/ps4/rp/ws?addr=` attaches a page to the session that
//! `POST /api/ps4/rp/start` opened with that PS4.
//!
//! Engine → page:
//!
//! * binary records, `[u8 kind][u8 flags][u64 BE engine µs][payload]` (a 10-byte header):
//!   kind 0 = the video header (Annex-B SPS/PPS), 1 = one H.264 access unit (Annex-B; flags bit 0
//!   = a keyframe), 3 = the 14-byte audio header (channels, bits, rate BE, frame size BE),
//!   4 = one Opus packet. The time is when the engine had it, counted from the session's start.
//! * text JSON: `{"stage": "idle"|"starting"|"waking"|"passcode"|"streaming"|"ending", "error"?}`
//!   (`passcode` adds `"retry": bool, "wait_s": n`: the PS4 asks for the user's sign-in passcode
//!   before it starts the session, `retry` when the last one was wrong), `{"rumble": [strong,
//!   weak]}` (0-255), `{"light": [r, g, b]}`, `{"stats": {...}}` once a second, `{"pong": t}`,
//!   the PS4's on-screen keyboard (`{"keyboard": {"open": true, "text"}}` when it opens,
//!   `{"keyboard": {"text"}}` when its text changed, `{"keyboard": {"open": false}}` when it
//!   closed), and a request for the picture the page shows (`{"snapshot": {"id", "format",
//!   "max_width"?, "after_seq"?, "wait_ms"?}}`, rp_auto.rs).
//!
//! Page → engine: text JSON `{"pad": {buttons, l2, r2, lx, ly, rx, ry, touch?}}`,
//! `{"keyframe": true}`, `{"stop": true}`, `{"ping": t}`, `{"passcode": "1234"}` or
//! `{"passcode_cancel": true}` (only while the PS4 asks; passed on, never kept or logged),
//! `{"keyboard_text": "…"}`, `{"keyboard_accept": true}`, `{"keyboard_reject": true}`,
//! `{"mic": true|false}` (a session started with `mic: true`), `{"replay_s": 15|30|60|0}`
//! (instant replay on with that window, or off: rp_replay.rs); binary `['M'][one Opus packet]`
//! (the microphone: 48 kHz stereo, 10 ms frames, 40-byte packets); binary pad
//! state, 20 bytes: `['P'][u32 LE buttons][u8 l2][u8 r2][i16 LE lx, ly, rx, ry][u8 touching]
//! [u16 LE x][u16 LE y]`, or 48 with the controller's motion after it: `[i32 LE gyro x, y, z
//! (mrad/s)][i32 LE accel x, y, z (thousandths of g)][u32 LE time (µs)]`; or binary `[9][u32 BE meta length][meta JSON][image]`, the answer to a
//! snapshot request (rp_auto.rs).
//!
//! The session belongs to the engine, not to the socket: a page that leaves only detaches (the
//! pad is let go). The same records also feed the engine's own readers (Go live): see
//! [`Shared::subscribe`]. Not tried on a PS4 yet.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use futures_util::SinkExt;
use ps4upload_rp::rp_stream::feedback::MotionSample;
use ps4upload_rp::rp_stream::{
    valid_passcode, KeyboardEvent, KeyboardInput, MicInput, Passcode, PASSCODE_WAIT,
};
use ps4upload_rp::{ControllerState, LiveStats, Progress, StreamSink};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc as tmpsc};

use crate::rp::AddrArg;
use crate::AppState;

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
/// The binary pad state with the controller's motion sensors after it.
pub const PAD_LEN_MOTION: usize = PAD_LEN + 28;
/// Page → engine binary kind: the picture a snapshot request asked for (rp_auto.rs).
pub const KIND_SNAPSHOT: u8 = 9;
/// Keyboard requests from pages and the API waiting for the stream thread.
const KEYBOARD_QUEUE: usize = 64;
/// The most text taken for the PS4's keyboard at once.
pub const MAX_KEYBOARD_TEXT: usize = 16 * 1024;
/// Messages waiting for one page beside the stream (snapshot requests).
const VIEWER_QUEUE: usize = 8;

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
    /// Frames were lost: the ones after them are damaged until the next keyframe. Only for the
    /// engine's own readers ([`Shared::subscribe`]); pages are not sent it.
    Lost,
}

/// A page attached to the session, and its own queue (snapshot requests).
struct Viewer {
    id: u64,
    ctl: tmpsc::Sender<String>,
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
    /// While the PS4 waits for the user's passcode: whether the last one was wrong.
    passcode_ask: Mutex<Option<bool>>,
    passcode_answer: Mutex<Option<Passcode>>,
    /// The session was set up for the PS4's on-screen keyboard.
    keyboard_on: AtomicBool,
    /// The PS4's keyboard is open, with this text as last known.
    keyboard_open: Mutex<Option<String>>,
    keyboard_input: Mutex<VecDeque<KeyboardInput>>,
    /// The session was set up for the microphone (StreamConfig::mic).
    mic_on: AtomicBool,
    /// The page's microphone: on/off and Opus packets, oldest first.
    mic_input: Mutex<VecDeque<MicInput>>,
    /// The last second of the stream.
    stats: Mutex<Option<LiveStats>>,
    /// Video and audio frames since the start.
    frames: AtomicU64,
    audio_frames: AtomicU64,
    viewers: Mutex<Vec<Viewer>>,
    next_viewer: AtomicU64,
    /// Snapshots and held input from a script or an agent (rp_auto.rs).
    pub(crate) auto: crate::rp_auto::AutoState,
    /// Instant replay's frames, while it is on (rp_replay.rs).
    replay: Mutex<Option<crate::rp_replay::Replay>>,
}

/// A replay's video header, audio header and frames, ready to encode.
pub type ReplayParts = (Vec<u8>, Option<Vec<u8>>, Vec<crate::rp_replay::Frame>);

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
            passcode_ask: Mutex::new(None),
            passcode_answer: Mutex::new(None),
            keyboard_on: AtomicBool::new(false),
            keyboard_open: Mutex::new(None),
            keyboard_input: Mutex::new(VecDeque::new()),
            mic_on: AtomicBool::new(false),
            mic_input: Mutex::new(VecDeque::new()),
            stats: Mutex::new(None),
            frames: AtomicU64::new(0),
            audio_frames: AtomicU64::new(0),
            viewers: Mutex::new(Vec::new()),
            next_viewer: AtomicU64::new(1),
            auto: crate::rp_auto::AutoState::default(),
            replay: Mutex::new(None),
        }
    }

    /// Instant replay on (with that window, snapped to 15, 30 or 60 s) or off (None or 0); a
    /// new window starts over.
    pub fn set_replay(&self, seconds: Option<u64>) {
        let want = crate::rp_replay::window_s(seconds);
        if let Ok(mut g) = self.replay.lock() {
            if g.as_ref().map(|r| r.window_s()) != want {
                *g = want.map(crate::rp_replay::Replay::new);
            }
        }
        if want.is_some() {
            self.ask_keyframe();
        }
    }

    /// The replay's window in seconds, while it is on.
    pub fn replay_s(&self) -> Option<u64> {
        self.replay
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.window_s()))
    }

    /// What the replay needs to be saved: both headers (without their record header) and the
    /// frames (shared handles: no copy under the lock the stream thread needs). None while it is
    /// off, before the video header, or before the first keyframe.
    pub fn replay_parts(&self) -> Option<ReplayParts> {
        let (vh, ah) = self.headers();
        let vh = vh?.get(RECORD_HEADER..)?.to_vec();
        let ah = ah.and_then(|a| a.get(RECORD_HEADER..).map(<[u8]>::to_vec));
        let g = self.replay.lock().ok()?;
        let frames: Vec<crate::rp_replay::Frame> = g.as_ref()?.frames().cloned().collect();
        if frames.is_empty() {
            return None;
        }
        Some((vh, ah, frames))
    }

    fn replay_push(&self, kind: u8, t: u64, key: bool, record: &Bytes) {
        if let Ok(mut g) = self.replay.lock() {
            if let Some(r) = g.as_mut() {
                r.push(kind, t, key, record.slice(RECORD_HEADER..));
            }
        }
    }

    /// Instant replay needs a keyframe every few seconds (a clip can only start at one).
    fn replay_wants_keyframe(&self) -> bool {
        let now = self.micros();
        self.replay
            .lock()
            .ok()
            .is_some_and(|g| g.as_ref().is_some_and(|r| r.wants_keyframe(now)))
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().map(|p| *p).unwrap_or(Phase::Idle)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }

    /// The engine's own readers (Go live): every record the pages get, plus [`Out::Lost`]. A
    /// reader that falls behind sees `Lagged` and should wait for a keyframe
    /// ([`Self::ask_keyframe`]).
    pub fn subscribe(&self) -> broadcast::Receiver<Out> {
        self.tx.subscribe()
    }

    /// The video and audio header records (as the pages get them), once the PS4 sent them.
    pub fn headers(&self) -> (Option<Bytes>, Option<Bytes>) {
        (
            self.video_header.lock().ok().and_then(|g| g.clone()),
            self.audio_header.lock().ok().and_then(|g| g.clone()),
        )
    }

    /// Ask the PS4 for a keyframe (the stream thread asks at most every 500 ms).
    pub fn ask_keyframe(&self) {
        self.keyframe.store(true, Ordering::Relaxed);
    }

    /// The last second of the stream, once one has gone by.
    pub fn stats(&self) -> Option<LiveStats> {
        self.stats.lock().ok().and_then(|g| *g)
    }

    /// Video and audio frames since the start.
    pub fn frame_counts(&self) -> (u64, u64) {
        (
            self.frames.load(Ordering::Relaxed),
            self.audio_frames.load(Ordering::Relaxed),
        )
    }

    /// The PS4 waits for the passcode (`Some(retry)`), or not.
    pub fn passcode_asked(&self) -> Option<bool> {
        self.passcode_ask.lock().ok().and_then(|g| *g)
    }

    fn passcode_text(retry: bool) -> String {
        json!({ "stage": "passcode", "retry": retry, "wait_s": PASSCODE_WAIT.as_secs() })
            .to_string()
    }

    /// The PS4 asks for the passcode: tell every page (and any page that attaches meanwhile).
    pub fn ask_passcode(&self, retry: bool) {
        ps4upload_core::clog!(
            Info,
            crate::rp::LOG,
            "the PS4 asks for the user's passcode (again: {retry})"
        );
        if let Ok(mut a) = self.passcode_answer.lock() {
            *a = None;
        }
        if let Ok(mut q) = self.passcode_ask.lock() {
            *q = Some(retry);
        }
        let _ = self.tx.send(Out::Text(Self::passcode_text(retry)));
    }

    /// An answer from a page or the API. Kept only while a passcode is asked for, and only four
    /// digits (or a cancel). Never logged.
    pub fn answer_passcode(&self, answer: Passcode) -> bool {
        if let Passcode::Digits(d) = &answer {
            if !valid_passcode(d) {
                return false;
            }
        }
        let asked = self
            .passcode_ask
            .lock()
            .map(|q| q.is_some())
            .unwrap_or(false);
        if !asked {
            return false;
        }
        match self.passcode_answer.lock() {
            Ok(mut a) => {
                *a = Some(answer);
                true
            }
            Err(_) => false,
        }
    }

    /// The answer for the stream thread, once.
    fn take_passcode(&self) -> Option<Passcode> {
        let a = self.passcode_answer.lock().ok()?.take()?;
        if let Ok(mut q) = self.passcode_ask.lock() {
            *q = None;
        }
        // The pages go back to "starting" until the PS4's verdict.
        self.send_text(json!({ "stage": "starting" }));
        Some(a)
    }

    /// Typing into the PS4's keyboard for this session (set before the stream starts).
    pub fn enable_keyboard(&self, on: bool) {
        self.keyboard_on.store(on, Ordering::Relaxed);
    }

    pub fn keyboard_enabled(&self) -> bool {
        self.keyboard_on.load(Ordering::Relaxed)
    }

    /// The session was set up for the microphone.
    pub fn enable_mic(&self, on: bool) {
        self.mic_on.store(on, Ordering::Relaxed);
    }

    pub fn mic_enabled(&self) -> bool {
        self.mic_on.load(Ordering::Relaxed)
    }

    /// The page's microphone, for the stream thread. Dropped when the session was started
    /// without it; the oldest frames go first when the stream falls behind (a second's worth).
    pub fn mic_send(&self, input: MicInput) -> bool {
        if !self.mic_enabled() {
            return false;
        }
        let Ok(mut q) = self.mic_input.lock() else {
            return false;
        };
        // Only audio is dropped to keep up, oldest first: an on or off always gets through.
        if matches!(input, MicInput::Frame(_)) {
            while q.iter().filter(|m| matches!(m, MicInput::Frame(_))).count() >= MIC_QUEUE {
                let Some(i) = q.iter().position(|m| matches!(m, MicInput::Frame(_))) else {
                    break;
                };
                q.remove(i);
            }
        }
        q.push_back(input);
        true
    }

    /// The PS4's keyboard text, while it is open.
    pub fn keyboard_open(&self) -> Option<String> {
        self.keyboard_open.lock().ok().and_then(|g| g.clone())
    }

    /// What a page or the API typed, for the stream thread. False when the session was not set up
    /// for it, the text is too long, or the queue is full.
    pub fn keyboard_send(&self, input: KeyboardInput) -> bool {
        if !self.keyboard_enabled() {
            return false;
        }
        if matches!(&input, KeyboardInput::Text(t) if t.len() > MAX_KEYBOARD_TEXT) {
            return false;
        }
        let Ok(mut q) = self.keyboard_input.lock() else {
            return false;
        };
        // The whole text each time: a newer text replaces one still waiting.
        if let (KeyboardInput::Text(_), Some(KeyboardInput::Text(_))) = (&input, q.back()) {
            q.pop_back();
        }
        if q.len() >= KEYBOARD_QUEUE {
            return false;
        }
        q.push_back(input);
        true
    }

    fn keyboard_event(&self, ev: KeyboardEvent) {
        let v = {
            let mut open = self.keyboard_open.lock().unwrap_or_else(|e| e.into_inner());
            match ev {
                KeyboardEvent::Open(t) => {
                    *open = Some(t.clone());
                    json!({ "keyboard": { "open": true, "text": t } })
                }
                KeyboardEvent::Text(t) => {
                    if let Some(o) = open.as_mut() {
                        o.clone_from(&t);
                    }
                    json!({ "keyboard": { "text": t } })
                }
                KeyboardEvent::Closed => {
                    *open = None;
                    json!({ "keyboard": { "open": false } })
                }
            }
        };
        self.send_text(v);
    }

    /// A page attached: its id and its own queue.
    pub(crate) fn add_viewer(&self) -> (u64, tmpsc::Receiver<String>) {
        let id = self.next_viewer.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = tmpsc::channel(VIEWER_QUEUE);
        if let Ok(mut v) = self.viewers.lock() {
            v.push(Viewer { id, ctl: tx });
        }
        (id, rx)
    }

    pub(crate) fn remove_viewer(&self, id: u64) {
        if let Ok(mut v) = self.viewers.lock() {
            v.retain(|x| x.id != id);
        }
        self.auto.viewer_gone(id);
    }

    /// Pages attached now.
    pub fn viewer_count(&self) -> usize {
        self.viewers.lock().map(|v| v.len()).unwrap_or(0)
    }

    /// The page that attached last, the one a snapshot is asked of: its id and queue.
    pub(crate) fn last_viewer(&self) -> Option<(u64, tmpsc::Sender<String>)> {
        let v = self.viewers.lock().ok()?;
        v.last().map(|x| (x.id, x.ctl.clone()))
    }

    fn stage_text(&self) -> String {
        if let (Some(retry), Phase::Starting) = (self.passcode_asked(), self.phase()) {
            return Self::passcode_text(retry);
        }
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
        if let Ok(mut q) = self.passcode_ask.lock() {
            *q = None;
        }
        if let Ok(mut a) = self.passcode_answer.lock() {
            *a = None;
        }
        if let Ok(mut k) = self.keyboard_open.lock() {
            *k = None;
        }
        self.set_phase(Phase::Idle);
    }

    fn micros(&self) -> u64 {
        self.t0.elapsed().as_micros() as u64
    }

    pub(crate) fn send_text(&self, v: Value) {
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

/// A 20-byte binary pad state, or 48 with motion (see the module notes), or None.
pub fn parse_pad_binary(b: &[u8]) -> Option<ControllerState> {
    if !(b.len() == PAD_LEN || b.len() == PAD_LEN_MOTION) || b[0] != PAD_TAG {
        return None;
    }
    let u16le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let i16le = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
    let u32le = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let i32le = |i: usize| u32le(i) as i32;
    let motion = (b.len() == PAD_LEN_MOTION).then(|| MotionSample {
        gyro: [i32le(20), i32le(24), i32le(28)],
        accel: [i32le(32), i32le(36), i32le(40)],
        t: u32le(44),
    });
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
        motion,
    })
}

/// A passcode as a page sent it: never printed, not even in a debug dump.
#[derive(PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// What a page sent as text.
#[derive(Debug, PartialEq)]
pub enum ClientMsg {
    Pad(ControllerState),
    Keyframe,
    /// Stop the session; true when the page confirmed it with friends playing
    /// (`"confirm_friends": true`, together_guard.rs).
    Stop(bool),
    Ping(Value),
    /// The four digits, or None: the user cancelled.
    Passcode(Option<Secret>),
    Keyboard(KeyboardInput),
    /// The page's microphone on or off.
    Mic(bool),
    /// Instant replay on with this window (s), or off (0 or null).
    Replay(Option<u64>),
}

/// Mic packets waiting at most: 100 × 10 ms.
const MIC_QUEUE: usize = 100;
/// A binary mic record: `['M'][one Opus packet]`.
pub const KIND_MIC: u8 = b'M';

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
        let confirm = v.get("confirm_friends") == Some(&Value::Bool(true));
        return Some(ClientMsg::Stop(confirm));
    }
    if let Some(p) = v.get("passcode").and_then(Value::as_str) {
        return Some(ClientMsg::Passcode(Some(Secret(p.to_string()))));
    }
    if v.get("passcode_cancel") == Some(&Value::Bool(true)) {
        return Some(ClientMsg::Passcode(None));
    }
    if let Some(t) = v.get("keyboard_text").and_then(Value::as_str) {
        return Some(ClientMsg::Keyboard(KeyboardInput::Text(t.to_string())));
    }
    if v.get("keyboard_accept") == Some(&Value::Bool(true)) {
        return Some(ClientMsg::Keyboard(KeyboardInput::Accept));
    }
    if v.get("keyboard_reject") == Some(&Value::Bool(true)) {
        return Some(ClientMsg::Keyboard(KeyboardInput::Reject));
    }
    if let Some(on) = v.get("mic").and_then(Value::as_bool) {
        return Some(ClientMsg::Mic(on));
    }
    if let Some(s) = v.get("replay_s") {
        return Some(ClientMsg::Replay(s.as_u64()));
    }
    v.get("ping").map(|t| ClientMsg::Ping(t.clone()))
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
            Progress::Stats(s) => {
                if let Ok(mut g) = self.shared.stats.lock() {
                    *g = Some(s);
                }
                self.shared.send_text(json!({ "stats": s }));
            }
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
        self.shared.frames.fetch_add(1, Ordering::Relaxed);
        let key = is_keyframe(au);
        let flags = if key { FLAG_KEYFRAME } else { 0 };
        let b = Bytes::from(record(KIND_VIDEO, flags, t, au));
        self.shared
            .replay_push(crate::rp_replay::KIND_VIDEO, t, key, &b);
        let _ = self.shared.tx.send(Out::Bin(b));
        true
    }

    fn video_lost(&mut self, _from: u16, _to: u16) {
        let _ = self.shared.tx.send(Out::Lost);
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
            self.shared.audio_frames.fetch_add(1, Ordering::Relaxed);
            let b = Bytes::from(record(KIND_AUDIO, 0, t, &frame[2..]));
            self.shared
                .replay_push(crate::rp_replay::KIND_AUDIO, t, false, &b);
            let _ = self.shared.tx.send(Out::Bin(b));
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
        self.shared.keyframe.swap(false, Ordering::Relaxed) || self.shared.replay_wants_keyframe()
    }

    fn keyboard(&mut self, ev: KeyboardEvent) {
        self.shared.keyboard_event(ev);
    }

    fn mic(&mut self) -> Option<MicInput> {
        self.shared.mic_input.lock().ok()?.pop_front()
    }

    fn keyboard_input(&mut self) -> Option<KeyboardInput> {
        self.shared.keyboard_input.lock().ok()?.pop_front()
    }

    fn passcode_needed(&mut self, retry: bool) {
        self.shared.ask_passcode(retry);
    }

    fn passcode(&mut self) -> Option<Passcode> {
        self.shared.take_passcode()
    }
}

/// `GET /api/ps4/rp/ws?addr=`: attach to the session with that PS4 (see the module notes). From
/// a browser: the app's pages and the engine's own page (the web UI), as for every route.
// No Origin rule of its own: `net::guard` already held this request to the one every route has.
// One here took the app's origins only, which refused the web UI's Remote Play (403).
pub async fn ws(
    State(st): State<AppState>,
    Query(q): Query<AddrArg>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let addr = match crate::rp::addr_of(q) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let session = st.rp.get(&addr);
    upgrade
        .max_message_size(crate::rp_auto::MAX_SNAPSHOT_BYTES + 64)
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
    let (viewer, mut ctl) = shared.add_viewer();
    // A page of the host's is back: a guest who got the controller while none was attached
    // gives it back (one passed to them keeps it, room_rp.rs).
    if session.guest_seat() != 0 && !session.seat_passed() {
        crate::join::seat_needed(&session.addr, "the host's page is back");
    }
    session.touch();
    // Where it is, then the headers a decoder needs, the keyboard if it is open, then a keyframe
    // to start from.
    let mut first = vec![Out::Text(shared.stage_text())];
    for h in [&shared.video_header, &shared.audio_header] {
        if let Some(b) = h.lock().ok().and_then(|g| g.clone()) {
            first.push(Out::Bin(b));
        }
    }
    if let Some(t) = shared.keyboard_open() {
        first.push(Out::Text(
            json!({ "keyboard": { "open": true, "text": t } }).to_string(),
        ));
    }
    shared.ask_keyframe();
    let mut ok = true;
    for o in first {
        if send(&mut socket, o).await.is_err() {
            ok = false;
            break;
        }
    }
    let mut holding = false;
    if ok {
        holding = serve_page(&mut socket, &session, viewer, &mut rx, &mut ctl).await;
    }
    shared.remove_viewer(viewer);
    // The last page left, or one that held something: let go of its pad so nothing stays held on
    // the console (another page that plays says what it holds twice a second).
    if holding || shared.viewer_count() == 0 {
        session.page_pad(ControllerState::default());
    }
    let _ = socket.close().await;
}

/// Carries one page's socket until either side ends. True when the page was still holding something
/// on the controller. A page that answers nothing at all for a few seconds (a phone out of Wi-Fi
/// range mid-press: the close never comes) lets go of what it held, and keeps its picture: it may
/// come back, and it says twice a second what it holds.
async fn serve_page(
    socket: &mut WebSocket,
    session: &Arc<crate::rp::Session>,
    viewer: u64,
    rx: &mut broadcast::Receiver<Out>,
    ctl: &mut tmpsc::Receiver<String>,
) -> bool {
    let shared = &session.shared;
    let mut holding = false;
    // The browser answers a ping itself, without the page's timers, which a hidden tab has hardly
    // any of.
    let mut tick = tokio::time::interval(crate::room_rp::PEER_PING_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut quiet = 0u32;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                quiet = quiet.saturating_add(1);
                if quiet > crate::room_rp::PEER_QUIET_PINGS {
                    let_go(session, &mut holding);
                }
                let ping = socket.send(Message::Ping(Vec::new().into()));
                if or_let_go(session, &mut holding, ping).await.is_err() {
                    break;
                }
            },
            out = rx.recv() => match out {
                Ok(o) => {
                    let idle = matches!(o, Out::End(_));
                    let sent = or_let_go(session, &mut holding, send(socket, o)).await;
                    if sent.is_err() || idle {
                        break;
                    }
                }
                // This page fell behind: skip to a fresh keyframe.
                Err(broadcast::error::RecvError::Lagged(_)) => shared.ask_keyframe(),
                Err(broadcast::error::RecvError::Closed) => break,
            },
            req = ctl.recv() => match req {
                Some(t) => {
                    let said = socket.send(Message::Text(t.into()));
                    if or_let_go(session, &mut holding, said).await.is_err() {
                        break;
                    }
                }
                None => break,
            },
            msg = socket.recv() => { quiet = 0; match msg {
                Some(Ok(Message::Text(t))) => {
                    session.touch();
                    match parse_client_text(t.as_str()) {
                        Some(ClientMsg::Pad(p)) => {
                            holding = is_held(&p);
                            session.page_pad(p);
                        }
                        Some(ClientMsg::Keyframe) => shared.ask_keyframe(),
                        Some(ClientMsg::Stop(confirm)) => {
                            // Friends playing through Play Together: the page asks first.
                            let friends = crate::join::friends_playing(&session.addr);
                            if !confirm && !friends.is_empty() {
                                let ask = crate::together_guard::socket_ask(&friends).to_string();
                                if socket.send(Message::Text(ask.into())).await.is_err() {
                                    break;
                                }
                            } else {
                                session.stop();
                            }
                        }
                        Some(ClientMsg::Ping(t)) => {
                            let pong = json!({ "pong": t }).to_string();
                            if socket.send(Message::Text(pong.into())).await.is_err() {
                                break;
                            }
                        }
                        Some(ClientMsg::Passcode(p)) => {
                            let answer = match p {
                                Some(Secret(d)) => Passcode::Digits(d),
                                None => Passcode::Cancel,
                            };
                            shared.answer_passcode(answer);
                        }
                        Some(ClientMsg::Keyboard(k)) => {
                            shared.keyboard_send(k);
                        }
                        Some(ClientMsg::Mic(on)) => {
                            shared.mic_send(if on { MicInput::On } else { MicInput::Off });
                        }
                        Some(ClientMsg::Replay(s)) => shared.set_replay(s),
                        None => {}
                    }
                }
                Some(Ok(Message::Binary(b))) => {
                    if b.first() == Some(&KIND_SNAPSHOT) {
                        shared.auto.page_answered(viewer, b.slice(1..));
                    } else if b.first() == Some(&KIND_MIC) && b.len() > 1 && b.len() <= 1 + 1275 {
                        shared.mic_send(MicInput::Frame(b[1..].to_vec()));
                    } else if let Some(p) = parse_pad_binary(&b) {
                        holding = is_held(&p);
                        session.page_pad(p);
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            } },
        }
    }
    holding
}

/// Lets go of what a page that can't be heard holds.
fn let_go(session: &crate::rp::Session, holding: &mut bool) {
    if std::mem::take(holding) {
        ps4upload_core::clog!(
            Info,
            "rp",
            "a page showing {} went silent: let go of its controller",
            session.addr
        );
        session.page_pad(ControllerState::default());
    }
}

/// Waits for a send to a page; one that takes as long as to a page that is gone (its socket is
/// full of pictures nobody reads) lets go of what that page holds meanwhile.
async fn or_let_go<F: std::future::Future>(
    session: &crate::rp::Session,
    holding: &mut bool,
    f: F,
) -> F::Output {
    tokio::pin!(f);
    if let Ok(r) = tokio::time::timeout(crate::room_rp::PEER_SEND_STALL, &mut f).await {
        return r;
    }
    let_go(session, holding);
    f.await
}

/// Whether a page's pad holds anything (its motion sensors are not something held).
fn is_held(p: &ControllerState) -> bool {
    let idle = ControllerState::default();
    ControllerState {
        motion: idle.motion,
        ..*p
    } != idle
}

async fn send(socket: &mut WebSocket, o: Out) -> Result<(), axum::Error> {
    match o {
        Out::Bin(b) => socket.send(Message::Binary(b)).await,
        Out::Text(t) | Out::End(t) => socket.send(Message::Text(t.into())).await,
        Out::Lost => Ok(()),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_mic_goes_through_only_for_a_session_set_up_for_it() {
        assert_eq!(
            parse_client_text(r#"{"mic":true}"#),
            Some(ClientMsg::Mic(true))
        );
        assert_eq!(
            parse_client_text(r#"{"mic":false}"#),
            Some(ClientMsg::Mic(false))
        );
        let sh = Shared::new();
        assert!(!sh.mic_send(MicInput::On));
        sh.enable_mic(true);
        assert!(sh.mic_send(MicInput::On));
        for _ in 0..(MIC_QUEUE + 20) {
            assert!(sh.mic_send(MicInput::Frame(vec![0; 40])));
        }
        // The on is kept, then the newest frames: never more than a second's worth.
        let q = sh.mic_input.lock().unwrap();
        assert!(matches!(q.front(), Some(MicInput::On)));
        assert_eq!(q.len(), MIC_QUEUE + 1);
    }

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
        // With the controller's motion after it.
        b[0] = PAD_TAG;
        for v in [1500i32, -2, 3, 0, 1000, -7] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&123_456u32.to_le_bytes());
        let m = parse_pad_binary(&b).unwrap().motion.unwrap();
        assert_eq!(m.gyro, [1500, -2, 3]);
        assert_eq!(m.accel, [0, 1000, -7]);
        assert_eq!(m.t, 123_456);
        assert!(parse_pad_binary(&b[..47]).is_none());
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
        assert_eq!(
            parse_client_text(r#"{"stop":true}"#),
            Some(ClientMsg::Stop(false))
        );
        assert_eq!(
            parse_client_text(r#"{"ping":12.5}"#),
            Some(ClientMsg::Ping(json!(12.5)))
        );
        assert_eq!(parse_client_text("{}"), None);
        assert_eq!(parse_client_text("not json"), None);
        assert_eq!(parse_client_text(r#"{"pad":{"lx":99999}}"#), None);
    }

    #[test]
    fn passcode_and_keyboard_messages_parse() {
        assert_eq!(
            parse_client_text(r#"{"passcode":"1234"}"#),
            Some(ClientMsg::Passcode(Some(Secret("1234".into()))))
        );
        assert_eq!(
            parse_client_text(r#"{"passcode_cancel":true}"#),
            Some(ClientMsg::Passcode(None))
        );
        // A passcode never shows in a debug dump.
        let dump = format!("{:?}", parse_client_text(r#"{"passcode":"9876"}"#));
        assert!(!dump.contains("9876"), "{dump}");
        assert_eq!(
            parse_client_text(r#"{"keyboard_text":"hello"}"#),
            Some(ClientMsg::Keyboard(KeyboardInput::Text("hello".into())))
        );
        assert_eq!(
            parse_client_text(r#"{"keyboard_accept":true}"#),
            Some(ClientMsg::Keyboard(KeyboardInput::Accept))
        );
        assert_eq!(
            parse_client_text(r#"{"keyboard_reject":true}"#),
            Some(ClientMsg::Keyboard(KeyboardInput::Reject))
        );
    }

    #[test]
    fn instant_replay_keeps_the_stream_from_a_keyframe() {
        let shared = Arc::new(Shared::new());
        let (_tx, inrx) = mpsc::channel();
        let mut sink = WsSink::new(shared.clone(), inrx);
        assert!(sink.video(&[0, 0, 1, 0x67, 1], true));
        assert!(sink.audio(&[0, 1], true));
        // Off: nothing kept.
        assert!(sink.video(&[0, 0, 1, 0x65, 1], false));
        assert!(shared.replay_parts().is_none());
        assert_eq!(shared.replay_s(), None);
        // On (a page asks for 20 s: snapped to 15); a keyframe is asked for.
        assert_eq!(
            parse_client_text(r#"{"replay_s":20}"#),
            Some(ClientMsg::Replay(Some(20)))
        );
        shared.set_replay(Some(20));
        assert_eq!(shared.replay_s(), Some(15));
        assert!(sink.wants_keyframe());
        // A delta frame before the first keyframe is useless: not kept.
        assert!(sink.video(&[0, 0, 1, 0x41, 1], false));
        assert!(shared.replay_parts().is_none());
        assert!(sink.video(&[0, 0, 1, 0x65, 2], false));
        assert!(sink.audio(&[0, 7, 0xfc, 0xff], false));
        let (vh, ah, frames) = shared.replay_parts().unwrap();
        assert_eq!(vh, vec![0, 0, 1, 0x67, 1]);
        assert_eq!(ah, Some(vec![0, 1]));
        assert_eq!(frames.len(), 2);
        assert!(frames[0].key);
        assert_eq!(&frames[0].data[..], &[0, 0, 1, 0x65, 2]);
        // The audio record keeps the Opus packet only, as the pages get it.
        assert_eq!(&frames[1].data[..], &[0xfc, 0xff]);
        let snap = crate::rp_replay::encode(&vh, ah.as_deref(), &frames);
        assert!(snap.starts_with(b"PSRP1"));
        // Off again.
        assert_eq!(
            parse_client_text(r#"{"replay_s":0}"#),
            Some(ClientMsg::Replay(Some(0)))
        );
        shared.set_replay(Some(0));
        assert!(shared.replay_parts().is_none());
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
        assert_eq!(shared.frame_counts(), (1, 1));
        sink.video_lost(3, 4);
        assert!(matches!(rx.try_recv().unwrap(), Out::Lost));
        shared.request_stop();
        assert!(sink.stopped());
        shared.finish(Some("x".into()));
        assert_eq!(shared.phase(), Phase::Idle);
        assert_eq!(shared.error().as_deref(), Some("x"));
    }

    #[test]
    fn the_passcode_ask_reaches_the_pages_and_the_answer_the_stream() {
        let shared = Arc::new(Shared::new());
        let mut rx = shared.tx.subscribe();
        let (_tx, inrx) = mpsc::channel();
        let mut sink = WsSink::new(shared.clone(), inrx);
        // Nobody asked: an answer is not kept.
        assert!(!shared.answer_passcode(Passcode::Digits("1234".into())));
        assert!(sink.passcode().is_none());
        sink.passcode_needed(false);
        let Out::Text(t) = rx.try_recv().unwrap() else {
            panic!()
        };
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["stage"], "passcode");
        assert_eq!(v["retry"], false);
        assert_eq!(v["wait_s"], PASSCODE_WAIT.as_secs());
        assert_eq!(shared.passcode_asked(), Some(false));
        // A page attaching now is told the same.
        assert!(shared.stage_text().contains("passcode"));
        // Not four digits: refused.
        assert!(!shared.answer_passcode(Passcode::Digits("12a4".into())));
        assert!(!shared.answer_passcode(Passcode::Digits("12345".into())));
        assert!(sink.passcode().is_none());
        assert!(shared.answer_passcode(Passcode::Digits("1234".into())));
        assert!(matches!(sink.passcode(), Some(Passcode::Digits(d)) if d == "1234"));
        assert_eq!(shared.passcode_asked(), None);
        // A wrong one asks again; a cancel ends it.
        sink.passcode_needed(true);
        assert_eq!(shared.passcode_asked(), Some(true));
        assert!(shared.answer_passcode(Passcode::Cancel));
        assert!(matches!(sink.passcode(), Some(Passcode::Cancel)));
        assert!(sink.passcode().is_none());
    }

    #[test]
    fn the_keyboard_goes_both_ways_only_when_switched_on() {
        let shared = Arc::new(Shared::new());
        let mut rx = shared.tx.subscribe();
        let (_tx, inrx) = mpsc::channel();
        let mut sink = WsSink::new(shared.clone(), inrx);
        assert!(!shared.keyboard_send(KeyboardInput::Text("x".into())));
        shared.enable_keyboard(true);
        sink.keyboard(KeyboardEvent::Open("ab".into()));
        assert_eq!(shared.keyboard_open().as_deref(), Some("ab"));
        let Out::Text(t) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(t, r#"{"keyboard":{"open":true,"text":"ab"}}"#);
        // Typing is coalesced: only the newest text waits.
        assert!(shared.keyboard_send(KeyboardInput::Text("abc".into())));
        assert!(shared.keyboard_send(KeyboardInput::Text("abcd".into())));
        assert!(shared.keyboard_send(KeyboardInput::Accept));
        assert_eq!(
            sink.keyboard_input(),
            Some(KeyboardInput::Text("abcd".into()))
        );
        assert_eq!(sink.keyboard_input(), Some(KeyboardInput::Accept));
        assert_eq!(sink.keyboard_input(), None);
        assert!(!shared.keyboard_send(KeyboardInput::Text("x".repeat(MAX_KEYBOARD_TEXT + 1))));
        sink.keyboard(KeyboardEvent::Text("abcd".into()));
        assert_eq!(shared.keyboard_open().as_deref(), Some("abcd"));
        sink.keyboard(KeyboardEvent::Closed);
        assert_eq!(shared.keyboard_open(), None);
    }
}
