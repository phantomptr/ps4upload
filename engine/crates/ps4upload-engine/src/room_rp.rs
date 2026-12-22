// SPDX-License-Identifier: AGPL-3.0-only
// The fan-out below is ported from PS5Upload's engine (rp_stream_api.rs), which carries the
// AGPL-3.0-only Remote Play streaming code. Licensed under the GNU AGPL v3.0
// (LICENSES/AGPL-3.0.txt).
//! Play Together's side of a Remote Play session (rp.rs, rp_ws.rs): what the room code (join.rs,
//! pad_link.rs) needs of the session being played, in one place.
//!
//! * **Pictures and sound for guests.** Each guest (a player or a viewer) and each phone that
//!   watches gets its own bounded queues, fed from the session's records (`Shared::subscribe`) by
//!   one task per session: `[kind][payload]` binary messages, kind 0 the video header (Annex-B
//!   SPS/PPS), 1 one H.264 access unit (7 the same with the engine's time first, u64 BE µs, for a
//!   client that asked for `timing`), 3 the audio header, 4 one Opus packet. A guest that falls
//!   behind skips to the next keyframe on its own; a keyframe is asked of the PS4 on the guests'
//!   behalf at most once per [`GUEST_KEY_GAP`], and a viewer never causes one by itself (only
//!   after [`VIEWER_KEY_WAIT`] with none, at most once per [`VIEWER_KEY_GAP`]).
//! * **The controller.** PS4 Remote Play carries **one** controller: the session's own. There is
//!   no virtual controller per guest on a PS4 (vpad.rs), so one guest at a time plays, on that
//!   controller (join.rs `STREAM_SEAT`), and the others watch until it is their turn. A guest
//!   gets it when nobody on the host's side uses it (no page of the host's shows the session) or
//!   when the host passes it (`POST /api/join/seat {"to": "pass"}`); while a guest has it, the
//!   host's page input is dropped, and the host takes it back by moving the guest to watching.
//!   Phones linked as controllers (pad_link.rs) are merged into the same controller.
//!
//! Not tried on a PS4 yet.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::ws::Message;
use ps4upload_rp::ControllerState;
use tokio::sync::{broadcast, mpsc};

use crate::rp::{RpState, Session};
use crate::rp_ws::{Out, Phase, Shared, RECORD_HEADER};
use crate::AppState;

/// Frames queued for a watcher before it is skipped to the next keyframe (about 2 s at 60 fps).
const SPECTATOR_QUEUE: usize = 120;
/// The least time between keyframes asked for on behalf of guests: the PS4 has one stream, and
/// each keyframe costs everyone's picture some quality, so one guest who can't keep up must not
/// set the rate.
pub(crate) const GUEST_KEY_GAP: Duration = Duration::from_secs(2);
/// …and for one who keeps falling behind: this many skips, each within [`LAG_FORGIVEN`] of the
/// last, and it gets a keyframe this rarely.
pub(crate) const LAG_SKIPS: u32 = 3;
pub(crate) const LAGGING_KEY_GAP: Duration = Duration::from_secs(5);
/// …but an internet guest's link falls behind in bursts after a loss: the every-guest gap only.
pub(crate) const INTERNET_LAGGING_KEY_GAP: Duration = GUEST_KEY_GAP;
pub(crate) const LAG_FORGIVEN: Duration = Duration::from_secs(10);
/// Pictures queued for a viewer before it skips to the next keyframe (half a second at 60 fps).
pub(crate) const VIEWER_QUEUE: usize = 30;
/// A viewer starts at the next keyframe that comes anyway; only when none came for this long is
/// one asked for, for every waiting viewer together.
pub(crate) const VIEWER_KEY_WAIT: Duration = Duration::from_secs(3);
/// …and all viewers together cause at most one keyframe in this long.
pub(crate) const VIEWER_KEY_GAP: Duration = Duration::from_secs(10);
/// How often a guest's or phone's socket hears a WebSocket ping.
pub(crate) const PEER_PING_EVERY: Duration =
    Duration::from_millis(if cfg!(test) { 100 } else { 1000 });
/// Pings in a row with nothing back at all: a device that vanished without closing.
pub(crate) const PEER_QUIET_PINGS: u32 = 5;
/// A write this slow: nothing has drained the socket for that long.
pub(crate) const PEER_SEND_STALL: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// The binary kind of a picture with the engine's time first.
const KIND_VIDEO_TIMED: u8 = 7;

/// The engine's state (set when the router is built, lib.rs), and the runtime that serves it.
type Attached = (AppState, Option<tokio::runtime::Handle>);
static APP: Mutex<Option<Attached>> = Mutex::new(None);

/// The engine's state, for the room code. The newest router's wins (one per engine; tests build
/// several).
pub fn attach(st: AppState) {
    let rt = tokio::runtime::Handle::try_current().ok();
    if let Ok(mut g) = APP.lock() {
        *g = Some((st, rt));
    }
}

/// The engine's state (None: no router built yet).
pub(crate) fn state() -> Option<AppState> {
    APP.lock().ok()?.as_ref().map(|(s, _)| s.clone())
}

/// The picture the person last started Remote Play with on `console` since this engine started:
/// height and frame rate.
pub(crate) fn last_picture(console: &str) -> Option<(u32, u32)> {
    rp()?.last_start(console).map(|a| (a.height, a.fps))
}

pub(crate) fn rp() -> Option<Arc<RpState>> {
    APP.lock().ok()?.as_ref().map(|(s, _)| s.rp.clone())
}

/// One helper call from a thread that is not the runtime's (vpad.rs, the guest controllers'
/// link thread), waited for at most `timeout` and a little. None: the engine has no helper
/// connection (no data folder, or no router built yet).
pub(crate) fn helper_call(
    console: &str,
    method: u16,
    body: Vec<u8>,
    timeout: Duration,
) -> Option<Result<Vec<u8>, ava1::Ava1Error>> {
    let (st, rt) = APP.lock().ok().and_then(|g| g.clone())?;
    let (client, rt) = (st.client.clone()?, rt?);
    let addr = console.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    rt.spawn(async move {
        let _ = tx.send(client.call(&addr, method, &body, timeout).await);
    });
    rx.recv_timeout(timeout + Duration::from_secs(1)).ok()
}

/// A notification on `console`'s screen (a guest asks to join while the host is in a game).
/// Best effort, never waited for.
pub(crate) fn toast(console: &str, text: &str) {
    let Some((st, Some(rt))) = APP.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let Some(text) = crate::messages::toast_text(text) else {
        return;
    };
    let addr = console.to_string();
    rt.spawn(async move {
        let _ = crate::api::text_call_pub(
            &st,
            Some(addr),
            ps4upload_ava1::gen::METHOD_TOAST_SEND,
            serde_json::json!({ "text": text }),
        )
        .await;
    });
}

/// Sends `m` (on a LAN WebSocket, or an internet peer's data channel); false when the socket is
/// gone or stuck.
pub(crate) async fn send_limited<S: crate::join::GuestSocket>(socket: &mut S, m: Message) -> bool {
    matches!(
        tokio::time::timeout(PEER_SEND_STALL, crate::join::GuestSocket::send(socket, m)).await,
        Ok(Ok(()))
    )
}

/// The engine's clock for latency stamps: µs since the first time it was read, monotonic.
pub(crate) fn engine_us() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// One console however it is spelled (`10.0.0.2`, `10.0.0.2:9295`, `[::1]:9295`).
pub(crate) fn host_key(console: &str) -> String {
    let console = console.trim();
    if let Some(rest) = console.strip_prefix('[') {
        if let Some(i) = rest.find(']') {
            return format!("[{}]", &rest[..i]);
        }
        return console.to_string();
    }
    match console.split_once(':') {
        Some((h, port)) if !port.contains(':') => h.to_string(),
        _ => console.to_string(),
    }
}

fn same_console(a: &str, b: &str) -> bool {
    host_key(a) == host_key(b)
}

// ------------------------------------------------------------------------- The session

/// The session running for `host` (not idle, not ending).
fn session_on(host: &str) -> Option<Arc<Session>> {
    // Its own, not the newest there is: another PS4 may be streaming too.
    rp()?.running_on(|addr| same_console(addr, host))
}

/// The session being played, if any (the newest running).
fn live() -> Option<Arc<Session>> {
    rp()?.running()
}

/// The console being played, if any.
pub(crate) fn live_host() -> Option<String> {
    #[cfg(test)]
    if let Some(f) = test_fan() {
        return Some(f.host.clone());
    }
    live().map(|s| s.addr.clone())
}

/// The console being played and whether that session is on its way out.
pub(crate) fn live_brief() -> Option<(String, bool)> {
    let s = rp()?.running()?;
    let ending = s.shared.phase() == Phase::Ending || s.shared.stop_requested();
    Some((s.addr.clone(), ending))
}

/// The session running for `host`: its id (a new id is a new session), or None.
pub(crate) fn live_session(host: &str) -> Option<u64> {
    #[cfg(test)]
    if let Some(f) = test_fan().filter(|f| same_console(&f.host, host)) {
        return Some(f.session);
    }
    session_on(host).map(|s| s.id)
}

/// The session running for `host`: its codec (always "h264" on a PS4) and bitrate (kbit/s).
pub(crate) fn live_video(host: &str) -> Option<(&'static str, u32)> {
    #[cfg(test)]
    if test_fan().is_some_and(|f| same_console(&f.host, host)) {
        return Some(("h264", ps4upload_rp::StreamConfig::default().bitrate_kbps));
    }
    session_on(host).map(|s| ("h264", s.cfg.bitrate_kbps))
}

/// What a phone is told about the session: null when none runs.
pub(crate) fn live_state() -> serde_json::Value {
    let Some(s) = live() else {
        return serde_json::Value::Null;
    };
    serde_json::json!({
        "host": s.addr,
        "session": s.id,
        "playing": s.shared.phase() == Phase::Streaming,
        "attached": s.shared.viewer_count() > 0,
        "passcode": s.shared.passcode_asked().is_some(),
        "picture": !s.shared.picture_off(),
        "stopping": s.shared.stop_requested(),
        "stats": s.shared.stats(),
    })
}

/// The engine's round trip to the PS4 of `host`'s running session, ms, at least 1. None until
/// measured, or with no session.
pub(crate) fn console_rtt_ms(host: &str) -> Option<u32> {
    #[cfg(test)]
    if let Some(f) = test_fan().filter(|f| same_console(&f.host, host)) {
        return f.test_rtt.lock().ok().and_then(|g| *g);
    }
    let ms = session_on(host)?.shared.stats()?.console_rtt_ms?;
    Some((ms.round() as u32).max(1))
}

/// When no page of the host's showed each session since (host key → (session, since)).
static AWAY: Mutex<Option<HashMap<String, (u64, Instant)>>> = Mutex::new(None);

/// How long the host has had no page attached to `console`'s session. None: a page is attached,
/// or no session runs for that console.
pub(crate) fn host_away(console: &str) -> Option<Duration> {
    #[cfg(test)]
    if let Some(f) = test_fan().filter(|f| same_console(&f.host, console)) {
        return f.test_away.lock().ok().and_then(|g| g.map(|t| t.elapsed()));
    }
    let s = session_on(console)?;
    let key = host_key(console);
    let mut g = AWAY.lock().ok()?;
    let map = g.get_or_insert_with(HashMap::new);
    if s.shared.viewer_count() > 0 {
        map.remove(&key);
        return None;
    }
    let e = map.entry(key).or_insert((s.id, Instant::now()));
    if e.0 != s.id {
        *e = (s.id, Instant::now());
    }
    Some(e.1.elapsed())
}

// ------------------------------------------------------------------------- The controller

/// The phones' controllers (pad_link.rs), by phone, for one session (a new session starts with
/// none held).
type Phones = (u64, HashMap<u64, ControllerState>);
static PHONES: Mutex<Option<Phones>> = Mutex::new(None);

/// A phone's controller changed (pad_link.rs); merged into the session's controller. Dropped
/// when no session runs.
pub(crate) fn push_pad(source: u64, state: Option<ControllerState>) {
    #[cfg(test)]
    let session = test_fan().map(|f| f.session).unwrap_or(0);
    #[cfg(not(test))]
    let session = live().map(|s| s.id).unwrap_or(0);
    let merged = {
        let Ok(mut g) = PHONES.lock() else {
            return;
        };
        let (held_for, map) = g.get_or_insert_with(|| (session, HashMap::new()));
        if *held_for != session {
            *held_for = session;
            map.clear();
        }
        match state {
            Some(s) => {
                map.insert(source, s);
            }
            None => {
                map.remove(&source);
            }
        }
        map.values()
            .copied()
            .reduce(|a, b| crate::rp_auto::merge(&a, &b))
    };
    #[cfg(test)]
    if let Some(f) = test_fan() {
        if let Some(s) = &f.test_rp {
            s.phones_pad(merged);
        }
        return;
    }
    if let Some(s) = live() {
        s.phones_pad(merged);
    }
}

/// The session whose controller `host`'s seat drives (in tests, the stand-in's own
/// [`Session`], so the seat rules and the pad mix are rp.rs's as they run).
fn seat_session(host: &str) -> Option<Arc<Session>> {
    #[cfg(test)]
    if let Some(f) = test_fan().filter(|f| same_console(&f.host, host)) {
        return f.test_rp.clone();
    }
    session_on(host)
}

/// A phone's keyboard & mouse for the page: a PS4 session takes none (dropped).
pub(crate) fn push_pad_kbm(_v: serde_json::Value) {}

/// Starts the host's stream on `console` again as the last session there was (its size, rate and
/// user; at `bitrate_kbps` when given), with no page attached: a page of the host's that comes
/// back joins it. With a bitrate, one that runs is stopped first and the new one starts once the
/// PS4 has let go (a quarter of a minute): `None`. Err: `running` (a session runs), `no_start`
/// (none started here before), `no_keys` (that user's pairing is gone).
pub(crate) fn restart_for_friends(
    console: &str,
    bitrate_kbps: Option<u32>,
) -> Result<Option<u64>, &'static str> {
    if cfg!(test) {
        return Err("test");
    }
    let (st, rt) = APP.lock().ok().and_then(|g| g.clone()).ok_or("no_start")?;
    let host = ps4upload_rp::net::console_host(console);
    let mut ask = st.rp.last_start(&host).ok_or("no_start")?;
    if bitrate_kbps.is_some() {
        ask.bitrate_kbps = bitrate_kbps;
    }
    let running = st.rp.get(&host).filter(|s| s.shared.phase() != Phase::Idle);
    if let Some(s) = running {
        let rt = rt.filter(|_| bitrate_kbps.is_some()).ok_or("running")?;
        s.stop();
        rt.spawn(async move {
            let until = Instant::now() + RESTART_WAIT;
            let free = || {
                st.rp
                    .get(&host)
                    .is_none_or(|s| s.shared.phase() == Phase::Idle)
                    && ps4upload_rp::rp_stream::guard::held_for(&host).is_none()
            };
            while !free() {
                if Instant::now() >= until {
                    ps4upload_core::clog!(
                        Warn,
                        crate::rp::LOG,
                        "{host}: the stream did not start again: the PS4 still holds the last one"
                    );
                    return;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if crate::rp::begin(&st, &host, ask).is_err() {
                ps4upload_core::clog!(
                    Warn,
                    crate::rp::LOG,
                    "{host}: the stream did not start again at the new rate"
                );
            }
        });
        return Ok(None);
    }
    match crate::rp::begin(&st, &host, ask) {
        Ok(s) => Ok(Some(s.id)),
        Err(crate::rp::NoStart::Busy(_)) => Err("running"),
        Err(
            crate::rp::NoStart::NotPaired
            | crate::rp::NoStart::NoSuchUser(_)
            | crate::rp::NoStart::Damaged,
        ) => Err("no_keys"),
        Err(_) => Err("failed"),
    }
}

/// The longest a restart waits for the session before it to be over and let go.
const RESTART_WAIT: Duration = Duration::from_secs(50);

/// Nobody on the host's side uses the session's controller: no page of the host's shows the
/// session, no phone holds anything on it, and no guest has it.
pub(crate) fn stream_seat_free(host: &str) -> bool {
    seat_state(host).is_some_and(|s| s.no_page && !s.phones && s.guest == 0 && !s.owner)
}

/// "It's me" (Play Rooms): free for the host playing from another device of theirs.
pub(crate) fn stream_seat_free_for_owner(host: &str) -> bool {
    stream_seat_free(host)
}

/// "It's me" keeps the controller: no page of the host's is attached and no phone plays.
pub(crate) fn stream_seat_kept_for_owner(host: &str) -> bool {
    seat_state(host).is_some_and(|s| s.no_page && !s.phones && !s.owner)
}

/// A guest on the session's controller may keep it: it was passed to them, or no page of the
/// host's is attached; and no linked phone plays (else the host's side needs it back).
pub(crate) fn stream_seat_kept(host: &str) -> bool {
    seat_state(host).is_some_and(|s| (s.passed || s.no_page) && !s.phones && !s.owner)
}

/// The host's side may pass the controller now: a session runs for `host` and no guest has it.
pub(crate) fn seat_passable(host: &str) -> bool {
    seat_state(host).is_some_and(|s| s.guest == 0 && !s.owner)
}

/// A guest has the session's controller, or no longer.
pub(crate) fn guest_seat(host: &str, guest: Option<u64>) {
    if let Some(s) = seat_session(host) {
        s.set_guest_seat(guest);
    }
}

/// Guest `guest` is out: the controller is let go if it is still theirs (a later guest's stays).
pub(crate) fn drop_guest_seat(host: &str, guest: u64) {
    if let Some(s) = seat_session(host) {
        s.drop_guest_seat(guest);
    }
}

/// The host passes the session's controller to `guest` and keeps watching. False with no session
/// running for `host` or another guest on it already.
pub(crate) fn pass_seat(host: &str, guest: u64) -> bool {
    seat_session(host).is_some_and(|s| s.pass_seat(guest))
}

/// Guest `guest`'s state on the session's controller (None: let go). Dropped unless they are the
/// one who has it.
pub(crate) fn push_guest_pad(host: &str, guest: u64, state: Option<ControllerState>) {
    if let Some(s) = seat_session(host) {
        s.guest_pad(guest, state);
    }
}

/// "Play as me": guest `guest` is the host on another device of theirs (None: nobody is). Their
/// input is one more source on the session's controller, beside the page's ([`push_owner_pad`]).
pub(crate) fn owner_seat(host: &str, guest: Option<u64>) {
    if let Some(s) = seat_session(host) {
        s.set_owner(guest);
    }
}

/// The host's other device's state on the session's controller (None: let go). Dropped unless
/// `guest` is the one [`owner_seat`] named.
pub(crate) fn push_owner_pad(host: &str, guest: u64, state: Option<ControllerState>) {
    if let Some(s) = seat_session(host) {
        s.owner_pad(guest, state);
    }
}

/// What the seat rules look at.
struct SeatState {
    no_page: bool,
    phones: bool,
    guest: u64,
    passed: bool,
    /// The host plays from another device of theirs.
    owner: bool,
}

fn phones_playing() -> bool {
    crate::pad_link::phones_playing()
}

fn seat_state(host: &str) -> Option<SeatState> {
    #[cfg(test)]
    if let Some(f) = test_fan().filter(|f| same_console(&f.host, host)) {
        let s = f.test_rp.as_ref()?;
        return Some(SeatState {
            no_page: f.test_page_off.load(Ordering::Relaxed),
            phones: phones_playing(),
            guest: s.guest_seat(),
            passed: s.seat_passed(),
            owner: s.owner() != 0,
        });
    }
    let s = session_on(host)?;
    Some(SeatState {
        no_page: s.shared.viewer_count() == 0 || s.shared.picture_off(),
        phones: phones_playing(),
        guest: s.guest_seat(),
        passed: s.seat_passed(),
        owner: s.owner() != 0,
    })
}

// ------------------------------------------------------------------------- Guests' feeds

/// A player's picture and sound (join.rs): the shallow video queue, everything else.
pub(crate) struct PlayerFeed {
    pub video: mpsc::Receiver<Message>,
    pub other: mpsc::Receiver<Message>,
    /// Always false on a PS4 (H.264 only).
    pub hevc: bool,
    /// The stream's bitrate, kbit/s.
    pub kbps: u32,
}

/// A Play Room guest's role as the stream needs it (join.rs flips it without a reconnect).
#[derive(Debug, Default)]
pub(crate) struct WatchOnly {
    /// A viewer: watches and hears, no seat. Never the reason for a keyframe on its own.
    pub on: AtomicBool,
    /// A viewer whose pictures and sound are held back (players come first, or the host said so).
    pub paused: AtomicBool,
}

impl WatchOnly {
    pub(crate) fn viewer(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }
    pub(crate) fn is_paused(&self) -> bool {
        self.viewer() && self.paused.load(Ordering::Relaxed)
    }
}

/// A watcher's queue. `need_key`: it cannot use a frame until the next keyframe.
struct Spectator {
    id: u64,
    tx: mpsc::Sender<Message>,
    need_key: bool,
    /// A player's own shallow video queue (None for a watcher: everything on `tx`).
    video: Option<mpsc::Sender<Message>>,
    /// The codec header could not be queued: it goes again ahead of the next keyframe.
    need_header: bool,
    /// Pictures skipped to the next keyframe because the queue was full (players' health).
    skipped: Option<Arc<AtomicU64>>,
    key_asked: Option<Instant>,
    lag_skips: u32,
    last_skip: Option<Instant>,
    lagging_gap: Duration,
    /// Takes timed video (kind 7 instead of 1).
    timing: bool,
    watch: Option<Arc<WatchOnly>>,
    /// A viewer waits for a keyframe since then.
    wait_since: Option<Instant>,
    /// Skipped ahead at this many pictures waiting while playing ([`VIEWER_QUEUE`] while
    /// watching). None: the channel's own size.
    depth: Option<usize>,
}

impl Spectator {
    fn watcher(id: u64, tx: mpsc::Sender<Message>) -> Self {
        Spectator {
            id,
            tx,
            need_key: true,
            video: None,
            need_header: false,
            skipped: None,
            key_asked: None,
            lag_skips: 0,
            last_skip: None,
            lagging_gap: LAGGING_KEY_GAP,
            timing: false,
            watch: None,
            wait_since: None,
            depth: None,
        }
    }

    fn over_depth(&self, q: &mpsc::Sender<Message>) -> bool {
        self.depth.is_some_and(|d| {
            let d = if self.viewer() { VIEWER_QUEUE } else { d };
            q.max_capacity() - q.capacity() >= d
        })
    }

    fn viewer(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| w.viewer())
    }

    fn paused(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| w.is_paused())
    }

    fn skipped_at(&mut self, now: Instant) {
        if self
            .last_skip
            .is_none_or(|t| now.saturating_duration_since(t) > LAG_FORGIVEN)
        {
            self.lag_skips = 0;
        }
        self.lag_skips = self.lag_skips.saturating_add(1);
        self.last_skip = Some(now);
    }

    fn closed(&self) -> bool {
        self.tx.is_closed() || self.video.as_ref().is_some_and(|v| v.is_closed())
    }
}

/// One session's guests and what they need of it.
struct Fan {
    host: String,
    session: u64,
    shared: Option<Arc<Shared>>,
    spectators: Mutex<Vec<Spectator>>,
    video_header: Mutex<Option<Bytes>>,
    audio_header: Mutex<Option<Bytes>>,
    /// A keyframe was asked for on the guests' behalf (and not yet looked at by a test).
    want_key: AtomicBool,
    guest_key_asked: Mutex<Option<Instant>>,
    viewer_key_asked: Mutex<Option<Instant>>,
    viewer_key_asks: AtomicU64,
    /// The stand-in's session for the controller: rp.rs's own, its pad states kept by the test.
    #[cfg(test)]
    test_rp: Option<Arc<Session>>,
    #[cfg(test)]
    test_page_off: AtomicBool,
    #[cfg(test)]
    test_rtt: Mutex<Option<u32>>,
    #[cfg(test)]
    test_away: Mutex<Option<Instant>>,
}

/// The fans of the running sessions: one session per PS4, and two PS4s may stream at once.
static FANS: Mutex<Vec<Arc<Fan>>> = Mutex::new(Vec::new());

fn fans() -> Vec<Arc<Fan>> {
    #[cfg(test)]
    if let Some(f) = test_fan() {
        return vec![f];
    }
    FANS.lock().map(|g| g.clone()).unwrap_or_default()
}

fn tagged(kind: u8, payload: &[u8]) -> Bytes {
    let mut v = Vec::with_capacity(1 + payload.len());
    v.push(kind);
    v.extend_from_slice(payload);
    Bytes::from(v)
}

fn bin(kind: u8, payload: &[u8]) -> Message {
    Message::Binary(tagged(kind, payload))
}

fn bin_timed(t_us: u64, au: &[u8]) -> Message {
    let mut v = Vec::with_capacity(9 + au.len());
    v.push(KIND_VIDEO_TIMED);
    v.extend_from_slice(&t_us.to_be_bytes());
    v.extend_from_slice(au);
    Message::Binary(Bytes::from(v))
}

fn text(v: serde_json::Value) -> Message {
    Message::Text(v.to_string().into())
}

/// A record as rp_ws.rs sends it (`[kind][flags][u64 µs][payload]`): kind, flags, payload.
fn split_record(b: &[u8]) -> Option<(u8, u8, &[u8])> {
    (b.len() >= RECORD_HEADER).then(|| (b[0], b[1], &b[RECORD_HEADER..]))
}

impl Fan {
    fn new(host: &str, session: u64, shared: Option<Arc<Shared>>) -> Self {
        let (vh, ah) = shared.as_ref().map(|s| s.headers()).unwrap_or((None, None));
        let strip = |h: Option<Bytes>| {
            h.and_then(|b| split_record(&b).map(|(_, _, p)| Bytes::copy_from_slice(p)))
        };
        Fan {
            host: host.to_string(),
            session,
            shared,
            spectators: Mutex::new(Vec::new()),
            video_header: Mutex::new(strip(vh)),
            audio_header: Mutex::new(strip(ah)),
            want_key: AtomicBool::new(false),
            guest_key_asked: Mutex::new(None),
            viewer_key_asked: Mutex::new(None),
            viewer_key_asks: AtomicU64::new(0),
            #[cfg(test)]
            test_rp: None,
            #[cfg(test)]
            test_page_off: AtomicBool::new(true),
            #[cfg(test)]
            test_rtt: Mutex::new(None),
            #[cfg(test)]
            test_away: Mutex::new(None),
        }
    }

    /// Ask the PS4 for a keyframe on the guests' behalf.
    fn ask_key(&self) {
        self.want_key.store(true, Ordering::Relaxed);
        if let Some(s) = &self.shared {
            s.ask_keyframe();
        }
    }

    /// A watcher or player joins: the codec headers first (a player's video header on its video
    /// queue), then a keyframe is asked for (not for a viewer).
    fn add(&self, sp: Spectator, video: Option<&mpsc::Sender<Message>>) {
        let vh = self.video_header.lock().ok().and_then(|g| g.clone());
        let ah = self.audio_header.lock().ok().and_then(|g| g.clone());
        let _ = sp
            .tx
            .try_send(text(serde_json::json!({ "watch": { "hevc": false } })));
        if let Some(h) = vh {
            let _ = video.unwrap_or(&sp.tx).try_send(bin(0, &h));
        }
        if let Some(h) = ah {
            let _ = sp.tx.try_send(bin(3, &h));
        }
        let viewer = sp.viewer();
        if let Ok(mut g) = self.spectators.lock() {
            g.push(sp);
        }
        if !viewer {
            self.ask_key();
        }
    }

    /// Every watcher gets `kind`'s payload; a picture only from a keyframe on, and one who fell
    /// behind skips to the next keyframe (it never slows the session).
    fn deliver(&self, kind: u8, data: &[u8], key: bool, now: Instant) {
        match kind {
            0 => {
                if let Ok(mut g) = self.video_header.lock() {
                    *g = Some(Bytes::copy_from_slice(data));
                }
            }
            3 => {
                if let Ok(mut g) = self.audio_header.lock() {
                    *g = Some(Bytes::copy_from_slice(data));
                }
            }
            _ => {}
        }
        let msg = tagged(kind, data);
        let Ok(mut g) = self.spectators.lock() else {
            return;
        };
        g.retain(|s| !s.closed());
        let mut timed: Option<Message> = None;
        for sp in g.iter_mut() {
            if sp.paused() {
                sp.need_key = true;
                sp.wait_since = None;
                if kind == 0 {
                    sp.need_header = true;
                }
                continue;
            }
            if kind > 1 {
                let _ = sp.tx.try_send(Message::Binary(msg.clone()));
                continue;
            }
            let q = sp.video.clone().unwrap_or_else(|| sp.tx.clone());
            if kind == 0 {
                if q.try_send(Message::Binary(msg.clone())).is_err() {
                    sp.need_header = true;
                    sp.need_key = true;
                }
                continue;
            }
            if sp.need_key && !key {
                self.lag_ask(sp, now);
                continue;
            }
            if sp.need_header {
                let h = self.video_header.lock().ok().and_then(|g| g.clone());
                match h {
                    Some(h) if q.try_send(bin(0, &h)).is_err() => {
                        sp.skipped_at(now);
                        self.lag_ask(sp, now);
                        continue;
                    }
                    _ => sp.need_header = false,
                }
            }
            sp.need_key = false;
            sp.wait_since = None;
            let m = if sp.timing {
                timed
                    .get_or_insert_with(|| bin_timed(engine_us(), data))
                    .clone()
            } else {
                Message::Binary(msg.clone())
            };
            if sp.over_depth(&q) || matches!(q.try_send(m), Err(mpsc::error::TrySendError::Full(_)))
            {
                sp.need_key = true;
                sp.skipped_at(now);
                if let Some(c) = &sp.skipped {
                    c.fetch_add(1, Ordering::Relaxed);
                }
                self.lag_ask(sp, now);
            }
        }
    }

    /// Frames were lost upstream: everyone waits for the next keyframe.
    fn lost(&self, now: Instant) {
        if let Ok(mut g) = self.spectators.lock() {
            for sp in g.iter_mut() {
                sp.need_key = true;
            }
            if let Some(sp) = g.iter_mut().find(|s| !s.viewer()) {
                self.lag_ask(sp, now);
            }
        }
    }

    /// `sp` waits for a keyframe: ask the PS4, unless that was done too recently.
    fn lag_ask(&self, sp: &mut Spectator, now: Instant) {
        if sp.viewer() {
            self.viewer_wait(sp, now);
            return;
        }
        let own_gap = if sp.lag_skips >= LAG_SKIPS {
            sp.lagging_gap
        } else {
            GUEST_KEY_GAP
        };
        let ago = |t: Option<Instant>, gap: Duration| {
            t.is_none_or(|t| now.saturating_duration_since(t) >= gap)
        };
        if !ago(sp.key_asked, own_gap) {
            return;
        }
        let Ok(mut last) = self.guest_key_asked.lock() else {
            return;
        };
        if ago(*last, GUEST_KEY_GAP) {
            *last = Some(now);
            sp.key_asked = Some(now);
            drop(last);
            self.ask_key();
        }
    }

    /// A viewer waits for a keyframe: nothing is asked for it until [`VIEWER_KEY_WAIT`] passed,
    /// then one for all viewers, at most one per [`VIEWER_KEY_GAP`].
    fn viewer_wait(&self, sp: &mut Spectator, now: Instant) {
        let since = *sp.wait_since.get_or_insert(now);
        if now.saturating_duration_since(since) < VIEWER_KEY_WAIT {
            return;
        }
        let ago = |t: Option<Instant>, gap: Duration| {
            t.is_none_or(|t| now.saturating_duration_since(t) >= gap)
        };
        {
            let Ok(mut viewers) = self.viewer_key_asked.lock() else {
                return;
            };
            if !ago(*viewers, VIEWER_KEY_GAP) {
                return;
            }
            let Ok(mut guests) = self.guest_key_asked.lock() else {
                return;
            };
            if !ago(*guests, GUEST_KEY_GAP) {
                return;
            }
            *viewers = Some(now);
            *guests = Some(now);
        }
        self.viewer_key_asks.fetch_add(1, Ordering::Relaxed);
        self.ask_key();
    }

    /// Watcher or player `id` itself asks for a keyframe (a viewer's ask is not one).
    fn guest_key_ask(&self, id: u64, now: Instant) {
        if let Ok(mut g) = self.spectators.lock() {
            if let Some(sp) = g.iter_mut().find(|s| s.id == id && !s.viewer()) {
                self.lag_ask(sp, now);
            }
        }
    }

    fn remove(&self, id: u64) {
        if let Ok(mut g) = self.spectators.lock() {
            g.retain(|s| s.id != id);
        }
    }
}

/// The fan of the session being played, made (and fed) on first use.
fn fan() -> Option<Arc<Fan>> {
    #[cfg(test)]
    if let Some(f) = test_fan() {
        return Some(f);
    }
    fan_of(&live()?)
}

/// The fan of the session running for `host`, whatever other PS4 streams too.
fn fan_on(host: &str) -> Option<Arc<Fan>> {
    #[cfg(test)]
    if let Some(f) = test_fan() {
        return Some(f).filter(|f| same_console(&f.host, host));
    }
    fan_of(&session_on(host)?)
}

/// The fan of `s`, made (and fed) on first use.
fn fan_of(s: &Arc<Session>) -> Option<Arc<Fan>> {
    let mut g = FANS.lock().ok()?;
    if let Some(f) = g.iter().find(|f| f.session == s.id) {
        return Some(f.clone());
    }
    let f = Arc::new(Fan::new(&s.addr, s.id, Some(s.shared.clone())));
    g.push(f.clone());
    drop(g);
    let rx = s.shared.subscribe();
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(feed(f.clone(), rx));
    }
    Some(f)
}

/// Feeds the session's records to its guests until it ends.
async fn feed(f: Arc<Fan>, mut rx: broadcast::Receiver<Out>) {
    // It ended before `rx` listened: nobody will say so again.
    let over = f.shared.as_ref().is_some_and(|s| s.phase() == Phase::Idle);
    loop {
        if over {
            break;
        }
        match rx.recv().await {
            Ok(Out::Bin(b)) | Ok(Out::Audio(b, _)) => {
                if let Some((kind, flags, payload)) = split_record(&b) {
                    let key = kind == crate::rp_ws::KIND_VIDEO
                        && (flags & crate::rp_ws::FLAG_KEYFRAME != 0);
                    f.deliver(kind, payload, key, Instant::now());
                }
            }
            Ok(Out::Lost) | Err(broadcast::error::RecvError::Lagged(_)) => f.lost(Instant::now()),
            Ok(Out::Old(_)) | Ok(Out::Page(_)) => {}
            Ok(Out::Text(t)) => {
                // The controller's rumble goes to the guest who has it.
                if let Some(r) = serde_json::from_str::<serde_json::Value>(&t)
                    .ok()
                    .and_then(|v| v.get("rumble").cloned())
                {
                    let n =
                        |i: usize| r.get(i).and_then(|x| x.as_u64()).unwrap_or(0).min(255) as u8;
                    crate::join::stream_rumble(&f.host, n(0), n(1));
                }
                // …and to the phones linked as controllers (rumble, light bar).
                if t.contains("\"rumble\"") || t.contains("\"light\"") {
                    crate::pad_link::broadcast(&t);
                }
            }
            Ok(Out::End(_)) | Err(broadcast::error::RecvError::Closed) => break,
        }
    }
    // The session is over: every guest's feed ends with it.
    if let Ok(mut g) = f.spectators.lock() {
        g.clear();
    }
    if let Ok(mut g) = FANS.lock() {
        g.retain(|x| !Arc::ptr_eq(x, &f));
    }
}

/// A watcher joins the session: its queue, with the codec headers already in it, and a keyframe
/// asked for. None when no session runs.
pub(crate) fn add_spectator(id: u64) -> Option<mpsc::Receiver<Message>> {
    let f = fan()?;
    let (tx, rx) = mpsc::channel(SPECTATOR_QUEUE);
    f.add(Spectator::watcher(id, tx), None);
    Some(rx)
}

/// A player (or a viewer, `watch.on`) joins the session on `host`: like a watcher, but pictures
/// go through a queue of `video_queue` frames, so a player is never far behind. None when no
/// session runs for `host`. `internet`: over a WebRTC data channel. `timing`: pictures come as
/// kind 7 (with the engine's time).
pub(crate) fn add_player(
    id: u64,
    host: &str,
    video_queue: usize,
    skipped: Arc<AtomicU64>,
    internet: bool,
    timing: bool,
    watch: Arc<WatchOnly>,
) -> Option<PlayerFeed> {
    let f = fan_on(host)?;
    let (tx, other) = mpsc::channel(SPECTATOR_QUEUE);
    let depth = video_queue.max(2);
    let (vtx, video) = mpsc::channel(depth.max(VIEWER_QUEUE));
    let sp = Spectator {
        video: Some(vtx.clone()),
        depth: Some(depth),
        skipped: Some(skipped),
        lagging_gap: if internet {
            INTERNET_LAGGING_KEY_GAP
        } else {
            LAGGING_KEY_GAP
        },
        timing,
        watch: Some(watch),
        ..Spectator::watcher(id, tx)
    };
    f.add(sp, Some(&vtx));
    let kbps = f
        .shared
        .as_ref()
        .and_then(|_| session_on(host))
        .map(|s| s.cfg.bitrate_kbps)
        .unwrap_or(10_000);
    Some(PlayerFeed {
        video,
        other,
        hevc: false,
        kbps,
    })
}

/// A player's picture waits for a keyframe: ask the PS4 for one, within the guests' limits.
pub(crate) fn request_keyframe(host: &str, spectator: u64) {
    if let Some(f) = fan_on(host) {
        f.guest_key_ask(spectator, Instant::now());
    }
}

/// A Play Together player's link falls behind the stream on `host` (join.rs: it skipped pictures
/// to a keyframe): the PS4 sends a lighter picture for a while rather than the picture jumping.
pub(crate) fn link_behind(host: &str) {
    if let Some(s) = fan_on(host).and_then(|f| f.shared.clone()) {
        s.link_behind();
    }
}

/// A watcher's picture needs a keyframe.
pub(crate) fn request_spectator_keyframe(id: u64) {
    for f in fans() {
        f.guest_key_ask(id, Instant::now());
    }
}

/// A watcher left.
pub(crate) fn remove_spectator(id: u64) {
    for f in fans() {
        f.remove(id);
    }
}

/// True when an Annex-B access unit starts a picture a decoder can begin at.
pub(crate) fn is_keyframe(au: &[u8], hevc: bool) -> bool {
    let mut i = 0;
    while i + 3 < au.len() {
        if au[i] == 0 && au[i + 1] == 0 && au[i + 2] == 1 {
            if hevc {
                let t = (au[i + 3] >> 1) & 0x3f;
                if (16..=21).contains(&t) {
                    return true;
                }
                if t < 16 {
                    return false;
                }
            } else {
                let t = au[i + 3] & 0x1f;
                if t == 5 {
                    return true;
                }
                if t == 1 {
                    return false;
                }
            }
        }
        i += 1;
    }
    false
}

/// Play Together for a bug report: the guests' feeds now.
pub(crate) fn diag_summary() -> serde_json::Value {
    let f = FANS
        .lock()
        .ok()
        .and_then(|g| g.iter().max_by_key(|f| f.session).cloned());
    serde_json::json!({
        "live": f.map(|f| {
            let g = f.spectators.lock();
            let (all, players, viewers) = g
                .map(|g| {
                    (
                        g.len(),
                        g.iter().filter(|s| s.video.is_some() && !s.viewer()).count(),
                        g.iter().filter(|s| s.viewer()).count(),
                    )
                })
                .unwrap_or((0, 0, 0));
            serde_json::json!({
                "session": f.session,
                "watchers": all - players - viewers,
                "players": players,
                "viewers": viewers,
                "viewer_key_asks": f.viewer_key_asks.load(Ordering::Relaxed),
            })
        }),
    })
}

// ------------------------------------------------------------------------- Tests

/// Tests that put a session in place take turns.
#[cfg(test)]
pub(crate) static LIVE_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
static TEST_FAN: Mutex<Option<Arc<Fan>>> = Mutex::new(None);

#[cfg(test)]
fn test_fan() -> Option<Arc<Fan>> {
    TEST_FAN.lock().ok().and_then(|g| g.clone())
}

/// A stand-in session for the room tests: no PS4, the stream's messages sent by hand.
#[cfg(test)]
pub(crate) mod test_live {
    use super::*;
    use crate::rp::Session as Session_;

    /// The session's stream side is not there: its pictures are sent by hand, and its controller
    /// is a real [`crate::rp::Session`] whose pad states (what the PS4 would be sent) are kept
    /// here, every one of them, so a short press is seen after it was let go.
    pub(crate) struct Session {
        fan: Arc<Fan>,
        pads: Mutex<std::sync::mpsc::Receiver<ControllerState>>,
        sent: Mutex<Vec<ControllerState>>,
    }

    /// A stand-in session runs for `host`.
    pub(crate) fn running_for(host: &str) -> bool {
        test_fan().is_some_and(|f| same_console(&f.host, host))
    }

    impl Session {
        pub(crate) fn start(host: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let (tx, pads) = std::sync::mpsc::channel();
            let rp = Session_::new(
                id,
                host,
                ps4upload_rp::StreamConfig::default(),
                Arc::new(Shared::new()),
                tx,
                None,
            );
            let mut f = Fan::new(host, id, None);
            f.test_rp = Some(Arc::new(rp));
            let f = Arc::new(f);
            *TEST_FAN.lock().unwrap() = Some(f.clone());
            Session {
                fan: f,
                pads: Mutex::new(pads),
                sent: Mutex::new(Vec::new()),
            }
        }

        /// Every pad state the PS4 was sent so far, oldest first.
        pub(crate) fn sent(&self) -> Vec<ControllerState> {
            let mut sent = self.sent.lock().unwrap();
            sent.extend(self.pads.lock().unwrap().try_iter());
            sent.clone()
        }

        /// The pad the PS4 has now (the last state sent): the guest on the controller's merged
        /// with the phones'.
        pub(crate) fn merged(&self) -> ControllerState {
            self.sent().last().copied().unwrap_or_default()
        }

        /// The guest who has the controller (0: nobody).
        pub(crate) fn seat(&self) -> u64 {
            self.fan.test_rp.as_ref().map_or(0, |s| s.guest_seat())
        }

        /// What every source together holds on the controller now.
        pub(crate) fn merged_all(&self) -> ControllerState {
            self.fan
                .test_rp
                .as_ref()
                .map(|s| s.pads().sent)
                .unwrap_or_default()
        }

        /// The host's other device the session knows (0: none).
        pub(crate) fn owner(&self) -> u64 {
            self.fan.test_rp.as_ref().map_or(0, |s| s.owner())
        }

        pub(crate) fn fan_session(&self) -> Arc<Session_> {
            self.fan.test_rp.clone().expect("a stand-in session")
        }

        /// The session was told to stop.
        pub(crate) fn stopping(&self) -> bool {
            self.fan
                .test_rp
                .as_ref()
                .is_some_and(|s| s.shared.stop_requested())
        }

        /// A picture (`kind` 1, an access unit) as the stream hands it to guests.
        pub(crate) fn picture(&self, au: &[u8], key: bool) {
            self.fan.deliver(1, au, key, Instant::now());
        }

        /// Whether a keyframe was asked of the PS4 since the last look (and forgets it).
        pub(crate) fn took_key_ask(&self) -> bool {
            self.fan.want_key.swap(false, Ordering::Relaxed)
        }

        /// Any kind of the stream's messages (0: the codec header, 1: a picture).
        pub(crate) fn send(&self, kind: u8, data: &[u8], key: bool) {
            self.fan.deliver(kind, data, key, Instant::now());
        }

        /// A page of the host's shows the session (true) or none does: the controller is free
        /// for a guest only while none does.
        pub(crate) fn set_page(&self, attached: bool) {
            self.fan.test_page_off.store(!attached, Ordering::Relaxed);
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            *TEST_FAN.lock().unwrap() = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two PS4s stream at once: each session keeps its own guests' feed (the friends on the one
    /// started first got no picture as they came back), and it goes with its session.
    #[tokio::test]
    async fn two_streaming_ps4s_have_a_feed_each() {
        let _turn = LIVE_TEST_LOCK.lock().await;
        let session = |id: u64, addr: &str| {
            let (tx, _) = std::sync::mpsc::channel();
            let cfg = ps4upload_rp::StreamConfig::default();
            Arc::new(Session::new(
                id,
                addr,
                cfg,
                Arc::new(Shared::new()),
                tx,
                None,
            ))
        };
        let a = session(u64::MAX - 1, "10.77.9.4");
        let b = session(u64::MAX, "10.77.9.5");
        let (fa, fb) = (fan_of(&a).unwrap(), fan_of(&b).unwrap());
        assert!(!Arc::ptr_eq(&fa, &fb));
        assert!(Arc::ptr_eq(&fa, &fan_of(&a).unwrap()), "still the first's");
        let has = |f: &Arc<Fan>| FANS.lock().unwrap().iter().any(|x| Arc::ptr_eq(x, f));
        a.shared.finish(None);
        for _ in 0..500 {
            if !has(&fa) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!has(&fa) && has(&fb));
        b.shared.finish(None);
    }

    /// "Play from another device": the host's page and their other device both drive the one
    /// controller; a friend never gets or keeps it meanwhile; an ended device's late input never
    /// lands and nothing stays pressed.
    #[tokio::test]
    async fn the_host_and_their_other_device_share_the_controller() {
        let _turn = LIVE_TEST_LOCK.lock().await;
        let host = "10.77.9.3";
        let live = test_live::Session::start(host);
        let rp = live.fan_session();
        let pressed = |b: u32| ControllerState {
            buttons: b,
            ..Default::default()
        };
        live.set_page(true);
        rp.page_pad(pressed(1));
        owner_seat(host, Some(9));
        push_owner_pad(host, 9, Some(pressed(2)));
        assert_eq!(live.merged_all().buttons, 3, "both reach the PS4");
        push_owner_pad(host, 8, Some(pressed(4)));
        assert_eq!(
            live.merged_all().buttons,
            3,
            "only the one the session knows"
        );
        // A friend can't have the controller while they play.
        live.set_page(false);
        assert!(!stream_seat_free(host) && !stream_seat_kept(host) && !seat_passable(host));
        // Ended: let go at once, late input dropped, the host's own buttons stay.
        owner_seat(host, None);
        assert_eq!(live.merged_all().buttons, 1);
        push_owner_pad(host, 9, Some(pressed(2)));
        assert_eq!(live.merged_all().buttons, 1);
        assert!(stream_seat_free(host));
        // A friend on the controller gives it back when the host's other device presses something.
        guest_seat(host, Some(7));
        owner_seat(host, Some(9));
        push_owner_pad(host, 9, Some(pressed(0)));
        assert_eq!(live.seat(), 7, "nothing pressed yet");
        push_owner_pad(host, 9, Some(pressed(2)));
        assert_eq!(live.seat(), 0);
        assert_eq!(live.merged_all().buttons, 2);
    }

    /// PS4 Remote Play has one controller: a guest gets it only while no page of the host's shows
    /// the session or when the host passes it, one guest at a time, and only the guest who has it
    /// reaches the PS4.
    #[tokio::test]
    async fn one_controller_one_guest_at_a_time() {
        let _turn = LIVE_TEST_LOCK.lock().await;
        let host = "10.77.9.1";
        let live = test_live::Session::start(host);
        // The host's page shows the session: nobody else may take the controller.
        live.set_page(true);
        assert!(!stream_seat_free(host));
        assert!(seat_passable(host));
        // …unless the host passes it: theirs now, kept while the host watches.
        assert!(pass_seat(host, 7));
        assert!(stream_seat_kept(host));
        assert!(!seat_passable(host), "one guest at a time");
        assert!(!pass_seat(host, 8), "another guest can't have it too");
        // Only the guest who has it drives it.
        let press = ControllerState {
            buttons: ps4upload_rp::button::CROSS,
            ..Default::default()
        };
        push_guest_pad(host, 8, Some(press));
        assert_eq!(live.merged().buttons, 0);
        push_guest_pad(host, 7, Some(press));
        assert_eq!(live.merged().buttons, ps4upload_rp::button::CROSS);
        // Taken back: free again once the host's page is gone.
        guest_seat(host, None);
        assert!(!stream_seat_free(host));
        live.set_page(false);
        assert!(stream_seat_free(host));
        // A guest who got it with no page of the host's gives it back when a page comes.
        guest_seat(host, Some(9));
        assert!(stream_seat_kept(host));
        live.set_page(true);
        assert!(!stream_seat_kept(host));
    }

    #[test]
    fn a_record_splits_into_kind_flags_and_payload() {
        let r = crate::rp_ws::record(1, 1, 42, b"abc");
        assert_eq!(split_record(&r), Some((1, 1, &b"abc"[..])));
        assert_eq!(split_record(&r[..5]), None);
    }

    #[test]
    fn host_keys_drop_the_port() {
        assert_eq!(host_key("10.0.0.2:9295"), "10.0.0.2");
        assert_eq!(host_key(" 10.0.0.2 "), "10.0.0.2");
        assert_eq!(host_key("[fe80::1]:9295"), "[fe80::1]");
        assert_eq!(host_key("fe80::1"), "fe80::1");
    }
}
