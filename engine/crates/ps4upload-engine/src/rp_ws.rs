// SPDX-License-Identifier: AGPL-3.0-only
// Ported (trimmed) from PS5Upload's engine (rp_stream_api.rs, rp_keyboard.rs), which carries the
// AGPL-3.0-only Remote Play streaming code. Licensed under the GNU AGPL v3.0
// (LICENSES/AGPL-3.0.txt).
//! Remote Play over a WebSocket. The app's player opens `GET /api/ps4/rp/ws` with no query and
//! starts or joins a session with its first message: see rp_page.rs, which is the form to use.
//!
//! The older form stays for pages that use it: `GET /api/ps4/rp/ws?addr=` attaches a page to the
//! session that `POST /api/ps4/rp/start` opened with that PS4, as below.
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
use crate::rp_page::{PageQueue, Wire};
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
    /// One sound frame: its record (as `Bin`), and the console's index for it.
    Audio(Bytes, u16),
    Text(String),
    /// Text for the pages of the older form only (`?addr=`).
    Old(String),
    /// Text for the app's player only (rp_page.rs).
    Page(String),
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
    /// The engine's clock ([`crate::room_rp::engine_us`]) at `t0`.
    t0_us: u64,
    /// No picture, sound or controller on the pages, for this session (rp_page.rs).
    page_off: AtomicBool,
    /// Pictures skipped because a page fell behind.
    page_skips: AtomicU64,
    /// When a page or a Play Together player's link last fell behind the stream
    /// ([`Shared::link_behind`]), and whether the PS4 is asked for a lighter picture now.
    link_behind_at: Mutex<Option<Instant>>,
    easing: AtomicBool,
    /// The app page the session shows on now (0: none): a new one takes it over.
    current_page: AtomicU64,
    /// The page's microphone is on.
    mic_live: AtomicBool,
    /// How the session ended, as the player is told.
    last_word: Mutex<Option<Value>>,
    /// The start's stages with their times, and what the page's decoder did, for a report.
    stages: Mutex<Vec<Value>>,
    decoder: Mutex<Vec<Value>>,
    /// What feeds the page's controller, as the page said.
    pad_from: Mutex<Option<Value>>,
    /// Whether the user in front on the PS4 at the start is the session's own (rp_users.rs).
    same_user: AtomicBool,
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
            t0_us: crate::room_rp::engine_us(),
            page_off: AtomicBool::new(false),
            page_skips: AtomicU64::new(0),
            link_behind_at: Mutex::new(None),
            easing: AtomicBool::new(false),
            current_page: AtomicU64::new(0),
            mic_live: AtomicBool::new(false),
            last_word: Mutex::new(None),
            stages: Mutex::new(Vec::new()),
            decoder: Mutex::new(Vec::new()),
            pad_from: Mutex::new(None),
            same_user: AtomicBool::new(false),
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

    /// `data` is made only while replay is on.
    fn replay_push(&self, kind: u8, t: u64, key: bool, data: impl FnOnce() -> Bytes) {
        if let Ok(mut g) = self.replay.lock() {
            if let Some(r) = g.as_mut() {
                r.push(kind, t, key, data());
            }
        }
    }

    /// The pages show no picture and play no sound or controller, for this session.
    pub fn picture_off(&self) -> bool {
        self.page_off.load(Ordering::Relaxed)
    }

    /// The picture on this device off or on; says so to the page either way. Returns whether it
    /// was on. The rest of the change is [`crate::rp::Session::set_picture`].
    pub(crate) fn switch_picture(&self, on: bool) -> bool {
        let was_on = !self.page_off.swap(!on, Ordering::Relaxed);
        let _ = self
            .tx
            .send(Out::Text(json!({ "picture": on }).to_string()));
        if on && !was_on {
            self.ask_keyframe();
        }
        was_on
    }

    /// Pictures skipped since the start because a page fell behind.
    pub fn page_skips(&self) -> u64 {
        self.page_skips.load(Ordering::Relaxed)
    }

    pub(crate) fn note_page_skip(&self) {
        self.page_skips.fetch_add(1, Ordering::Relaxed);
        self.link_behind();
    }

    /// A page or a Play Together player's link fell behind the stream just now: the PS4 is told
    /// of loss for [`LINK_EASE_FOR`] from now, so it lowers the picture's bitrate by itself.
    pub(crate) fn link_behind(&self) {
        if let Ok(mut g) = self.link_behind_at.lock() {
            *g = Some(Instant::now());
        }
    }

    /// Whether the PS4 is asked for a lighter picture at `now`, said in the log when it changes.
    pub(crate) fn link_easing(&self, now: Instant) -> bool {
        let on = self
            .link_behind_at
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|t| now.saturating_duration_since(t) < LINK_EASE_FOR);
        if self.easing.swap(on, Ordering::Relaxed) != on {
            ps4upload_core::clog!(
                Info,
                crate::rp::LOG,
                "{}",
                if on {
                    "a player's link falls behind: the PS4 is asked for a lighter picture"
                } else {
                    "the players' links keep up again: the PS4 may raise the picture back"
                }
            );
        }
        on
    }

    /// The engine's clock for a record's time.
    pub(crate) fn engine_time(&self, record_us: u64) -> u64 {
        self.t0_us.saturating_add(record_us)
    }

    /// The user in front on the PS4 at the start is the one the session plays as.
    pub(crate) fn set_same_user(&self, same: bool) {
        self.same_user.store(same, Ordering::Relaxed);
    }

    /// How the session ended, as the player is told (`{"stage": "ended" | "error", …}`).
    pub fn last_word(&self) -> Value {
        self.last_word
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| match self.error() {
                Some(e) => json!({ "stage": "error", "code": "other", "error": e }),
                None => json!({ "stage": "ended", "reason": "no session" }),
            })
    }

    /// Set before [`Self::finish`], which tells the pages.
    pub(crate) fn set_last_word(&self, v: Value) {
        if let Ok(mut g) = self.last_word.lock() {
            *g = Some(v);
        }
    }

    /// The start's stages so far, oldest first.
    pub fn stages(&self) -> Vec<Value> {
        self.stages.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn note_stage(&self, v: &Value) {
        if let Ok(mut g) = self.stages.lock() {
            if g.len() < STAGES_KEPT {
                g.push(v.clone());
            }
        }
    }

    /// What the page said its decoder did. Kept while there is room; true when it was.
    pub(crate) fn note_decoder(&self, v: Value) -> bool {
        match self.decoder.lock() {
            Ok(mut g) if g.len() < DECODER_EVENTS => {
                g.push(v);
                true
            }
            _ => false,
        }
    }

    pub fn decoder_events(&self) -> Vec<Value> {
        self.decoder.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub(crate) fn set_pad_from(&self, v: Value) {
        if v.to_string().len() <= 4096 {
            if let Ok(mut g) = self.pad_from.lock() {
                *g = Some(v);
            }
        }
    }

    pub fn pad_from(&self) -> Option<Value> {
        self.pad_from.lock().ok().and_then(|g| g.clone())
    }

    /// The page `id` shows the session now: the page it was on is told it moved.
    pub(crate) fn take_over(&self, id: u64) {
        let old = self.current_page.swap(id, Ordering::SeqCst);
        if old == 0 || old == id {
            return;
        }
        // A picture asked of the page that just lost the stream will not come.
        self.auto.viewer_gone(old);
        self.mic_switch(false);
        let tx = self
            .viewers
            .lock()
            .ok()
            .and_then(|v| v.iter().find(|x| x.id == old).map(|x| x.ctl.clone()));
        if let Some(tx) = tx {
            let _ = tx.try_send(MOVED.to_string());
        }
    }

    /// Page `id` left: true when the session showed on it.
    pub(crate) fn let_go(&self, id: u64) -> bool {
        self.current_page
            .compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn mic_on(&self) -> bool {
        self.mic_live.load(Ordering::Relaxed)
    }

    /// The microphone on or off; what it said already is not sent after an off.
    pub(crate) fn mic_switch(&self, on: bool) {
        if !self.mic_enabled() || self.mic_live.swap(on, Ordering::Relaxed) == on {
            return;
        }
        if !on {
            if let Ok(mut q) = self.mic_input.lock() {
                q.retain(|m| !matches!(m, MicInput::Frame(_)));
            }
        }
        self.mic_send(if on { MicInput::On } else { MicInput::Off });
    }

    /// One Opus packet of the microphone; dropped while it is off.
    pub(crate) fn mic_frame(&self, opus: &[u8]) -> bool {
        self.mic_on() && self.mic_send(MicInput::Frame(opus.to_vec()))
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

    pub(crate) fn passcode_text(retry: bool) -> String {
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
        let _ = self
            .tx
            .send(Out::Old(json!({ "stage": "starting" }).to_string()));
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

    pub(crate) fn stage_text(&self) -> String {
        if let (Some(retry), Phase::Starting) = (self.passcode_asked(), self.phase()) {
            return Self::passcode_text(retry);
        }
        let mut v = json!({ "stage": self.phase().as_str() });
        if let Some(e) = self.error() {
            v["error"] = json!(e);
        }
        if self.phase() == Phase::Idle {
            // Why, as the player's end has it (rp_page.rs): `code`, how soon to try again.
            let last = self.last_word();
            for k in ["code", "retry_s", "reason", "same_user"] {
                if !last[k].is_null() && last["reason"] != "no session" {
                    v[k] = last[k].clone();
                }
            }
        }
        v.to_string()
    }

    fn set_phase(&self, p: Phase) {
        if let Ok(mut g) = self.phase.lock() {
            // One that is over stays over: a Stop that comes just as it ends would leave it
            // "ending" for good, and nothing could start on that PS4 again.
            if *g == p || *g == Phase::Idle {
                return;
            }
            *g = p;
        }
        let t = self.stage_text();
        let _ = self.tx.send(if p == Phase::Idle {
            Out::End(t)
        } else {
            Out::Old(t)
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
            .map(ClientMsg::Pad);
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
    /// The stream reads the pad (it does once it runs).
    reading: bool,
}

/// After a link last fell behind, the PS4 is asked for a lighter picture this long.
pub(crate) const LINK_EASE_FOR: std::time::Duration = std::time::Duration::from_secs(6);

/// Most start stages kept per session (a session has about eight).
const STAGES_KEPT: usize = 16;
/// Most decoder events kept per session (a choice, a few failures, a fallback).
const DECODER_EVENTS: usize = 24;

/// The second's stats for the player, with `page_skips`: next to `frames` (what the PS4 sent this
/// second) it says where a low frame rate comes from.
pub(crate) fn stats_for_page(s: &LiveStats, page_skips: u64) -> Value {
    let mut v = serde_json::to_value(s).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("page_skips".into(), page_skips.into());
    }
    v
}

impl WsSink {
    pub fn new(shared: Arc<Shared>, input: mpsc::Receiver<ControllerState>) -> Self {
        WsSink {
            shared,
            input,
            reading: false,
        }
    }
}

impl StreamSink for WsSink {
    fn progress(&mut self, p: Progress) {
        let sh = &self.shared;
        let ms = sh.micros() / 1000;
        let waking = matches!(p, Progress::Waking);
        let v = match p {
            Progress::Stats(s) => {
                if let Ok(mut g) = sh.stats.lock() {
                    *g = Some(s);
                }
                let st = stats_for_page(&s, sh.page_skips());
                let mut old = json!({ "stats": st });
                if sh.same_user.load(Ordering::Relaxed) {
                    old["same_user_in_front"] = true.into();
                }
                let _ = sh.tx.send(Out::Old(old.to_string()));
                let mut v = json!({ "stage": "stats", "stats": st });
                // The page warns before that user is picked on the couch.
                if sh.same_user.load(Ordering::Relaxed) {
                    v["same_user_in_front"] = true.into();
                }
                let _ = sh.tx.send(Out::Page(v.to_string()));
                return;
            }
            Progress::ServerType(_) => return,
            Progress::Waking => json!({ "stage": "waking", "ms": ms }),
            Progress::Nonce => json!({ "stage": "nonce", "ms": ms }),
            Progress::SessionId => json!({ "stage": "session", "ms": ms }),
            Progress::TakionConnected => json!({ "stage": "takion", "ms": ms }),
            Progress::Bang => json!({ "stage": "bang", "ms": ms }),
            Progress::StreamInfo(r) => {
                json!({ "stage": "streaminfo", "ms": ms, "resolutions": r })
            }
            Progress::FirstFrame(n) => {
                sh.set_phase(Phase::Streaming);
                json!({ "stage": "first_frame", "ms": ms, "bytes": n })
            }
        };
        // Every stage at info: a session has about eight, and they are what a report needs.
        ps4upload_core::clog!(Info, crate::rp::LOG, "stage {v}");
        sh.note_stage(&v);
        let t = v.to_string();
        let _ = sh.tx.send(if waking { Out::Text(t) } else { Out::Page(t) });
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
            .replay_push(crate::rp_replay::KIND_VIDEO, t, key, || {
                b.slice(RECORD_HEADER..)
            });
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
            // The frame index (u16 BE) first, then one Opus packet: the record has the packet.
            self.shared.audio_frames.fetch_add(1, Ordering::Relaxed);
            let b = Bytes::from(record(KIND_AUDIO, 0, t, &frame[2..]));
            self.shared
                .replay_push(crate::rp_replay::KIND_AUDIO, t, false, || {
                    Bytes::copy_from_slice(frame)
                });
            let index = u16::from_be_bytes([frame[0], frame[1]]);
            let _ = self.shared.tx.send(Out::Audio(b, index));
        }
        true
    }

    fn input(&mut self) -> Option<ControllerState> {
        if !self.reading {
            // What came during the wake and the start: presses long over by now. Only where the
            // controller is counts.
            self.reading = true;
            return self.input.try_iter().last();
        }
        self.input.try_recv().ok()
    }

    fn rumble(&mut self, left: u8, right: u8) {
        self.shared.send_text(json!({ "rumble": [left, right] }));
    }

    fn light_bar(&mut self, rgb: [u8; 3]) {
        self.shared.send_text(json!({ "light": rgb }));
    }

    fn player_index(&mut self, index: u8) {
        self.shared.send_text(json!({ "pad_player": index }));
    }

    fn stopped(&mut self) -> bool {
        self.shared.stop_requested()
    }

    fn wants_keyframe(&mut self) -> bool {
        self.shared.keyframe.swap(false, Ordering::Relaxed) || self.shared.replay_wants_keyframe()
    }

    fn link_struggles(&mut self) -> bool {
        self.shared.link_easing(Instant::now())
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

/// `GET /api/ps4/rp/ws`: the app's player (rp_page.rs); with `?addr=`, the older form (see the
/// module notes). From a browser: the app's pages and the engine's own page (the web UI), as for
/// every route.
// No Origin rule of its own: `net::guard` already held this request to the one every route has.
// One here took the app's origins only, which refused the web UI's Remote Play (403).
pub async fn ws(
    State(st): State<AppState>,
    Query(q): Query<AddrArg>,
    upgrade: WebSocketUpgrade,
) -> Response {
    // A snapshot comes as one message: left at 16 MiB per frame, a large one would end this
    // socket, and the player's picture with it.
    let max = crate::rp_auto::MAX_SNAPSHOT_BYTES + 64 * 1024;
    let upgrade = upgrade.max_message_size(max).max_frame_size(max);
    match crate::rp::addr_of(q) {
        Ok(addr) => {
            let session = st.rp.get(&addr);
            upgrade.on_upgrade(move |socket| attach(socket, session))
        }
        Err(_) => upgrade.on_upgrade(move |socket| crate::rp_page::page(socket, st)),
    }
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
    let depth = if session.low_latency() {
        crate::rp_page::VIDEO_QUEUE_LOW_LATENCY
    } else {
        crate::rp_page::VIDEO_QUEUE
    };
    show(socket, session, Wire::Records, depth).await;
}

/// Shows `session` on a page until either side ends.
pub(crate) async fn show(
    mut socket: WebSocket,
    session: Arc<crate::rp::Session>,
    wire: Wire,
    depth: usize,
) {
    let shared = session.shared.clone();
    let mut rx = shared.tx.subscribe();
    let (viewer, mut ctl) = shared.add_viewer();
    let player = wire != Wire::Records;
    if player {
        shared.take_over(viewer);
        // What the page before held: the new one says what it holds at once.
        session.page_pad(ControllerState::default());
    }
    // A page of the host's is back: a guest who got the controller while none was attached
    // gives it back (one passed to them keeps it, room_rp.rs).
    if session.guest_seat() != 0 && !session.seat_passed() && !shared.picture_off() {
        crate::join::seat_needed(&session.addr, "the host's page is back");
    }
    session.touch();
    let mut q = PageQueue::new(wire, depth);
    if shared.phase() == Phase::Idle {
        // It ended between the look at it and now: nobody else will say so.
        q.push(Out::End(shared.stage_text()), &shared);
    } else {
        q.first(&shared);
    }
    shared.ask_keyframe();
    let left = serve_page(&mut socket, &session, viewer, q, &mut rx, &mut ctl).await;
    shared.remove_viewer(viewer);
    if player {
        // Not the page another one took the stream from: the controller is that one's now.
        if shared.let_go(viewer) {
            shared.mic_switch(false);
            session.page_pad(ControllerState::default());
        }
        crate::rp_page::close(&mut socket, left.why).await;
        return;
    }
    // The last page left, or one that held something: let go of its pad so nothing stays held on
    // the console (another page that plays says what it holds twice a second).
    if left.holding || shared.viewer_count() == 0 {
        session.page_pad(ControllerState::default());
    }
    let _ = socket.close().await;
}

/// How a page's socket ended.
struct Left {
    /// It was still holding something on the controller.
    holding: bool,
    why: &'static str,
}

/// Carries one page's socket until either side ends. A page that answers nothing at all for a few
/// seconds (a phone out of Wi-Fi range mid-press: the close never comes) lets go of what it held;
/// the player is then let go too (it joins again by itself), a page of the older form keeps its
/// picture: it may come back, and it says twice a second what it holds.
async fn serve_page(
    socket: &mut WebSocket,
    session: &Arc<crate::rp::Session>,
    viewer: u64,
    mut q: PageQueue,
    rx: &mut broadcast::Receiver<Out>,
    ctl: &mut tmpsc::Receiver<String>,
) -> Left {
    let shared = &session.shared;
    let player = q.wire() != Wire::Records;
    let mut holding = false;
    // The host's side of Play Rooms chat and voice (join_comms.rs): this page talks and hears as
    // the host. Nothing reaches it until the host accepts the notice and a room is open.
    let mut comms = crate::join_comms::attach(
        &session.addr,
        crate::join_comms::HOST_PID,
        &crate::room_env::device_name(),
        None,
        true,
    );
    // The browser answers a ping itself, without the page's timers, which a hidden tab has hardly
    // any of.
    let mut tick = tokio::time::interval(crate::room_rp::PEER_PING_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut quiet = 0u32;
    let why = loop {
        // Everything that came meanwhile, so a slow page skips to the newest keyframe here
        // rather than watching a backlog.
        loop {
            match rx.try_recv() {
                Ok(o) => q.push(o, shared),
                Err(broadcast::error::TryRecvError::Lagged(_)) => q.behind(shared),
                Err(_) => break,
            }
        }
        let waiting = !q.is_empty();
        if !waiting && q.ended() {
            break "ended";
        }
        let mut moved = false;
        let out: Message = tokio::select! {
            // Sound and status first, then the picture.
            () = std::future::ready(()), if waiting => match q.pop() {
                Some(m) => m,
                None => continue,
            },
            o = rx.recv(), if !waiting => {
                match o {
                    Ok(o) => q.push(o, shared),
                    // This page fell behind: skip to a fresh keyframe.
                    Err(broadcast::error::RecvError::Lagged(_)) => q.behind(shared),
                    Err(broadcast::error::RecvError::Closed) => break "ended",
                }
                continue;
            },
            // Room voice, then chat (join_comms.rs).
            m = comms.next(waiting) => m,
            req = ctl.recv() => match req {
                Some(t) => {
                    moved = t == MOVED;
                    Message::Text(t.into())
                }
                None => break "gone",
            },
            _ = tick.tick() => {
                quiet = quiet.saturating_add(1);
                if quiet > crate::room_rp::PEER_QUIET_PINGS {
                    let_go(session, &mut holding);
                    if player {
                        break "gone";
                    }
                }
                Message::Ping(Vec::new().into())
            },
            msg = socket.recv() => {
                quiet = 0;
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        comms.on_text(t.as_str());
                        session.touch();
                        match on_page_text(session, player, t.as_str(), &mut holding) {
                            Some(answer) => Message::Text(answer.into()),
                            None => continue,
                        }
                    }
                    Some(Ok(Message::Binary(b))) => {
                        if !comms.on_binary(&b) {
                            on_page_binary(session, viewer, player, b, &mut holding);
                        }
                        continue;
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break "left",
                    Some(Ok(_)) => continue,
                }
            },
        };
        let sent = if player {
            crate::room_rp::send_limited(socket, out).await
        } else {
            let sending = socket.send(out);
            or_let_go(session, &mut holding, sending).await.is_ok()
        };
        if !sent {
            break "gone";
        }
        if moved {
            break "moved";
        }
    };
    Left { holding, why }
}

/// What a page is told when another one took the stream ([`Shared::take_over`]).
const MOVED: &str = r#"{"stage":"moved"}"#;

/// A page's text message; what to answer it with, if anything.
fn on_page_text(
    session: &Arc<crate::rp::Session>,
    player: bool,
    t: &str,
    holding: &mut bool,
) -> Option<String> {
    let shared = &session.shared;
    let mut answer = crate::rp_page::on_extras(session, t);
    match parse_client_text(t) {
        Some(ClientMsg::Pad(p)) => {
            *holding = is_held(&p);
            session.page_pad(p);
        }
        Some(ClientMsg::Keyframe) => {
            if !shared.picture_off() {
                shared.ask_keyframe();
            }
        }
        Some(ClientMsg::Stop(confirm)) => {
            // Friends playing through Play Together: the page asks first.
            let friends = crate::join::friends_playing(&session.addr);
            if !confirm && !friends.is_empty() {
                answer = Some(crate::together_guard::socket_ask(&friends).to_string());
            } else {
                session.stop();
            }
        }
        Some(ClientMsg::Ping(t)) => {
            // On the clock of the pictures' times: the records' own on the older form.
            let us = if player {
                crate::room_rp::engine_us()
            } else {
                shared.micros()
            };
            answer = Some(json!({ "pong": t, "engine_us": us }).to_string());
        }
        Some(ClientMsg::Passcode(p)) => {
            let given = match p {
                Some(Secret(d)) => Passcode::Digits(d),
                None => Passcode::Cancel,
            };
            shared.answer_passcode(given);
        }
        Some(ClientMsg::Keyboard(k)) => {
            shared.keyboard_send(k);
        }
        Some(ClientMsg::Mic(on)) => shared.mic_switch(on),
        Some(ClientMsg::Replay(s)) => shared.set_replay(s),
        None => {}
    }
    answer
}

/// A page's binary message. The microphone's kind is `M` on the older form.
fn on_page_binary(
    session: &Arc<crate::rp::Session>,
    viewer: u64,
    player: bool,
    b: Bytes,
    holding: &mut bool,
) {
    let mic = if player {
        crate::rp_page::KIND_MIC
    } else {
        KIND_MIC
    };
    match b.first() {
        Some(&KIND_SNAPSHOT) => {
            session.shared.auto.page_answered(viewer, b.slice(1..));
        }
        Some(k) if *k == mic && b.len() > 1 && b.len() <= 1 + 1275 => {
            session.shared.mic_frame(&b[1..]);
        }
        _ => {
            if let Some(p) = parse_pad_binary(&b) {
                *holding = is_held(&p);
                session.page_pad(p);
            }
        }
    }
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

#[cfg(test)]
mod tests {

    /// A link falling behind asks the PS4 for a lighter picture for [`super::LINK_EASE_FOR`],
    /// then lets it raise the picture back; a page skipping pictures counts as one.
    #[test]
    fn a_link_behind_eases_the_picture_for_a_while() {
        use std::time::{Duration, Instant};
        let s = super::Shared::new();
        let t0 = Instant::now();
        assert!(!s.link_easing(t0));
        s.note_page_skip();
        let t0 = Instant::now();
        assert!(s.link_easing(t0 + Duration::from_secs(1)));
        assert!(s.link_easing(t0 + super::LINK_EASE_FOR - Duration::from_millis(5)));
        assert!(!s.link_easing(t0 + super::LINK_EASE_FOR + Duration::from_millis(5)));
    }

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
                turbo: 9,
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
        // The sound keeps the console's index.
        assert_eq!(&frames[1].data[..], &[0, 7, 0xfc, 0xff]);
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
        let Out::Old(t) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(t, r#"{"stage":"streaming"}"#);
        let Out::Bin(v) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((v[0], v[1]), (KIND_VIDEO, FLAG_KEYFRAME));
        let Out::Audio(a, index) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(index, 7);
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
