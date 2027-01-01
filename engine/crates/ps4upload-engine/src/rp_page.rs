// SPDX-License-Identifier: AGPL-3.0-only
// Ported from PS5Upload's engine (rp_stream_api.rs, rp_diag.rs), which carries the AGPL-3.0-only
// Remote Play streaming code. Licensed under the GNU AGPL v3.0 (LICENSES/AGPL-3.0.txt).
//! The app's Remote Play player on its WebSocket, `GET /api/ps4/rp/ws` (no query):
//!
//! * page → engine, text JSON: first the start message `{"host", "width"?, "height"?, "fps"?,
//!   "bitrate_kbps"?, "codec"?, "keep_alive_s"?, "attach_only"?, "low_latency"?, "mic"?,
//!   "keyboard"?, "replay_s"?, "timing"?, "picture"?, "user"?}`. The pairing is the engine's own
//!   for that PS4, the chosen user's or `user`'s (rp_users.rs; `account_id` names one too).
//!   `regist_key`, `rp_key` and `dualsense` are taken and not used. A start
//!   for the PS4 already streaming joins that session; `attach_only` never starts one. Then
//!   `{"pad": {"buttons", "l2", "r2", "lx", "ly", "rx", "ry", "touch"?, "motion"?, "turbo"?}}`
//!   whenever the pad changes (with `"pad_from"` when what feeds it changed),
//!   `{"keyframe": true}`, `{"ping": t}` (answered `{"pong": t, "engine_us": e}`, `e` the engine's
//!   clock), `{"mic": bool}`, `{"replay_s": n}`, `{"picture": bool}`, `{"keyboard_text"}`,
//!   `{"keyboard_accept": true}`, `{"keyboard_reject": true}`, `{"passcode": "1234"}`,
//!   `{"passcode_cancel": true}`, `{"decoder": {…}}` (kept for a bug report) and `{"stop": true}`
//!   (with friends playing through Play Together answered `{"stage": "confirm_friends"}` until
//!   `"confirm_friends": true` comes with it). Binary `[5][one Opus packet]` is the microphone,
//!   `[9]…` the answer to a snapshot request (rp_auto.rs), `[0x0A]…` the room's voice.
//! * engine → page, binary `[u8 kind][payload]`: 0 = the video header (Annex-B parameter sets),
//!   1 = one access unit, 7 = one access unit after the engine's time it was whole
//!   (`[u64 BE µs]`; instead of 1 for a page that started with `"timing": true`), 3 = the 14-byte
//!   audio header, 4 = one sound frame (`[u16 BE index][Opus]`), `[0x0B]…` the room's voice.
//!   Text JSON: `{"stage": "waking" | "passcode" | "nonce" | "session" | "takion" | "bang" |
//!   "streaminfo" | "first_frame" | "stats" | "moved" | "ended" | "error" | "confirm_friends"}`
//!   with each stage's fields, `{"rumble"}`, `{"light"}`, `{"pad_player"}`, `{"keyboard"}`,
//!   `{"picture"}`, `{"snapshot"}`, `{"kbm"}`, and the room's chat.
//!
//! The session belongs to the engine: a page that leaves only detaches, and the session waits
//! `keep_alive_s` (60 by default, 600 at most) for one to come back. A second page takes the
//! stream over, and the first is told `{"stage": "moved"}` and closed.
//!
//! **Picture on this device.** `"picture": false` (at the start, later, or
//! `POST /api/ps4/rp/picture`) stops the page's picture, sound and controller for the session;
//! Go live, guests and instant replay go on. `{"picture": true}` brings them back with the headers
//! and a keyframe.
//!
//! **Delay.** A page has a picture queue a few frames deep ([`VIDEO_QUEUE`], a little less with
//! `low_latency`): one that falls behind skips to the next keyframe (counted as `page_skips`)
//! rather than watching a growing backlog. Sound and status go first.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use ps4upload_rp::rp_stream::guard::{closed_wait, InitClosed, NotReady};
use ps4upload_rp::rp_stream::{
    CTRL_CLOSED_BEFORE_SESSION_ID, CTRL_NO_SESSION_ID, PASSCODE_CANCELLED,
    PASSCODE_CONSOLE_GAVE_UP, PASSCODE_TIMEOUT, PASSCODE_TOO_MANY,
};
use ps4upload_rp::StreamReport;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::rp::{Ask, NoStart, Session, LOG};
use crate::rp_ws::{
    Out, Phase, Shared, FLAG_KEYFRAME, KIND_AUDIO, KIND_AUDIO_HEADER, KIND_VIDEO,
    KIND_VIDEO_HEADER, RECORD_HEADER,
};
use crate::AppState;

/// Pictures queued for a page: ~170 ms at 60 fps. Only a page that is held up fills it (the queue
/// is empty while it keeps up, so it adds no delay then), and a full queue costs every frame up to
/// the next keyframe: a freeze of a second or more (seen on a Mac: a page held up 50-200 ms about
/// ten times an hour). The page works through a short backlog itself and shows the newest
/// (remotePlayStream.ts BacklogGate), so riding out the hiccup is far shorter than the skip.
pub(crate) const VIDEO_QUEUE: usize = 10;
/// For a page in low-latency mode: ~130 ms at 60 fps. It was 2 (33 ms): every hiccup longer than
/// that became a freeze to the next keyframe.
pub(crate) const VIDEO_QUEUE_LOW_LATENCY: usize = 8;
/// Sound (100 frames a second), status, rumble and light bar waiting for a page.
const CTL_QUEUE: usize = 512;
/// Page → engine: one microphone Opus packet.
pub(crate) const KIND_MIC: u8 = 5;
/// Engine → page: an access unit after the engine's time.
const KIND_VIDEO_TIMED: u8 = 7;
/// How long a session waits for a page after the last one left, when its start did not say.
const KEEP_ALIVE_S: u64 = 60;
/// A start while the last session is finishing: asked to look again this soon.
const STOPPING_RETRY_S: u64 = 2;
/// How long a page has to send its start message.
const START_WAIT: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ What a page is sent

/// How a page takes the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wire {
    /// The older form: each record with its 10-byte header (rp_ws.rs).
    Records,
    /// The app's player: `[kind][payload]`, pictures as kind 7 when it asked for `timing`.
    Player { timing: bool },
}

/// What waits for one page.
pub(crate) struct PageQueue {
    wire: Wire,
    depth: usize,
    ctl: VecDeque<Message>,
    video: VecDeque<Message>,
    /// Nothing is of use to it until the next keyframe.
    need_key: bool,
    /// …because it fell behind (not because it just came).
    late: bool,
    /// The picture was off on this device at the last record.
    off: bool,
    ended: bool,
}

impl PageQueue {
    pub(crate) fn new(wire: Wire, depth: usize) -> Self {
        PageQueue {
            wire,
            depth: depth.max(1),
            ctl: VecDeque::new(),
            video: VecDeque::new(),
            need_key: true,
            late: false,
            off: false,
            ended: false,
        }
    }

    pub(crate) fn wire(&self) -> Wire {
        self.wire
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.ctl.is_empty() && self.video.is_empty()
    }

    /// The session is over, and said.
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// The next message: sound and status first, so a big keyframe does not hold up sound.
    pub(crate) fn pop(&mut self) -> Option<Message> {
        self.ctl.pop_front().or_else(|| self.video.pop_front())
    }

    fn say(&mut self, t: String) {
        self.ctl.push_back(Message::Text(t.into()));
    }

    fn headers(&mut self, sh: &Shared) {
        let (v, a) = sh.headers();
        for b in [v, a].into_iter().flatten() {
            if let Some(m) = self.record(&b, sh) {
                self.ctl.push_back(m);
            }
        }
    }

    /// What a page that just came is told: where the session is, the headers a decoder needs, the
    /// keyboard if it is open.
    pub(crate) fn first(&mut self, sh: &Shared) {
        let player = self.wire != Wire::Records;
        if !player {
            self.say(sh.stage_text());
        }
        self.off = sh.picture_off();
        if !self.off {
            self.headers(sh);
        } else {
            self.say(json!({ "picture": false }).to_string());
        }
        if player {
            if sh.phase() == Phase::Streaming {
                self.say(json!({ "stage": "first_frame", "attached": true }).to_string());
            }
            if let Some(retry) = sh.passcode_asked() {
                self.say(Shared::passcode_text(retry));
            }
        }
        if let Some(t) = sh.keyboard_open() {
            self.say(json!({ "keyboard": { "open": true, "text": t } }).to_string());
        }
    }

    /// The page fell so far behind that the stream went on without it.
    pub(crate) fn behind(&mut self, sh: &Shared) {
        sh.note_page_skip();
        self.need_key = true;
        self.late = true;
        sh.ask_keyframe();
    }

    /// A record in this page's form.
    fn record(&self, b: &Bytes, sh: &Shared) -> Option<Message> {
        let payload = b.get(RECORD_HEADER..)?;
        let Wire::Player { timing } = self.wire else {
            return Some(Message::Binary(b.clone()));
        };
        let mut v = Vec::with_capacity(9 + payload.len());
        if b[0] == KIND_VIDEO && timing {
            let t = u64::from_be_bytes(b[2..RECORD_HEADER].try_into().ok()?);
            v.push(KIND_VIDEO_TIMED);
            v.extend_from_slice(&sh.engine_time(t).to_be_bytes());
        } else {
            v.push(b[0]);
        }
        v.extend_from_slice(payload);
        Some(Message::Binary(v.into()))
    }

    /// One thing the session sends out.
    pub(crate) fn push(&mut self, o: Out, sh: &Shared) {
        match o {
            Out::Lost => {}
            Out::Text(t) => self.say(t),
            Out::Old(t) => {
                if self.wire == Wire::Records {
                    self.say(t);
                }
            }
            Out::Page(t) => {
                if self.wire != Wire::Records {
                    self.say(t);
                }
            }
            Out::End(t) => {
                self.video.clear();
                self.ended = true;
                self.say(if self.wire == Wire::Records {
                    t
                } else {
                    sh.last_word().to_string()
                });
            }
            Out::Audio(b, index) => {
                if !self.on(sh) || self.ctl.len() >= CTL_QUEUE {
                    return;
                }
                let m = match self.wire {
                    Wire::Records => Message::Binary(b),
                    Wire::Player { .. } => {
                        let Some(opus) = b.get(RECORD_HEADER..) else {
                            return;
                        };
                        let mut v = Vec::with_capacity(3 + opus.len());
                        v.push(KIND_AUDIO);
                        v.extend_from_slice(&index.to_be_bytes());
                        v.extend_from_slice(opus);
                        Message::Binary(v.into())
                    }
                };
                self.ctl.push_back(m);
            }
            Out::Bin(b) => {
                if b.len() < RECORD_HEADER || !self.on(sh) {
                    return;
                }
                if matches!(b[0], KIND_VIDEO_HEADER | KIND_AUDIO_HEADER) {
                    if let Some(m) = self.record(&b, sh) {
                        self.ctl.push_back(m);
                    }
                    return;
                }
                let key = b[1] & FLAG_KEYFRAME != 0;
                if self.need_key && !key {
                    sh.ask_keyframe();
                    if self.late {
                        sh.note_page_skip();
                    }
                    return;
                }
                self.need_key = false;
                self.late = false;
                if self.video.len() >= self.depth {
                    // It is behind: skip to the next keyframe rather than queue.
                    self.behind(sh);
                    return;
                }
                if let Some(m) = self.record(&b, sh) {
                    self.video.push_back(m);
                }
            }
        }
    }

    /// The picture is on here; just back on, the headers come first.
    fn on(&mut self, sh: &Shared) -> bool {
        if sh.picture_off() {
            self.off = true;
            return false;
        }
        if std::mem::take(&mut self.off) {
            self.need_key = true;
            self.late = false;
            self.headers(sh);
            sh.ask_keyframe();
        }
        true
    }
}

// ------------------------------------------------------------------ The player's socket

/// The player's first message.
#[derive(Debug, Default, Deserialize)]
struct StartMsg {
    #[serde(default, alias = "console", alias = "addr")]
    host: String,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    fps: Option<u32>,
    #[serde(default)]
    bitrate_kbps: Option<u32>,
    #[serde(default)]
    keep_alive_s: Option<u64>,
    #[serde(default)]
    attach_only: bool,
    #[serde(default)]
    mic: bool,
    #[serde(default)]
    low_latency: bool,
    #[serde(default)]
    replay_s: Option<u64>,
    #[serde(default)]
    timing: bool,
    #[serde(default)]
    keyboard: bool,
    #[serde(default)]
    picture: Option<bool>,
    /// Which paired user to play as (rp_users.rs): an id, a name or a number; or that user's
    /// account id. Left out, the chosen user.
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    account_id: Option<String>,
}

impl StartMsg {
    fn depth(&self) -> usize {
        if self.low_latency {
            VIDEO_QUEUE_LOW_LATENCY
        } else {
            VIDEO_QUEUE
        }
    }

    fn ask(&self) -> Ask {
        Ask {
            height: self.height.unwrap_or(720),
            fps: self.fps.unwrap_or(60),
            bitrate_kbps: self.bitrate_kbps,
            keyboard: self.keyboard,
            mic: self.mic,
            keep_alive_s: self.keep_alive_s.unwrap_or(KEEP_ALIVE_S),
            replay_s: self.replay_s,
            by_page: true,
            user: self.who().map(str::to_string),
        }
    }

    fn who(&self) -> Option<&str> {
        [&self.user, &self.account_id]
            .into_iter()
            .filter_map(|u| u.as_deref().map(str::trim))
            .find(|u| !u.is_empty())
    }
}

pub(crate) async fn close(socket: &mut WebSocket, reason: &'static str) {
    crate::room_rp::send_limited(
        socket,
        Message::Close(Some(CloseFrame {
            code: 1000,
            reason: reason.into(),
        })),
    )
    .await;
}

async fn refuse(socket: &mut WebSocket, v: Value, reason: &'static str) {
    crate::room_rp::send_limited(socket, Message::Text(v.to_string().into())).await;
    close(socket, reason).await;
}

fn busy() -> Value {
    json!({
        "stage": "error",
        "code": "busy",
        "retry_s": STOPPING_RETRY_S,
        "error": "the last session is still finishing",
    })
}

/// What a player is told when its start could not begin.
fn no_start(e: &NoStart) -> Value {
    let (code, error) = match e {
        NoStart::NotPaired => (
            "pairing_unknown",
            "This PS4 is not paired for Remote Play yet. Pair it with the PIN from the PS4 first.",
        ),
        NoStart::NoSuchUser(_) => (
            "pairing_unknown",
            "That user of this PS4 is not paired for Remote Play here. Sign in to it on the PS4, then pair.",
        ),
        NoStart::Damaged => (
            "pairing_unknown",
            "The saved pairing for this PS4 is damaged. Forget it and pair again.",
        ),
        NoStart::Busy(_) => return busy(),
        NoStart::NoDataDir => (
            "other",
            "the engine has no data folder to keep the pairing in (set PS4UPLOAD_DATA_DIR)",
        ),
        NoStart::Spawn(e) => ("other", e.as_str()),
    };
    json!({ "stage": "error", "code": code, "error": error })
}

/// One player, from its start message to its end.
pub(crate) async fn page(mut socket: WebSocket, st: AppState) {
    let first = tokio::time::timeout(START_WAIT, socket.recv()).await;
    let Ok(Some(Ok(Message::Text(t)))) = first else {
        return;
    };
    let start: StartMsg = match serde_json::from_str(t.as_str()) {
        Ok(s) => s,
        Err(e) => {
            let v = json!({ "stage": "error", "error": format!("bad start: {e}") });
            return refuse(&mut socket, v, "bad start").await;
        }
    };
    // A console named with its port (`10.0.0.2:9130`, as other calls take it) is that console.
    let host = ps4upload_rp::net::console_host(&start.host);
    if host.is_empty() {
        let v = json!({ "stage": "error", "error": "bad start: host is required" });
        return refuse(&mut socket, v, "bad start").await;
    }
    let gone = || json!({ "stage": "ended", "reason": "no session" });
    // One on its way out is waited for a little: joining it would end with it.
    if !start.attach_only {
        crate::rp::wait_for_ending(&st.rp, &host).await;
    }
    let running = st.rp.get(&host).filter(|s| s.shared.phase() != Phase::Idle);
    let session = match running {
        Some(s) if crate::rp::ending(&s) => {
            let v = if start.attach_only { gone() } else { busy() };
            return refuse(&mut socket, v, "stopping").await;
        }
        Some(s) if !start.attach_only && crate::rp::plays_as_another(&st, &s, start.who()) => {
            let v = json!({
                "stage": "error",
                "code": "busy_user",
                "user": s.user().map(|w| w.name.clone()),
                "error": "Remote Play already runs with this PS4 as another user",
            });
            return refuse(&mut socket, v, "busy").await;
        }
        Some(s) => s,
        None if start.attach_only => return refuse(&mut socket, gone(), "no session").await,
        None => match crate::rp::begin(&st, &host, start.ask()) {
            Ok(s) => s,
            // Two pages starting at once: the second joins the first.
            Err(NoStart::Busy(s)) if !crate::rp::ending(&s) => s,
            Err(e) => return refuse(&mut socket, no_start(&e), "not started").await,
        },
    };
    if let Some(on) = start.picture {
        session.set_picture(on);
    }
    let wire = Wire::Player {
        timing: start.timing,
    };
    crate::rp_ws::show(socket, session, wire, start.depth()).await;
}

/// The parts of a page's message that not every page sends: the picture on this device, what
/// feeds the controller, what its decoder did, the keyboard and mouse. Returns an answer, if one
/// is due.
pub(crate) fn on_extras(session: &Session, t: &str) -> Option<String> {
    // Most messages are pad states and pings: only parse what may be one of these.
    if !["\"picture\"", "\"pad_from\"", "\"decoder\"", "\"kbm\""]
        .iter()
        .any(|k| t.contains(k))
    {
        return None;
    }
    #[derive(Deserialize)]
    struct Extras {
        #[serde(default)]
        picture: Option<bool>,
        #[serde(default)]
        pad_from: Option<Value>,
        #[serde(default)]
        decoder: Option<Value>,
        #[serde(default)]
        kbm: Option<Value>,
    }
    let m: Extras = serde_json::from_str(t).ok()?;
    if let Some(on) = m.picture {
        session.set_picture(on);
    }
    if let Some(v) = &m.pad_from {
        session.shared.set_pad_from(pad_from(v));
    }
    if let Some(v) = m.decoder {
        note_decoder(session, v);
    }
    m.kbm.map(|_| {
        json!({ "kbm": {
            "on": false,
            "mouse": false,
            "keyboard": false,
            "err": "not_supported",
            "reason": "A PS4 takes no keyboard and mouse over Remote Play.",
        } })
        .to_string()
    })
}

/// What the page said its decoder did: kept with the session for a bug report, and logged. Only
/// plain facts come: names, codec strings, sizes, error text.
fn note_decoder(session: &Session, mut ev: Value) {
    if !ev.is_object() {
        return;
    }
    let text = ev.to_string();
    if text.len() > 2048 {
        return;
    }
    ev["unix_ms"] = crate::logs::now_ms().into();
    let failed = ev
        .get("event")
        .and_then(Value::as_str)
        .is_some_and(|e| e.contains("error") || e.contains("fail"));
    // Logged only while the session's list has room: a page that failed on every frame would
    // otherwise fill the log.
    if !session.shared.note_decoder(ev) {
        return;
    }
    let host = &session.addr;
    if failed {
        ps4upload_core::clog!(Warn, LOG, "{host}: the page's decoder: {text}");
    } else {
        ps4upload_core::clog!(Info, LOG, "{host}: the page's decoder: {text}");
    }
}

fn short(v: Option<&Value>, max: usize) -> Option<String> {
    v.and_then(Value::as_str)
        .map(|s| s.chars().take(max).collect::<String>())
        .filter(|s| !s.is_empty())
}

/// What the page says feeds its controller: `{inputs: [...], pads: [{id, mapping, profile,
/// reader, axes, buttons, rest_end}]}`. Only those fields are kept, short.
fn pad_from(v: &Value) -> Value {
    const INPUTS: [&str; 6] = [
        "controller",
        "keys",
        "touch",
        "phone",
        "controls",
        "touchpad",
    ];
    let list = |k: &str| v.get(k).and_then(Value::as_array).into_iter().flatten();
    let inputs: Vec<&str> = list("inputs")
        .filter_map(Value::as_str)
        .filter_map(|s| INPUTS.iter().find(|k| **k == s).copied())
        .take(INPUTS.len())
        .collect();
    let pads: Vec<Value> = list("pads")
        .take(4)
        .map(|p| {
            let count = |k: &str| p.get(k).and_then(Value::as_u64).map(|n| n.min(255));
            let rest_end = short(p.get("rest_end"), 24)
                .filter(|s| s.chars().all(|c| c.is_ascii_digit() || c == ','));
            json!({
                "id": short(p.get("id"), 96),
                "mapping": short(p.get("mapping"), 16),
                "profile": short(p.get("profile"), 16),
                "reader": short(p.get("reader"), 16),
                "axes": count("axes"),
                "buttons": count("buttons"),
                "rest_end": rest_end,
            })
        })
        .collect();
    json!({ "inputs": inputs, "pads": pads })
}

// ------------------------------------------------------------------ How a session ended

/// In the engine's data folder: `{host: ended_unix_ms}`. When this engine's last session with
/// each console ended, kept on disk: the app restarting between a stop and the next start must
/// not turn our own session the PS4 still holds into "another device".
const SLOT_FILE: &str = "rp-last-session.json";

/// How long after our own session a closed start is still put down to it.
const OURS_FOR: Duration = Duration::from_secs(20 * 60);

/// Closed starts in a row (each waited out) before the player stops waiting by itself and says
/// the PS4 has not let go: about 5 minutes of asking.
const HELD_AFTER: u32 = 5;

/// When our sessions ended, by console, in Unix ms. Read from disk once.
#[derive(Default)]
pub(crate) struct Slots(Mutex<Option<HashMap<String, u64>>>);

fn slot_file(dir: Option<&Path>) -> Option<PathBuf> {
    dir.map(|d| d.join(SLOT_FILE))
}

fn read_slot_file(p: &Path) -> HashMap<String, u64> {
    std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

impl Slots {
    fn with<R>(&self, dir: Option<&Path>, f: impl FnOnce(&mut HashMap<String, u64>) -> R) -> R {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(|| {
            slot_file(dir)
                .map(|p| read_slot_file(&p))
                .unwrap_or_default()
        }))
    }

    /// Our session with `host` ended now.
    fn note(&self, dir: Option<&Path>, host: &str) {
        let now = crate::logs::now_ms();
        self.with(dir, |m| {
            m.insert(host.to_string(), now);
            m.retain(|_, t| now.saturating_sub(*t) < OURS_FOR.as_millis() as u64 * 3);
            if let (Some(p), Ok(body)) = (slot_file(dir), serde_json::to_vec(m)) {
                let _ = std::fs::write(p, body);
            }
        });
    }

    fn since(&self, dir: Option<&Path>, host: &str) -> Option<Duration> {
        let now = crate::logs::now_ms();
        self.with(dir, |m| m.get(host).copied())
            .map(|t| Duration::from_millis(now.saturating_sub(t)))
    }

    /// Session init closed with no reply. When our own session with this console ended within
    /// [`OURS_FOR`], it is that session still being let go: "busy" with the wait, and the player
    /// starts again by itself, up to [`HELD_AFTER`] closed answers in a row, then "held".
    /// Otherwise "in use" by another device. None for any other error.
    fn held(&self, dir: Option<&Path>, host: &str, e: &anyhow::Error) -> Option<Value> {
        let text = format!("{e:#}");
        if !text.contains(ps4upload_rp::rp_session::SESSION_INIT_CLOSED) {
            return None;
        }
        let closed = e
            .downcast_ref::<InitClosed>()
            .copied()
            .unwrap_or(InitClosed {
                in_a_row: 1,
                wait: closed_wait(1),
            });
        Some(slot_held(self.since(dir, host), closed, &text))
    }
}

fn slot_held(since_ours: Option<Duration>, closed: InitClosed, text: &str) -> Value {
    let retry_s = closed.wait.as_secs().max(1);
    let (code, retry) = match since_ours {
        Some(d) if d < OURS_FOR && closed.in_a_row > HELD_AFTER => ("held", None),
        Some(d) if d < OURS_FOR => ("busy", Some(retry_s)),
        _ => ("in_use", Some(retry_s)),
    };
    json!({
        "stage": "error",
        "code": code,
        "retry_s": retry,
        // How long since our own last session with this console ended, when there was one.
        "since_ours_s": since_ours.map(|d| d.as_secs()),
        "error": text,
    })
}

/// Whether a session that ended with `end` had the console's slot, which the console keeps a
/// while after: one that ended, given the slot (not one stopped during the wake), or one lost
/// mid-stream.
fn ended_holding_the_slot(end: &Value, slot_taken: bool) -> bool {
    (end["stage"] == "ended" && slot_taken) || end["code"] == "lost"
}

/// How long to leave the console alone after it refused a control connection with 80108bff.
const CONTROL_REFUSED_RETRY_S: u64 = 36;

/// Session-init refusals that mean the console does not recognise this app's pairing.
const PAIRING_UNKNOWN_REASONS: [&str; 2] = ["80108b26", "80108b02"];

fn pairing_unknown(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("session init refused") && PAIRING_UNKNOWN_REASONS.iter().any(|r| t.contains(r))
}

/// An error as the player shows it: a stable `code` to pick the plain message from, plus the raw
/// text for the details line.
pub(crate) fn error_status(e: &anyhow::Error) -> Value {
    let text = format!("{e:#}");
    let (code, retry_s) = match e.downcast_ref::<NotReady>() {
        Some(NotReady::Busy(d) | NotReady::Waking(d)) => ("busy", Some(d.as_secs().max(1))),
        Some(NotReady::InUse(d)) => ("in_use", Some(d.as_secs().max(1))),
        Some(NotReady::Standby) => ("asleep", None),
        Some(NotReady::Unreachable) => ("unreachable", None),
        // 80108bff: the console hands out a session and then refuses its control connection while it
        // is still letting go of the last one, or still starting (seen on a PS4 Pro, FW 9.00: the
        // same keys were taken 35 s later). Waited out, not a wrong pairing.
        None if text.contains("refused the control session") && text.contains("80108bff") => {
            ("busy", Some(CONTROL_REFUSED_RETRY_S))
        }
        None if text.contains("refused the control session") => ("keys", None),
        // Session init answers 80108b12 while the console's own Remote Play switch is off.
        // Or nothing listens there at all.
        None if text.contains("80108b12")
            || text.contains(ps4upload_rp::rp_session::NOT_LISTENING) =>
        {
            ("rp_off", None)
        }
        // The console no longer knows this app's pairing. The saved keys are kept; the user
        // pairs again.
        None if pairing_unknown(&text) => ("pairing_unknown", None),
        // Any other refusal at session init: a code nobody has explained yet.
        None if text.contains("session init refused") => ("refused", None),
        None if text.contains("did not wake") => ("wake_failed", None),
        None if text.contains(PASSCODE_CANCELLED) => ("passcode_cancelled", None),
        None if text.contains(PASSCODE_TOO_MANY) => ("passcode_too_many", None),
        None if text.contains(PASSCODE_TIMEOUT) || text.contains(PASSCODE_CONSOLE_GAVE_UP) => {
            ("passcode_timeout", None)
        }
        None if text.contains("Nagare") || text.contains("AvCap") => ("video_refused", None),
        // The console took the session and then never finished starting it.
        None if text.contains(CTRL_NO_SESSION_ID)
            || text.contains(CTRL_CLOSED_BEFORE_SESSION_ID) =>
        {
            ("no_session_id", None)
        }
        // Mid-stream: the console went quiet or closed the control connection.
        None if text.contains("console stopped sending")
            || text.contains("closed the Remote Play control connection") =>
        {
            ("lost", None)
        }
        None => ("other", None),
    };
    json!({ "stage": "error", "code": code, "retry_s": retry_s, "error": text })
}

/// A session's last word to its player, and the console's slot remembered when it held it.
pub(crate) fn last_word(
    slots: &Slots,
    dir: Option<&Path>,
    host: &str,
    r: &anyhow::Result<StreamReport>,
    page_skips: u64,
) -> Value {
    let host = &ps4upload_rp::net::console_host(host);
    let end = match r {
        Ok(rep) => json!({
            "stage": "ended",
            "frames": rep.video.frames,
            "dropped": rep.video.frames_dropped,
            "rebuilt": rep.video.frames_recovered,
            "audio_frames": rep.audio_frames,
            "audio_other_codec": rep.audio_other_codec,
            "audio_header": rep.audio_header,
            "units_seen": rep.units_seen,
            "loss_seen": rep.loss_seen,
            "loss_reported": rep.loss_reported,
            "loss_eased": rep.loss_eased,
            "video_mb": rep.video.bytes as f64 / 1e6,
            "bad_mac": rep.av_bad_mac,
            "data_resent": rep.data_resent,
            "data_given_up": rep.data_given_up,
            "io_soft_errors": rep.io_soft_errors,
            "ws_dropped": page_skips,
            "reason": rep.disconnect_reason,
            // Our stop: how long the console took to acknowledge our goodbye (null: it never
            // did, or the stream ended another way).
            "bye_acked_ms": rep.disconnect_acked_ms,
        }),
        Err(e) => slots.held(dir, host, e).unwrap_or_else(|| error_status(e)),
    };
    let slot_taken = matches!(r, Ok(rep) if rep.slot_taken);
    if ended_holding_the_slot(&end, slot_taken) {
        slots.note(dir, host);
    }
    end
}

#[cfg(test)]
#[path = "rp_page_tests.rs"]
mod tests;
