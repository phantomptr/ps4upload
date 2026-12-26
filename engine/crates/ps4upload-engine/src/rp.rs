//! Remote Play routes: pairing with the PIN the PS4 shows, the stored pairing, wake, and the
//! session (start, stop, status). The picture, sound and pad go over the WebSocket in rp_ws.rs.
//!
//! Not tried on a PS4 yet. The protocol work is in the ps4upload-rp crate.
//!
//! A pairing is kept in `<data dir>/rp/<console MAC>.json` (the address when the PS4 sent no
//! MAC), readable by this user only. The PIN, the keys, the account id and the sign-in passcode
//! never reach the log.
//!
//! Besides the app's screen, a script or an agent can drive a session over plain HTTP: `session`
//! (what runs), `controller` (what the PS4 is sent), `passcode`, `keyboard`, `settings`, and the
//! picture and held input in rp_auto.rs. A session (`keep_alive_s`, 300 by default) ends that long
//! after the last page left and the last call, so a script that dies does not hold the PS4's one
//! Remote Play slot.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use ps4upload_rp::rp_stream::{
    KeyboardInput, Passcode, PASSCODE_CANCELLED, PASSCODE_CONSOLE_GAVE_UP, PASSCODE_TIMEOUT,
    PASSCODE_TOO_MANY,
};
use ps4upload_rp::{
    ControllerState, Credentials, NeedsOnlineId, NotAnswering, RpVersion, StreamConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::rp_auto::{state_json, PadMix};
use crate::rp_ws::{Phase, Shared};
use crate::{api_err, AppState};

/// The log category for everything here.
pub const LOG: &str = "remoteplay";
/// Pairing tries kept for `GET /api/ps4/rp/pair/attempts`.
const ATTEMPTS_KEPT: usize = 10;
/// The longest `keep_alive_s` and `wait_s` of a start.
pub const MAX_KEEP_ALIVE_S: u64 = 600;
/// A session nobody shows, when its start did not say: long enough to look at another screen or
/// reload the page, and an app that was closed or lost its network never leaves the PS4
/// streaming to nobody, awake, with its one Remote Play slot taken.
pub const KEEP_ALIVE_S: u64 = 300;
/// How long an open Play Together holds a session with no page of the host's.
const HOST_AWAY_MAX: Duration = Duration::from_secs(4 * 60 * 60);
pub const MAX_WAIT_S: u64 = 60;

/// The Remote Play sessions, one per PS4 (by address), the recent pairing tries, and how the last
/// session went.
#[derive(Default)]
pub struct RpState {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    next_id: AtomicU64,
    attempts: Mutex<VecDeque<Value>>,
    last: Mutex<Option<Value>>,
    /// The last sessions' starts and ends, oldest first, for a bug report: a refusal is gone from
    /// the page once it is closed, and a problem is often only clear next to the sessions before.
    history: Mutex<VecDeque<Value>>,
    /// What the last session with each PS4 was asked to be, to start it again the same way.
    starts: Mutex<HashMap<String, Ask>>,
    /// When our sessions ended, which the PS4's slot outlives a little (rp_page.rs).
    pub(crate) slots: crate::rp_page::Slots,
}

/// How many ended sessions are kept for a report.
const KEPT_SESSIONS: usize = 8;

/// One session with a PS4: what the stream thread and the WebSocket share, and the pad queue.
pub struct Session {
    /// This session's number (from 1), so a script can tell it from a later one.
    pub id: u64,
    pub addr: String,
    pub cfg: StreamConfig,
    /// Unix ms.
    pub started_at_ms: u64,
    pub shared: Arc<Shared>,
    input: Mutex<mpsc::Sender<ControllerState>>,
    pads: Mutex<PadMix>,
    /// The Play Together guest (join.rs) who has this session's controller, 0 for none. PS4
    /// Remote Play carries one controller, so while a guest has it the pages' input is dropped
    /// (two people never drive one player) and the guest's goes in its place (room_rp.rs).
    guest_seat: AtomicU64,
    /// The guest the host passed the controller to while still watching (0: none).
    passed_to: AtomicU64,
    /// The host playing from another device of theirs (join_self.rs; their guest id, 0: none).
    /// Their input has its own place in the mix: the host's own controller keeps working.
    owner: AtomicU64,
    /// With no page attached, the session ends this long after the last call (None: never).
    keep_alive: Option<Duration>,
    last_touch: Mutex<Instant>,
    /// Started by the app's player, not by a script.
    by_page: AtomicBool,
    /// Short picture queues for its pages: the least delay.
    low_latency: AtomicBool,
    /// The paired user it plays as.
    user: std::sync::OnceLock<crate::rp_users::Watch>,
}

impl Session {
    pub fn new(
        id: u64,
        addr: &str,
        cfg: StreamConfig,
        shared: Arc<Shared>,
        input: mpsc::Sender<ControllerState>,
        keep_alive: Option<Duration>,
    ) -> Self {
        Session {
            id,
            addr: addr.trim().to_string(),
            cfg,
            started_at_ms: now_ms(),
            shared,
            input: Mutex::new(input),
            pads: Mutex::new(PadMix::default()),
            guest_seat: AtomicU64::new(0),
            passed_to: AtomicU64::new(0),
            owner: AtomicU64::new(0),
            keep_alive,
            last_touch: Mutex::new(Instant::now()),
            by_page: AtomicBool::new(false),
            low_latency: AtomicBool::new(false),
            user: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn low_latency(&self) -> bool {
        self.low_latency.load(Ordering::Relaxed)
    }

    /// The paired user it plays as (None: a stand-in session of a test).
    pub(crate) fn user(&self) -> Option<&crate::rp_users::Watch> {
        self.user.get()
    }

    /// The picture, sound and controller on this device off, or back on, for this session
    /// (rp_page.rs). Off: what its controller held is let go. Back on: the host's controller
    /// plays again at once, so a friend on it gives it back (unless it was passed to them).
    pub fn set_picture(&self, on: bool) {
        let was_on = self.shared.switch_picture(on);
        if was_on == on {
            return;
        }
        ps4upload_core::clog!(
            Info,
            LOG,
            "{}: the picture on this device is {}",
            self.addr,
            if on { "on" } else { "off" }
        );
        if !on {
            if self.guest_seat() == 0 {
                self.mix(false, None);
            }
        } else if self.guest_seat() != 0 && !self.seat_passed() {
            self.set_guest_seat(None);
            crate::join::seat_needed(&self.addr, "the picture is back on");
        }
    }

    /// Queue one pad state for the console. False once the stream has ended.
    pub fn input(&self, state: ControllerState) -> bool {
        self.input
            .lock()
            .map(|tx| tx.send(state).is_ok())
            .unwrap_or(false)
    }

    fn mix(&self, auto: bool, state: Option<ControllerState>) -> bool {
        let sent = match self.pads.lock() {
            Ok(mut m) => m.set(auto, state),
            Err(_) => return false,
        };
        self.input(sent)
    }

    /// The pages' controller (the app's controller or keyboard). Dropped while a Play Together
    /// guest has the controller, or the picture is off here.
    pub fn page_pad(&self, state: ControllerState) -> bool {
        if self.guest_seat() != 0 || self.shared.picture_off() {
            return true;
        }
        self.mix(false, Some(state))
    }

    /// Phones linked as controllers (pad_link.rs), merged into one (None: nothing held).
    pub fn phones_pad(&self, state: Option<ControllerState>) -> bool {
        let sent = match self.pads.lock() {
            Ok(mut m) => m.set_phones(state),
            Err(_) => return false,
        };
        self.input(sent)
    }

    /// The Play Together guest on the controller (0: none).
    pub fn guest_seat(&self) -> u64 {
        self.guest_seat.load(Ordering::Relaxed)
    }

    /// The guest the host passed the controller to while watching, while they have it.
    pub fn seat_passed(&self) -> bool {
        let to = self.passed_to.load(Ordering::Relaxed);
        to != 0 && self.guest_seat() == to
    }

    /// Guest `guest` has the controller (None: nobody). Whatever was held on it is let go at
    /// every change, so nothing stays pressed from the one before.
    pub fn set_guest_seat(&self, guest: Option<u64>) {
        let id = guest.unwrap_or(0);
        if id == 0 {
            self.passed_to.store(0, Ordering::Relaxed);
        }
        let had = self.guest_seat.swap(id, Ordering::Relaxed);
        if had != id || id == 0 {
            self.mix(false, None);
        }
        if had != id {
            ps4upload_core::clog!(
                Info,
                LOG,
                "{}: a Play Together guest {} the controller",
                self.addr,
                if id != 0 { "has" } else { "left" }
            );
        }
    }

    /// Guest `guest` no longer has the controller, if they still had it: whatever they held is
    /// let go. A guest who got it since keeps it.
    pub fn drop_guest_seat(&self, guest: u64) {
        if guest != 0
            && self
                .guest_seat
                .compare_exchange(guest, 0, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            let _ = self
                .passed_to
                .compare_exchange(guest, 0, Ordering::Relaxed, Ordering::Relaxed);
            self.mix(false, None);
        }
    }

    /// The host passes the controller to `guest` and keeps watching. False: no guest, or
    /// another guest has it.
    pub fn pass_seat(&self, guest: u64) -> bool {
        if guest == 0 {
            return false;
        }
        let had = self.guest_seat();
        if had != 0 && had != guest {
            return false;
        }
        self.passed_to.store(guest, Ordering::Relaxed);
        self.set_guest_seat(Some(guest));
        true
    }

    /// Guest `guest`'s controller state (None: let go), only while they have the controller: a
    /// kicked guest's input still on its way never lands.
    pub fn guest_pad(&self, guest: u64, state: Option<ControllerState>) -> bool {
        if guest == 0 || self.guest_seat() != guest {
            return false;
        }
        self.mix(false, state)
    }

    /// The host's other device on the controller ("Play from another device"; 0: none).
    pub fn owner(&self) -> u64 {
        self.owner.load(Ordering::Relaxed)
    }

    /// Guest `guest` is the host on another device of theirs (None: nobody is). What the one
    /// before held is let go.
    pub fn set_owner(&self, guest: Option<u64>) {
        let id = guest.unwrap_or(0);
        let had = self.owner.swap(id, Ordering::Relaxed);
        // (An ended one's state that raced the end is let go at the next word that nobody is.)
        if had != id || (id == 0 && self.pads().owner.is_some()) {
            self.mix_owner(None);
        }
        if had != id {
            ps4upload_core::clog!(
                Info,
                LOG,
                "{}: the host {} from another device of theirs",
                self.addr,
                if id != 0 { "plays" } else { "no longer plays" }
            );
        }
    }

    /// The host's other device's state (None: let go), only from the one [`Self::set_owner`]
    /// named. Pressing something takes the controller back from a friend who has it.
    pub fn owner_pad(&self, guest: u64, state: Option<ControllerState>) -> bool {
        if guest == 0 || self.owner() != guest {
            return false;
        }
        if self.guest_seat() != 0 && state.is_some_and(|s| s != ControllerState::default()) {
            self.set_guest_seat(None);
            crate::join::seat_needed(&self.addr, "the host plays from another device");
        }
        self.mix_owner(state)
    }

    fn mix_owner(&self, state: Option<ControllerState>) -> bool {
        let sent = match self.pads.lock() {
            Ok(mut m) => m.set_owner(state),
            Err(_) => return false,
        };
        self.input(sent)
    }

    /// The automation controller (rp_auto.rs); None lets go of it.
    pub fn auto_pad(&self, state: Option<ControllerState>) -> bool {
        self.mix(true, state)
    }

    /// The controllers now.
    pub fn pads(&self) -> PadMix {
        self.pads.lock().map(|m| *m).unwrap_or_default()
    }

    /// Someone used the session: its keep-alive starts again.
    pub fn touch(&self) {
        if let Ok(mut t) = self.last_touch.lock() {
            *t = Instant::now();
        }
    }

    /// With no page attached, the session still has a reason to run: it goes out live, a player
    /// reads its feed, a phone plays, or Play Together is open here (a laptop lid closed: the
    /// friends' game goes on, for up to [`HOST_AWAY_MAX`]).
    fn held_without_page(&self) -> bool {
        crate::rp_golive::run_needs_session()
            || crate::rp_live::has_readers(self.id)
            || crate::pad_link::phones_playing()
            || (crate::join::needs_session(&self.addr)
                && crate::room_rp::host_away(&self.addr).is_none_or(|d| d < HOST_AWAY_MAX))
    }

    /// No page shows the session, nothing else needs it, and nobody called for as long as its
    /// keep-alive says.
    pub fn abandoned(&self) -> bool {
        let Some(k) = self.keep_alive else {
            return false;
        };
        if self.shared.viewer_count() > 0 || self.held_without_page() {
            self.touch();
            return false;
        }
        self.last_touch
            .lock()
            .map(|t| t.elapsed() >= k)
            .unwrap_or(false)
    }

    /// Ask the stream to end (a DISCONNECT, then the session closes).
    pub fn stop(&self) -> bool {
        let running = self.shared.phase() != Phase::Idle;
        if running {
            self.shared.request_stop();
        }
        running
    }

    /// What `GET /api/ps4/rp/session` says about it.
    pub fn json(&self) -> Value {
        let sh = &self.shared;
        let (frames, audio_frames) = sh.frame_counts();
        let mut v = json!({
            "addr": self.addr,
            "host": self.addr,
            "picture": !sh.picture_off(),
            // Told to stop, and finishing (a wake or handshake takes a moment to cut short).
            "stopping": sh.stop_requested(),
            "stage": sh.stages().last().map(|s| s["stage"].clone()),
            "started_by": if self.by_page.load(Ordering::Relaxed) { "page" } else { "api" },
            "mic_enabled": sh.mic_enabled(),
            "mic_on": sh.mic_on(),
            "keyboard_enabled": sh.keyboard_enabled(),
            "seat_passed": self.seat_passed(),
            "user": self.user().map(|w| w.name.clone()),
            "user_key": self.user().map(|w| w.id.clone()),
            "alone_s": (sh.viewer_count() == 0).then(|| {
                self.last_touch.lock().map(|t| t.elapsed().as_secs()).unwrap_or(0)
            }),
            "page_skips": sh.page_skips(),
            "video": {
                "host": self.addr,
                "codec": "h264",
                "width": self.cfg.width,
                "height": self.cfg.height,
                "fps": self.cfg.fps,
                "bitrate_kbps": self.cfg.bitrate_kbps,
            },
            "session": self.id,
            "phase": sh.phase().as_str(),
            "playing": sh.phase() == Phase::Streaming,
            "attached": sh.viewer_count() > 0,
            "pages": sh.viewer_count(),
            "passcode": sh.passcode_asked().is_some(),
            "passcode_retry": sh.passcode_asked() == Some(true),
            "keyboard": {
                "enabled": sh.keyboard_enabled(),
                "open": sh.keyboard_open().is_some(),
                "text": sh.keyboard_open(),
            },
            "width": self.cfg.width,
            "height": self.cfg.height,
            "fps": self.cfg.fps,
            "bitrate_kbps": self.cfg.bitrate_kbps,
            "started_at_ms": self.started_at_ms,
            "frames": frames,
            "audio_frames": audio_frames,
            "stats": sh.stats(),
            "keep_alive_s": self.keep_alive.map(|k| k.as_secs()),
            "replay_s": sh.replay_s(),
        });
        if let Some(e) = sh.error() {
            v["code"] = end_word(self, &e);
            v["error"] = json!(e);
        }
        v
    }

    /// What the session was started with, its stages, its page's decoder and how it ended: for
    /// a script that ran it, and for a bug report. No key, no address.
    fn record(&self) -> Value {
        json!({
            "session": self.id,
            "started_unix_ms": self.started_at_ms,
            "asked": {
                "width": self.cfg.width,
                "height": self.cfg.height,
                "fps": self.cfg.fps,
                "bitrate_kbps": self.cfg.bitrate_kbps,
                "codec": "h264",
                "mic": self.cfg.mic,
                "keyboard": self.cfg.keyboard,
                "wake": self.cfg.wake,
                "keep_alive_s": self.keep_alive.map(|k| k.as_secs()),
            },
            "stages": self.shared.stages(),
            "decoder": self.shared.decoder_events(),
            "end": self.shared.last_word(),
            "ended_unix_ms": now_ms(),
        })
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl RpState {
    /// The session with `addr`, running or ended.
    pub fn get(&self, addr: &str) -> Option<Arc<Session>> {
        self.sessions.lock().ok()?.get(&key(addr)).cloned()
    }

    /// A session that is not over, the newest when there are several.
    pub fn running(&self) -> Option<Arc<Session>> {
        let map = self.sessions.lock().ok()?;
        map.values()
            .filter(|s| s.shared.phase() != Phase::Idle)
            .max_by_key(|s| s.id)
            .cloned()
    }

    /// The newest session with a PS4 `is_it` takes, not idle and not ending.
    pub fn running_on(&self, is_it: impl Fn(&str) -> bool) -> Option<Arc<Session>> {
        let map = self.sessions.lock().ok()?;
        map.values()
            .filter(|s| !matches!(s.shared.phase(), Phase::Idle | Phase::Ending))
            .filter(|s| is_it(&s.addr))
            .max_by_key(|s| s.id)
            .cloned()
    }

    /// The newest session, running or ended.
    pub fn newest(&self) -> Option<Arc<Session>> {
        let map = self.sessions.lock().ok()?;
        map.values().max_by_key(|s| s.id).cloned()
    }

    /// What the last session with `addr` was asked to be, its user named.
    pub(crate) fn last_start(&self, addr: &str) -> Option<Ask> {
        self.starts.lock().ok()?.get(&key(addr)).cloned()
    }

    /// The next session number.
    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// A session with `addr` that runs, with no stream behind it.
    #[cfg(test)]
    pub(crate) fn test_running(&self, addr: &str) {
        let (tx, _rx) = std::sync::mpsc::channel();
        let session = Arc::new(Session::new(
            self.next_id(),
            addr,
            StreamConfig::preset(720, 30),
            Arc::new(Shared::new()),
            tx,
            None,
        ));
        assert!(self.insert(session).is_ok());
    }

    /// Put a session in place of the one with the same PS4, unless that one still runs. For the
    /// start route, and for tests that drive a session without a console.
    pub fn insert(&self, s: Arc<Session>) -> Result<(), Arc<Session>> {
        let mut map = self.sessions.lock().map_err(|_| s.clone())?;
        if let Some(old) = map.get(&key(&s.addr)) {
            if old.shared.phase() != Phase::Idle {
                return Err(old.clone());
            }
        }
        map.insert(key(&s.addr), s);
        Ok(())
    }

    /// A pairing try, for `GET /api/ps4/rp/pair/attempts`. Never the PIN or a key.
    pub fn note_attempt(&self, addr: &str, ok: bool, reason: Option<&str>, detail: Option<String>) {
        if let Ok(mut a) = self.attempts.lock() {
            if a.len() >= ATTEMPTS_KEPT {
                a.pop_front();
            }
            a.push_back(json!({
                "at_ms": now_ms(),
                "addr": addr.trim(),
                "ok": ok,
                "code": detail.as_deref().and_then(refusal_code),
                "reason": reason,
                "detail": detail,
            }));
        }
    }

    pub fn attempts(&self) -> Vec<Value> {
        self.attempts
            .lock()
            .map(|a| a.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn note_end(&self, s: &Session) {
        let (frames, audio_frames) = s.shared.frame_counts();
        let error = s.shared.error();
        let mut v = s.record();
        if let Ok(mut h) = self.history.lock() {
            if h.len() >= KEPT_SESSIONS {
                h.pop_front();
            }
            h.push_back(v.clone());
        }
        for (k, x) in [
            ("addr", json!(s.addr)),
            ("started_at_ms", json!(s.started_at_ms)),
            ("ended_at_ms", json!(now_ms())),
            ("frames", json!(frames)),
            ("audio_frames", json!(audio_frames)),
            ("code", json!(error.as_deref().map(end_code))),
            ("error", json!(error)),
        ] {
            v[k] = x;
        }
        if let Ok(mut l) = self.last.lock() {
            *l = Some(v);
        }
    }

    pub fn last_session(&self) -> Option<Value> {
        self.last.lock().ok().and_then(|g| g.clone())
    }

    /// Remote Play for a bug report: the session running now (counts and switches), the last
    /// ones' starts and ends, and the pairing tries. Never a key, the passcode or an address.
    pub fn diag_summary(&self) -> Value {
        let strip = |mut v: Value| {
            if let Some(o) = v.as_object_mut() {
                o.remove("addr");
                o.remove("host");
                o.remove("user");
            }
            v
        };
        let live = self.running().map(|s| {
            let mut v = s.json();
            v["keyboard"] = Value::Null;
            v["video"] = strip(v["video"].take());
            v["pad_from"] = json!(s.shared.pad_from());
            strip(v)
        });
        let sessions: Vec<Value> = self
            .history
            .lock()
            .map(|h| h.iter().cloned().collect())
            .unwrap_or_default();
        json!({
            "live": live,
            "sessions": sessions,
            "pair_attempts": self.attempts().into_iter().map(strip).collect::<Vec<_>>(),
        })
    }
}

/// The PS4's eight-hex-digit refusal code in a pairing error (`80108b09` and the like).
fn refusal_code(text: &str) -> Option<String> {
    let t = text.to_ascii_lowercase();
    let i = t.find("8010")?;
    let code = t.get(i..i + 8)?;
    code.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| code.to_string())
}

/// A stable code for why a session ended, for the app to word it: `passcode_cancelled`,
/// `passcode_too_many`, `passcode_timeout`, `busy` (the PS4 still holds its one slot), `asleep`,
/// `unreachable`, `refused`, `lost` (it went quiet), else `other`.
pub fn end_code(text: &str) -> &'static str {
    let t = text.to_ascii_lowercase();
    if text.contains(PASSCODE_CANCELLED) {
        "passcode_cancelled"
    } else if text.contains(PASSCODE_TOO_MANY) {
        "passcode_too_many"
    } else if text.contains(PASSCODE_TIMEOUT) || text.contains(PASSCODE_CONSOLE_GAVE_UP) {
        "passcode_timeout"
    } else if t.contains("in use") || t.contains("still finishing") {
        "busy"
    } else if t.contains("rest mode") || t.contains("standby") || t.contains("did not wake") {
        "asleep"
    } else if t.contains("does not answer") || t.contains("unreachable") {
        "unreachable"
    } else if t.contains("refused") {
        "refused"
    } else if t.contains("stopped sending") || t.contains("closed the remote play control") {
        "lost"
    } else {
        "other"
    }
}

/// Why `s` ended, as the player is told it (rp_page.rs `error_status`); [`end_code`]'s word when
/// the end has none.
fn end_word(s: &Session, error: &str) -> Value {
    let word = s.shared.last_word();
    match word["code"].as_str() {
        Some(c) if c != "other" => json!(c),
        _ => json!(end_code(error)),
    }
}

/// Why the session `s` ended, as a word ([`end_word`]; `ended`: stopped with no fault).
// (Tests drive a pretend console: join_self_start.rs.)
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn ended_code(s: &Session) -> String {
    s.shared
        .error()
        .and_then(|e| end_word(s, &e).as_str().map(str::to_string))
        .unwrap_or_else(|| "ended".into())
}

/// The addresses of the PS4s paired here.
pub(crate) fn paired_addrs(data_dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = all_stored(data_dir)
        .into_iter()
        .map(|(_, s)| s.addr)
        .collect();
    v.sort();
    v.dedup_by_key(|a| key(a));
    v
}

/// What a PS4 is known by here: its address alone, lower-cased. Remote Play has its own ports, so
/// `10.0.0.5` and `10.0.0.5:9130` (the helper's port, as some callers write a console) are one
/// PS4: as two they were two sessions for the PS4's one slot, and a pairing made under one was
/// "not paired" under the other.
fn key(addr: &str) -> String {
    ps4upload_rp::net::console_host(addr).to_ascii_lowercase()
}

/// A start waits this long for the session before it, on its way out, to be over.
const ENDING_WAIT: Duration = Duration::from_secs(5);

/// The session with `addr` is on its way out (stopped, not yet over).
pub(crate) fn ending(s: &Session) -> bool {
    let phase = s.shared.phase();
    phase == Phase::Ending || (phase != Phase::Idle && s.shared.stop_requested())
}

/// Stop, then Start at once (a change of picture size does exactly that): the session before is
/// still letting go of the PS4. It is waited for, not answered `busy` as a running one is.
pub(crate) async fn wait_for_ending(rp: &RpState, addr: &str) {
    let waited = Instant::now();
    while rp.get(addr).is_some_and(|s| ending(&s)) && waited.elapsed() < ENDING_WAIT {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// ------------------------------------------------------------------ Starting one

/// The lowest and highest video bitrate a session may ask the PS4 for, kbit/s. The PS4 gets it in
/// the launch spec (`network.bwKbpsSent`), a plain number with no documented limit; its encoder
/// then aims at it, or lower. Below 2 Mbps a 720p picture falls apart; above 50 is untried.
pub const MIN_BITRATE_KBPS: u32 = 2_000;
pub const MAX_BITRATE_KBPS: u32 = 50_000;

/// What a session is asked to be.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ask {
    /// Who to play as (rp_users.rs); None: the chosen user.
    pub user: Option<String>,
    pub height: u32,
    pub fps: u32,
    /// None: Auto, 15 Mbps at 1080p and 10 at 720p.
    pub bitrate_kbps: Option<u32>,
    pub keyboard: bool,
    pub mic: bool,
    pub keep_alive_s: u64,
    pub replay_s: Option<u64>,
    pub by_page: bool,
}

impl Ask {
    /// The session to ask the PS4 for. Nothing above 1080p is streamed, and the bitrate is pulled
    /// inside [`MIN_BITRATE_KBPS`] to [`MAX_BITRATE_KBPS`] (0: Auto).
    pub(crate) fn config(&self) -> StreamConfig {
        let mut cfg = StreamConfig::preset(self.height, self.fps);
        if let Some(b) = self.bitrate_kbps.filter(|b| *b > 0) {
            cfg.bitrate_kbps = b.clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS);
        }
        cfg.keyboard = self.keyboard;
        cfg.mic = self.mic;
        cfg
    }
}

/// Why a session could not be started.
pub(crate) enum NoStart {
    NotPaired,
    /// Paired, but not as the user asked for.
    NoSuchUser(Vec<String>),
    Damaged,
    NoDataDir,
    /// This one runs (or is still ending).
    Busy(Arc<Session>),
    Spawn(String),
}

/// `s` plays as another user than the one asked for.
pub(crate) fn plays_as_another(st: &AppState, s: &Session, user: Option<&str>) -> bool {
    let (Some(dir), Some(u)) = (
        st.data_dir.as_deref(),
        user.filter(|u| !u.trim().is_empty()),
    ) else {
        return false;
    };
    match (crate::rp_users::pick(dir, &s.addr, Some(u)), s.user()) {
        (Ok((p, _)), Some(w)) => crate::rp_users::pairing_id(&p.creds.regist_key) != w.id,
        _ => false,
    }
}

fn busy_user(s: &Session) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "Remote Play already runs with this PS4 as another user. Stop it first, then start as this one.",
            "reason": "busy_user",
            "user": s.user().map(|w| w.name.clone()),
        })),
    )
        .into_response()
}

/// Starts a session with the PS4 at `addr`, on a thread of its own.
pub(crate) fn begin(st: &AppState, addr: &str, ask: Ask) -> Result<Arc<Session>, NoStart> {
    let dir = st.data_dir.clone().ok_or(NoStart::NoDataDir)?;
    let (stored, name) =
        crate::rp_users::pick(&dir, addr, ask.user.as_deref()).map_err(|e| match e {
            crate::rp_users::NoUser::NotPaired => NoStart::NotPaired,
            crate::rp_users::NoUser::NoSuchUser(n) => NoStart::NoSuchUser(n),
        })?;
    let creds =
        ps4upload_rp::SessionCreds::from_hex(&stored.creds.regist_key, &stored.creds.rp_key)
            .map_err(|_| NoStart::Damaged)?;
    let cfg = ask.config();
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Shared::new());
    shared.enable_keyboard(cfg.keyboard);
    shared.enable_mic(cfg.mic);
    shared.set_replay(ask.replay_s);
    let session = Arc::new(Session::new(
        st.rp.next_id(),
        addr,
        cfg,
        shared.clone(),
        tx,
        Some(Duration::from_secs(
            ask.keep_alive_s.clamp(1, MAX_KEEP_ALIVE_S),
        )),
    ));
    session.by_page.store(ask.by_page, Ordering::Relaxed);
    let _ = session.user.set(crate::rp_users::Watch::of(&stored, name));
    st.rp.insert(session.clone()).map_err(NoStart::Busy)?;
    if let Ok(mut g) = st.rp.starts.lock() {
        let mut again = ask.clone();
        again.user = session.user().map(|w| w.id.clone());
        again.replay_s = None;
        g.insert(key(addr), again);
    }
    ps4upload_core::clog!(
        Info,
        LOG,
        "start {addr} (session {}): {}x{} at {} fps, {} kbit/s{}{}",
        session.id,
        cfg.width,
        cfg.height,
        cfg.fps,
        cfg.bitrate_kbps,
        match ask.bitrate_kbps {
            Some(b) if b > 0 && b != cfg.bitrate_kbps => format!(" ({b} asked)"),
            _ => String::new(),
        },
        if cfg.keyboard { ", keyboard" } else { "" }
    );
    let host = addr.to_string();
    let rp = st.rp.clone();
    let ended = session.clone();
    let spawned = std::thread::Builder::new()
        .name("rp-session".into())
        .spawn(move || run(&host, &creds, cfg, rx, &rp, &ended, &dir));
    if let Err(e) = spawned {
        shared.finish(Some(format!("could not start: {e}")));
        st.rp.note_end(&session);
        return Err(NoStart::Spawn(format!("could not start the session: {e}")));
    }
    keep_alive_watch(session.clone());
    crate::rp_users::watch(st, &session);
    Ok(session)
}

/// A session's thread, to its end.
fn run(
    host: &str,
    creds: &ps4upload_rp::SessionCreds,
    cfg: StreamConfig,
    rx: mpsc::Receiver<ControllerState>,
    rp: &RpState,
    session: &Session,
    dir: &Path,
) {
    let sh = &session.shared;
    let mut sink = crate::rp_ws::WsSink::new(sh.clone(), rx);
    let mut end = EndOnDrop {
        rp,
        session,
        done: false,
    };
    let r = ps4upload_rp::run_stream(host, creds, cfg, Duration::MAX, &mut sink);
    end.done = true;
    let stopped = sh.stop_requested();
    let mut word = crate::rp_page::last_word(&rp.slots, Some(dir), host, &r, sh.page_skips());
    let error = match r {
        Ok(rep) => match rep.disconnect_reason {
            Some(r) if !stopped => Some(format!("The PS4 ended the session: {r}")),
            _ => None,
        },
        Err(e) => Some(format!("{e:#}")),
    };
    crate::rp_users::note_same_user(session, &mut word);
    // The end and why, with the console's words for a refusal (80108b26 and the like).
    if word["stage"] == "error" {
        ps4upload_core::clog!(Warn, LOG, "{host}: session ended: {word}");
    } else {
        ps4upload_core::clog!(Info, LOG, "{host}: session ended: {word}");
    }
    sh.set_last_word(word);
    sh.finish(error);
    rp.note_end(session);
}

// ------------------------------------------------------------------ The stored pairing

/// A pairing as kept on disk.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stored {
    /// The PS4's address when it was paired (it is looked up by this).
    pub addr: String,
    #[serde(flatten)]
    pub creds: Credentials,
    /// Unix seconds.
    #[serde(default)]
    pub paired_at: u64,
    /// The PSN account it was made for (base64 of its 8 bytes), and that user's name on the PS4.
    /// Empty for one kept before several users were.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user_name: String,
    /// When it was picked as the one to play as, Unix ms: the latest is the chosen one.
    #[serde(default)]
    pub chosen_at: u64,
}

fn rp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("rp")
}

/// The file name for a pairing: the MAC when it is plain hex, else the address with anything
/// but letters, digits, dots and dashes turned into `_`.
pub fn file_stem(mac: &str, addr: &str) -> String {
    let mac = mac.trim();
    if !mac.is_empty() && mac.len() <= 32 && mac.bytes().all(|b| b.is_ascii_hexdigit()) {
        return mac.to_ascii_lowercase();
    }
    let s: String = key(addr)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() || s.starts_with('.') {
        format!("_{s}")
    } else {
        s
    }
}

/// Every pairing in the folder, with its file.
fn all_stored(data_dir: &Path) -> Vec<(PathBuf, Stored)> {
    let Ok(rd) = std::fs::read_dir(rp_dir(data_dir)) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let s = serde_json::from_slice::<Stored>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, s))
        })
        .collect()
}

/// Every user's pairing with the PS4 at `addr`, the first paired first (rp_users.rs).
pub(crate) fn stored_for(data_dir: &Path, addr: &str) -> Vec<Stored> {
    let k = key(addr);
    let mut v: Vec<Stored> = all_stored(data_dir)
        .into_iter()
        .map(|(_, s)| s)
        .filter(|s| key(&s.addr) == k)
        .collect();
    v.sort_by(|a, b| (a.paired_at, &a.creds.regist_key).cmp(&(b.paired_at, &b.creds.regist_key)));
    v
}

/// The PS4 at `from` is at `to` now: its pairings go by that address (console_move.rs).
pub(crate) fn move_stored(data_dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let k = key(from);
    for (p, mut s) in all_stored(data_dir) {
        if key(&s.addr) == k {
            s.addr = to.trim().to_string();
            write_stored(&p, &s)?;
        }
    }
    Ok(())
}

/// The pairing for the PS4 at `addr`, if there is one: the chosen user's.
pub fn load(data_dir: &Path, addr: &str) -> Option<Stored> {
    crate::rp_users::pick(data_dir, addr, None)
        .ok()
        .map(|(s, _)| s)
}

/// `s` is who Remote Play plays as from now on.
pub(crate) fn mark_chosen(data_dir: &Path, s: &Stored) -> std::io::Result<()> {
    for (p, mut x) in all_stored(data_dir) {
        if x.creds == s.creds && x.addr == s.addr {
            x.chosen_at = now_ms();
            write_stored(&p, &x)?;
        }
    }
    Ok(())
}

/// Keep a pairing with no user named (see [`save_user`]).
pub fn save(data_dir: &Path, addr: &str, creds: &Credentials) -> std::io::Result<PathBuf> {
    save_user(data_dir, addr, creds, "", "")
}

/// Keep a user's pairing, and choose it (mode 0600). It replaces that user's older one; the
/// other users' stay, at the PS4's address now.
pub fn save_user(
    data_dir: &Path,
    addr: &str,
    creds: &Credentials,
    account_id: &str,
    user_name: &str,
) -> std::io::Result<PathBuf> {
    let dir = rp_dir(data_dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir)?;
    let stem = file_stem(&creds.mac, addr);
    let mut path = dir.join(format!("{stem}.json"));
    let account_id = account_id.trim();
    let mut stored = Stored {
        addr: addr.trim().to_string(),
        creds: creds.clone(),
        paired_at: now_ms() / 1000,
        account_id: account_id.to_string(),
        user_name: user_name.trim().to_string(),
        chosen_at: now_ms(),
    };
    // The PS4's other files (it may have moved address, or been paired before it said its MAC).
    let k = key(addr);
    let mut taken = false;
    for (p, mut s) in all_stored(data_dir) {
        if key(&s.addr) != k && (creds.mac.is_empty() || s.creds.mac != creds.mac) {
            taken |= p == path;
            continue;
        }
        // The same user's, or the same keys: replaced. One that does not say whose it was is
        // replaced only by one that does not either.
        let same = s.creds.regist_key == creds.regist_key || s.account_id == account_id;
        if same {
            if stored.user_name.is_empty() {
                stored.user_name = s.user_name;
            }
            let _ = std::fs::remove_file(p);
        } else {
            taken |= p == path;
            if s.addr != stored.addr {
                s.addr.clone_from(&stored.addr);
                let _ = write_stored(&p, &s);
            }
        }
    }
    if taken {
        path = dir.join(format!(
            "{stem}-{}.json",
            crate::rp_users::pairing_id(&creds.regist_key)
        ));
    }
    write_stored(&path, &stored)?;
    Ok(path)
}

fn write_stored(path: &Path, stored: &Stored) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(stored).map_err(std::io::Error::other)?;
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)
}

/// Remove one user's pairing; true when there was one.
pub(crate) fn forget_user(data_dir: &Path, stored: &Stored) -> std::io::Result<bool> {
    let mut any = false;
    for (p, s) in all_stored(data_dir) {
        if s.creds == stored.creds && s.addr == stored.addr {
            std::fs::remove_file(p)?;
            any = true;
        }
    }
    Ok(any)
}

/// Remove every pairing for `addr`; true when there was one.
pub fn forget_stored(data_dir: &Path, addr: &str) -> std::io::Result<bool> {
    let k = key(addr);
    let mut any = false;
    for (p, s) in all_stored(data_dir) {
        if key(&s.addr) == k {
            std::fs::remove_file(p)?;
            any = true;
        }
    }
    Ok(any)
}

// ------------------------------------------------------------------ Routes

#[derive(Deserialize, Default)]
pub struct AddrArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

fn need(addr: Option<String>) -> Result<String, Box<Response>> {
    match addr.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()) {
        Some(a) => Ok(a),
        None => Err(Box::new(crate::missing_addr())),
    }
}

/// The address a query names, or the 400 for a missing one.
pub fn addr_of(q: AddrArg) -> Result<String, Box<Response>> {
    need(q.addr)
}

fn data_dir(st: &AppState) -> Result<&Path, Box<Response>> {
    st.data_dir.as_deref().ok_or_else(no_data_dir)
}

pub(crate) fn no_data_dir() -> Box<Response> {
    Box::new(api_err(
        StatusCode::SERVICE_UNAVAILABLE,
        "internal",
        "the engine has no data folder to keep the pairing in (set PS4UPLOAD_DATA_DIR)",
    ))
}

pub(crate) fn not_registered() -> Response {
    api_err(
        StatusCode::CONFLICT,
        "not_registered",
        "This PS4 is not paired for Remote Play yet. Pair it with the PIN from the PS4 first.",
    )
}

macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(r) => return *r,
        }
    };
}

#[derive(Deserialize)]
pub struct RegistBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    pin: Option<String>,
    /// The PSN account id (base64 of 8 bytes); read from the PS4 through the helper when absent.
    account_id: Option<String>,
    /// The same user's online ID, which a PS4 below firmware 7.00 is paired with; read from the
    /// PS4 through the helper when absent.
    online_id: Option<String>,
    /// That user's name, to list it by; read from the PS4 through the helper when absent.
    user_name: Option<String>,
}

/// The reason code a failed pairing answers with.
pub fn regist_reason(e: &anyhow::Error) -> &'static str {
    if e.chain().any(|c| c.is::<NotAnswering>()) {
        "not_answering"
    } else if e.chain().any(|c| c.is::<NeedsOnlineId>()) {
        "no_online_id"
    } else if format!("{e:#}").to_ascii_lowercase().contains("80108b09") {
        "wrong_pin"
    } else {
        "refused"
    }
}

/// An error text for the pairing history: any long run of digits (a PIN would be one) left out.
pub fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            run.push(c);
            continue;
        }
        if run.len() >= 6 {
            out.push('…');
        } else {
            out.push_str(&run);
        }
        run.clear();
        out.push(c);
    }
    out.pop();
    out
}

/// What a failed pairing tells the user.
pub fn regist_error(e: &anyhow::Error) -> Response {
    if e.chain().any(|c| c.is::<NotAnswering>()) {
        return api_err(
            StatusCode::GATEWAY_TIMEOUT,
            "not_answering",
            "The PS4 did not answer the pairing search. On the PS4, open Settings › Remote Play \
             Connection Settings › Add Device and keep that screen open while you pair.",
        );
    }
    if e.chain().any(|c| c.is::<NeedsOnlineId>()) {
        return api_err(
            StatusCode::CONFLICT,
            "no_online_id",
            "A PS4 on firmware below 7.00 pairs with the user's online ID, and this one did not \
             say it. Pair with the number the PS4 shows, and give `online_id`.",
        );
    }
    let text = format!("{e:#}");
    if text.to_ascii_lowercase().contains("80108b09") {
        return api_err(
            StatusCode::FORBIDDEN,
            "wrong_pin",
            "The PIN was wrong or has expired. Type the number the Add Device screen shows now.",
        );
    }
    api_err(
        StatusCode::BAD_GATEWAY,
        "refused",
        format!("Pairing did not work: {text}"),
    )
}

/// `POST /api/ps4/rp/regist {addr, pin, account_id?, online_id?}` → `{ok, nickname, mac}`.
pub async fn regist(State(st): State<AppState>, Json(b): Json<RegistBody>) -> Response {
    let addr = tri!(need(b.addr));
    let dir = tri!(data_dir(&st)).to_path_buf();
    let pin = b.pin.unwrap_or_default();
    if let Err(e) = ps4upload_rp::parse_manual_pin(&pin) {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", e.to_string());
    }
    let account = match b.account_id.filter(|a| !a.trim().is_empty()) {
        Some(a) => a,
        None => {
            let v = tri!(
                crate::api::text_call_value(
                    &st,
                    Some(addr.clone()),
                    gen::METHOD_RP_READINESS,
                    json!({})
                )
                .await
            );
            match v.get("account_id").and_then(Value::as_str) {
                Some(a) if !a.trim().is_empty() => a.to_string(),
                _ => {
                    st.rp.note_attempt(&addr, false, Some("no_account"), None);
                    return api_err(
                        StatusCode::CONFLICT,
                        "no_account",
                        "The PS4 did not say which PSN account is signed in. Sign in on the \
                             PS4 with the user you play as, then try again.",
                    );
                }
            }
        }
    };
    let who = PairUser {
        account,
        online_id: b.online_id,
        name: b.user_name,
    };
    complete_pairing(&st, &dir, &addr, pin, who).await
}

/// The Remote Play protocol of this PS4: from its own answer on the network, else from the
/// firmware its helper names. `None`: neither said.
async fn version_of(st: &AppState, addr: &str) -> Option<RpVersion> {
    let host = addr.to_string();
    let asked = tokio::task::spawn_blocking(move || ps4upload_rp::version_of(&host)).await;
    if let Ok(Some(v)) = asked {
        return Some(v);
    }
    let client = st.client.as_ref()?;
    let status = client.node_status(addr).await.ok()?;
    RpVersion::of_firmware(&status.ps5_kernel)
}

/// Who is paired: as given, the rest is read from the PS4.
struct PairUser {
    account: String,
    online_id: Option<String>,
    name: Option<String>,
}

/// The registration with the number `pin`, kept when it works.
async fn complete_pairing(
    st: &AppState,
    dir: &Path,
    addr: &str,
    pin: String,
    who: PairUser,
) -> Response {
    let PairUser {
        account,
        online_id,
        name: user_name,
    } = who;
    ps4upload_core::clog!(Info, LOG, "pairing with {addr}");
    let host = addr.to_string();
    let account_id = account.trim().to_string();
    let version = version_of(st, addr).await;
    let online_id = online_id.filter(|id| !id.trim().is_empty());
    let online_id = match version {
        Some(v) if v.pairs_by_online_id() && online_id.is_none() => {
            crate::rp_users::online_id_of_account(st, addr, &account_id).await
        }
        _ => online_id,
    };
    let r = tokio::task::spawn_blocking(move || {
        ps4upload_rp::register(&host, version, &pin, &account, online_id.as_deref())
    })
    .await;
    let creds = match r {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            ps4upload_core::clog!(Info, LOG, "pairing with {addr} failed: {e:#}");
            st.rp.note_attempt(
                addr,
                false,
                Some(regist_reason(&e)),
                Some(scrub(&format!("{e:#}"))),
            );
            return regist_error(&e);
        }
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("pairing stopped: {e}"),
            )
        }
    };
    let name = match user_name.filter(|n| !n.trim().is_empty()) {
        Some(n) => Some(n.trim().chars().take(64).collect::<String>()),
        None if st.client.is_some() => {
            crate::rp_users::name_of_account(st, addr, &account_id).await
        }
        None => None,
    };
    if let Err(e) = save_user(
        dir,
        addr,
        &creds,
        &account_id,
        name.as_deref().unwrap_or(""),
    ) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the pairing worked but could not be saved: {e}"),
        );
    }
    st.rp.note_attempt(addr, true, None, None);
    ps4upload_core::clog!(Info, LOG, "paired with {addr}");
    Json(json!({
        "ok": true,
        "nickname": creds.nickname,
        "mac": creds.mac,
        "user_name": name,
        "users": crate::rp_users::view(dir, addr),
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub struct PairBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The user said yes to turning Remote Play on: without it a PS4 with Remote Play off is
    /// left as it is (409 `remote_play_off`), so the app can ask first.
    #[serde(default)]
    turn_on_remote_play: bool,
    /// The name to list that user by; read from the PS4 when left out.
    user_name: Option<String>,
    /// For testing: let the helper try whatever it says of itself.
    #[serde(default)]
    experimental: bool,
    /// With `experimental`, for testing: end after this step ("load", "init" or "clear"), before
    /// any number is made.
    stop_after: Option<String>,
    /// With `experimental`: also after a try that crashed or hung.
    #[serde(default)]
    again: bool,
}

/// The pairing steps run in the PS4's own time: the helper gives each call up to 13 s.
const PAIR_REQUEST_TIMEOUT: Duration = Duration::from_secs(75);

/// `POST /api/ps4/rp/pair {addr, turn_on_remote_play?}` → `{ok, nickname, mac, user_name,
/// users}`: pairs as the user signed in on the PS4 with nothing to type. The helper has the PS4
/// make the number (`rp.request`); one that cannot (`auto_pair` of `rp/status` is false) answers
/// 501 `unsupported`, and the number is typed instead (`POST /api/ps4/rp/regist`). Nobody signed in
/// with an account: 409 `no_account`. A try that fails is 409 `pairing_failed` with the helper's
/// `err` and `steps`. For testing: `experimental` tries whatever the helper says of itself, and
/// with `stop_after` the answer is `{ok, steps}`.
pub async fn pair(State(st): State<AppState>, Json(b): Json<PairBody>) -> Response {
    let addr = tri!(need(b.addr.clone()));
    let dir = tri!(data_dir(&st)).to_path_buf();
    let call =
        |method: u16, body: Value| crate::api::text_call_raw(&st, Some(addr.clone()), method, body);
    if b.turn_on_remote_play {
        // One that is on already, or a helper that cannot: the request below says.
        let _ = call(gen::METHOD_RP_ENABLE, json!({ "scope": "service" })).await;
    }
    if !b.experimental && !can_pair_alone(&st, &addr).await {
        // Told apart: a helper that cannot, and none that answers.
        return match call(gen::METHOD_RP_READINESS, json!({})).await {
            Ok(_) => no_auto_pairing(),
            Err(r) => *r,
        };
    }
    pair_alone(&st, &dir, &addr, b).await
}

/// How long what a helper said of pairing by itself is taken as it was.
const CAN_PAIR_FOR: Duration = Duration::from_secs(60);
/// Longest a status waits to hear it.
const CAN_PAIR_WAIT: Duration = Duration::from_millis(1500);

type CanPair = std::collections::HashMap<String, (std::time::Instant, bool)>;
static CAN_PAIR: std::sync::Mutex<Option<CanPair>> = std::sync::Mutex::new(None);

fn can_pair_book<R>(f: impl FnOnce(&mut CanPair) -> R) -> R {
    let mut g = CAN_PAIR.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Default::default))
}

/// Whether the helper on `addr` can have the PS4 make the number (`rp.status`'s `auto_pair`). No
/// answer is a no, and is not kept.
async fn can_pair_alone(st: &AppState, addr: &str) -> bool {
    let known = can_pair_book(|b| b.get(addr).copied());
    if let Some((_, can)) = known.filter(|(at, _)| at.elapsed() < CAN_PAIR_FOR) {
        return can;
    }
    let ask =
        crate::api::text_call_raw(st, Some(addr.to_string()), gen::METHOD_RP_STATUS, json!({}));
    let Ok(Ok(v)) = tokio::time::timeout(CAN_PAIR_WAIT, ask).await else {
        return false;
    };
    let can = v["auto_pair"] == true;
    can_pair_book(|b| b.insert(addr.to_string(), (std::time::Instant::now(), can)));
    can
}

/// `GET /api/ps4/rp/capabilities?addr=` → `{ok, auto_pair, libs: [{lib, file, state, code?, have,
/// missing}]}`: what the PS4 has for pairing with nothing to type (`remoteplay`), and for a mouse
/// and a keyboard of its own. `state`: "not_looked", "no_file", "not_loaded" or "looked".
pub async fn capabilities(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let addr = tri!(need(q.addr));
    crate::api::text_call_pub(&st, Some(addr), gen::METHOD_RP_STATUS, json!({})).await
}

#[derive(Deserialize)]
pub struct LookBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// "remoteplay", "mouse" or "keyboard".
    look: Option<String>,
}

/// `POST /api/ps4/rp/capabilities {addr, look}` → the same, after looking which calls one of
/// them has. None is made, but the helper loads that part of the PS4's software, which no PS4 has
/// been seen to do yet: for testing.
pub async fn look_up(State(st): State<AppState>, Json(b): Json<LookBody>) -> Response {
    let addr = tri!(need(b.addr));
    let look = b.look.unwrap_or_default();
    if !["remoteplay", "mouse", "keyboard"].contains(&look.as_str()) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "look is remoteplay, mouse or keyboard",
        );
    }
    let body = json!({ "look": look });
    crate::api::text_call_pub(&st, Some(addr), gen::METHOD_RP_STATUS, body).await
}

/// Pairs with a number the helper has the PS4 make (payload/src/rp_pair.h).
async fn pair_alone(st: &AppState, dir: &Path, addr: &str, b: PairBody) -> Response {
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let stop = b.stop_after.filter(|s| s != "pin");
    let mut ask = json!({ "experimental": true, "again": b.again });
    if let Some(s) = &stop {
        ask["stop_after"] = json!(s);
    }
    let v: Value = match c
        .call(
            addr,
            gen::METHOD_RP_REQUEST,
            ask.to_string().as_bytes(),
            PAIR_REQUEST_TIMEOUT,
        )
        .await
    {
        Ok(r) => serde_json::from_slice(&r).unwrap_or_default(),
        Err(e) => return crate::ava1_err(&e),
    };
    if v["ok"] != true {
        let err = v["err"].as_str().unwrap_or("failed");
        st.rp.note_attempt(addr, false, Some(err), None);
        ps4upload_core::clog!(Info, LOG, "pairing without a number: {err}");
        // One that crashed or hung is the last there: ask again what it can.
        can_pair_book(|b| b.remove(addr));
        if err == "no_account" {
            return api_err(
                StatusCode::CONFLICT,
                "no_account",
                "Nobody with a PSN account is signed in on the PS4. Sign in with the user you \
                 play as, then try again.",
            );
        }
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "The PS4 did not make a pairing number. Pair with the number it shows instead.",
                "reason": "pairing_failed",
                "code": "pairing_failed",
                "err": err,
                "steps": v["steps"],
            })),
        )
            .into_response();
    }
    let pin = v["pin"].as_str().unwrap_or_default().to_string();
    let end = |done: bool| {
        crate::api::text_call_raw(
            st,
            Some(addr.to_string()),
            gen::METHOD_RP_CANCEL,
            json!({ "done": done }),
        )
    };
    if stop.is_some() || pin.is_empty() {
        let _ = end(false).await;
        return Json(json!({ "ok": true, "steps": v["steps"] })).into_response();
    }
    let account = v["account_id"].as_str().unwrap_or_default().to_string();
    let who = PairUser {
        account,
        online_id: None,
        name: b.user_name,
    };
    let r = complete_pairing(st, dir, addr, pin, who).await;
    let _ = end(r.status().is_success()).await;
    r
}

fn no_auto_pairing() -> Response {
    api_err(
        StatusCode::NOT_IMPLEMENTED,
        "unsupported",
        "This PS4's helper cannot make the pairing number. On the PS4, open Settings › Remote \
         Play Connection Settings › Add Device, and type the number it shows.",
    )
}

/// `GET /api/ps4/rp/status?addr=` → `{registered, nickname?, mac?, users: [{id, name, chosen,
/// account_known}],
/// session, auto_pair, error?}`. `auto_pair`: `rp/pair` can pair with no number to type.
pub async fn status(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let addr = tri!(need(q.addr));
    let stored = st.data_dir.as_deref().and_then(|d| load(d, &addr));
    let mut v = json!({
        "registered": stored.is_some(),
        "users": st
            .data_dir
            .as_deref()
            .map(|d| crate::rp_users::view(d, &addr))
            .unwrap_or_default(),
        "session": Phase::Idle.as_str(),
        "auto_pair": can_pair_alone(&st, &addr).await,
    });
    if let Some(s) = stored {
        v["nickname"] = json!(s.creds.nickname);
        v["mac"] = json!(s.creds.mac);
    }
    if let Some(sess) = st.rp.get(&addr) {
        v["session"] = json!(sess.shared.phase().as_str());
        v["session_id"] = json!(sess.id);
        if sess.shared.passcode_asked().is_some() {
            v["passcode"] = json!(true);
        }
        if let Some(e) = sess.shared.error() {
            v["code"] = end_word(&sess, &e);
            v["error"] = json!(e);
        }
    }
    Json(v).into_response()
}

async fn forget_addr(st: AppState, q: ForgetArg) -> Response {
    let addr = tri!(need(q.addr));
    let dir = tri!(data_dir(&st)).to_path_buf();
    // One user's pairing, or all of them.
    let one = match q.user.as_deref().filter(|u| !u.trim().is_empty()) {
        None => None,
        Some(u) => match crate::rp_users::pick(&dir, &addr, Some(u)) {
            Ok((s, _)) => Some(s),
            Err(crate::rp_users::NoUser::NotPaired) => return not_registered(),
            Err(crate::rp_users::NoUser::NoSuchUser(n)) => {
                return crate::rp_users::no_such_user(&n)
            }
        },
    };
    if let Some(s) = st.rp.get(&addr) {
        let theirs = one.as_ref().is_none_or(|o| {
            s.user()
                .is_none_or(|w| w.id == crate::rp_users::pairing_id(&o.creds.regist_key))
        });
        if theirs {
            s.stop();
        }
    }
    let gone = match &one {
        Some(o) => forget_user(&dir, o),
        None => forget_stored(&dir, &addr),
    };
    match gone {
        Ok(had) => {
            if had {
                ps4upload_core::clog!(Info, LOG, "forgot the pairing with {addr}");
            }
            Json(json!({ "ok": true, "forgotten": had })).into_response()
        }
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("could not remove the pairing: {e}"),
        ),
    }
}

#[derive(Deserialize, Default)]
pub struct ForgetArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// One user's pairing only (rp_users.rs); left out, all of them.
    user: Option<String>,
}

/// `POST /api/ps4/rp/forget {addr, user?}` → `{ok, forgotten}`.
pub async fn forget(State(st): State<AppState>, Json(b): Json<ForgetArg>) -> Response {
    forget_addr(st, b).await
}

/// `DELETE /api/ps4/rp/forget?addr=&user=` → `{ok, forgotten}`.
pub async fn forget_delete(State(st): State<AppState>, Query(q): Query<ForgetArg>) -> Response {
    forget_addr(st, q).await
}

/// `POST /api/ps4/rp/wake {addr}` → `{ok}`: a DDP WAKEUP with the stored pairing.
pub async fn wake(State(st): State<AppState>, Json(b): Json<AddrArg>) -> Response {
    let addr = tri!(need(b.addr));
    let dir = tri!(data_dir(&st));
    let Some(stored) = load(dir, &addr) else {
        return not_registered();
    };
    let cred = match stored.creds.wake_credential() {
        Ok(c) => c,
        Err(_) => {
            return api_err(
                StatusCode::CONFLICT,
                "not_registered",
                "The saved pairing for this PS4 is damaged. Forget it and pair again.",
            )
        }
    };
    ps4upload_core::clog!(Info, LOG, "wake {addr}");
    let host = addr.clone();
    match tokio::task::spawn_blocking(move || ps4upload_rp::wake(&host, &cred)).await {
        Ok(Ok(())) => Json(json!({
            "ok": true,
            // A PS4 on Tailscale that did not answer at home: it may be away, or only asleep.
            "tailnet_note": crate::tailnet_engine::engine()
                .home_silent(&addr)
                .then_some(crate::tailnet_engine::WAKE_AWAY_NOTE),
        }))
        .into_response(),
        Ok(Err(e)) => api_err(
            StatusCode::BAD_GATEWAY,
            "unreachable",
            format!("The wake message could not be sent: {e:#}"),
        ),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("wake stopped: {e}"),
        ),
    }
}

#[derive(Deserialize, Default)]
pub struct StartBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    height: Option<u32>,
    fps: Option<u32>,
    /// The video bitrate to ask for, kbit/s (2000 to 50000; a value outside is pulled in). Left
    /// out or 0, Auto: 15000 at 1080p, 10000 at 720p.
    bitrate_kbps: Option<u32>,
    /// The picture, sound and controller on this device off for this session, or on.
    picture: Option<bool>,
    /// Least delay: a page that falls behind skips ahead sooner.
    #[serde(default)]
    low_latency: bool,
    /// Which paired user to play as, when there are several (rp_users.rs). A session already
    /// running as another is 409 `busy_user`.
    user: Option<String>,
    /// Set the session up for typing into the PS4's on-screen keyboard.
    #[serde(default)]
    keyboard: bool,
    /// Set the session up for the page's microphone (voice chat). Not tried on a PS4 yet.
    #[serde(default)]
    mic: bool,
    /// With no page attached, end the session this long after the last call (at most 600 s; left
    /// out, 300).
    keep_alive_s: Option<u64>,
    /// Answer once the picture comes, the PS4 asks for the passcode, or the start fails (at most
    /// 60 s); left out, at once.
    wait_s: Option<u64>,
    /// A session already running with this PS4 is answered as started instead of `busy`.
    #[serde(default)]
    join: bool,
    /// Instant replay: keep the last this-many seconds (15, 30 or 60; 0 or none: off).
    replay_s: Option<u64>,
}

/// What a start answers with for `s`.
fn started_json(s: &Session, started: bool) -> Value {
    json!({
        "ok": true,
        "host": s.addr,
        "started": started,
        "session": s.shared.phase().as_str(),
        "session_id": s.id,
        "playing": s.shared.phase() == Phase::Streaming,
        "passcode": s.shared.passcode_asked().is_some(),
        "width": s.cfg.width,
        "height": s.cfg.height,
        "fps": s.cfg.fps,
        "bitrate_kbps": s.cfg.bitrate_kbps,
        "keep_alive_s": s.keep_alive.map(|k| k.as_secs()),
    })
}

/// `POST /api/ps4/rp/start {addr, height: 720|1080, fps: 30|60, bitrate_kbps?, keyboard?, mic?,
/// picture?, keep_alive_s?, wait_s?, join?, replay_s?}` → `{ok, started, session, session_id, playing, passcode, width, height, fps}`.
/// One session per PS4: another start while one runs is 409 `busy` (with `join`, that session).
/// A start while the session before is still ending (stopped a moment ago) waits up to 5 s for it.
pub async fn start(State(st): State<AppState>, Json(b): Json<StartBody>) -> Response {
    let addr = tri!(need(b.addr));
    let height = b.height.unwrap_or(720);
    let fps = b.fps.unwrap_or(30);
    if !matches!(height, 720 | 1080) || !matches!(fps, 30 | 60) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "height is 720 or 1080 and fps is 30 or 60",
        );
    }
    if b.keep_alive_s
        .is_some_and(|k| k == 0 || k > MAX_KEEP_ALIVE_S)
        || b.wait_s.is_some_and(|w| w > MAX_WAIT_S)
    {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("keep_alive_s is 1 to {MAX_KEEP_ALIVE_S} and wait_s 0 to {MAX_WAIT_S}"),
        );
    }
    wait_for_ending(&st.rp, &addr).await;
    if b.join {
        if let Some(s) = st.rp.get(&addr).filter(|s| s.shared.phase() != Phase::Idle) {
            if plays_as_another(&st, &s, b.user.as_deref()) {
                return busy_user(&s);
            }
            s.touch();
            return Json(started_json(&s, false)).into_response();
        }
    }
    let ask = Ask {
        height,
        fps,
        bitrate_kbps: b.bitrate_kbps,
        keyboard: b.keyboard,
        mic: b.mic,
        keep_alive_s: b.keep_alive_s.unwrap_or(KEEP_ALIVE_S),
        replay_s: b.replay_s,
        by_page: false,
        user: b.user.clone(),
    };
    let session = match begin(&st, &addr, ask) {
        Ok(s) => s,
        Err(NoStart::NoSuchUser(names)) => return crate::rp_users::no_such_user(&names),
        Err(NoStart::Busy(old)) if plays_as_another(&st, &old, b.user.as_deref()) => {
            return busy_user(&old)
        }
        Err(NoStart::NoDataDir) => return *no_data_dir(),
        Err(NoStart::NotPaired) => return not_registered(),
        Err(NoStart::Damaged) => {
            return api_err(
                StatusCode::CONFLICT,
                "not_registered",
                "The saved pairing for this PS4 is damaged. Forget it and pair again.",
            )
        }
        Err(NoStart::Busy(old)) => {
            return api_err(
                StatusCode::CONFLICT,
                "busy",
                if ending(&old) {
                    "The last Remote Play session with this PS4 is still ending. Try again in a few seconds."
                } else {
                    "A Remote Play session with this PS4 is already running."
                },
            )
        }
        Err(NoStart::Spawn(e)) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
    };
    if let Some(on) = b.picture {
        session.set_picture(on);
    }
    session.low_latency.store(b.low_latency, Ordering::Relaxed);
    let shared = session.shared.clone();
    if let Some(w) = b.wait_s.filter(|w| *w > 0) {
        let deadline = Instant::now() + Duration::from_secs(w);
        while Instant::now() < deadline {
            let phase = shared.phase();
            if phase != Phase::Starting || shared.passcode_asked().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if shared.phase() == Phase::Idle {
            let error = shared.error().unwrap_or_default();
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": format!("The session did not start: {error}"),
                    "reason": "start_failed",
                    "code": end_word(&session, &error),
                    "end": shared.last_word(),
                    "session_id": session.id,
                })),
            )
                .into_response();
        }
    }
    Json(started_json(&session, true)).into_response()
}

/// A session whose stream thread ended without saying so (it panicked) is still over: idle, with
/// an error. Left "starting" or "streaming", every later start with that PS4 was answered `busy`
/// until the engine was restarted.
struct EndOnDrop<'a> {
    rp: &'a RpState,
    session: &'a Session,
    done: bool,
}

impl Drop for EndOnDrop<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        ps4upload_core::clog!(
            Warn,
            LOG,
            "{}: session {} stopped without ending (an error inside the engine)",
            self.session.addr,
            self.session.id
        );
        self.session.shared.finish(Some(
            "Remote Play stopped because of an error inside the app. Start it again.".into(),
        ));
        self.rp.note_end(self.session);
    }
}

/// Ends `s` once it is [`Session::abandoned`].
fn keep_alive_watch(s: Arc<Session>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if s.shared.phase() == Phase::Idle {
                return;
            }
            if s.abandoned() {
                ps4upload_core::clog!(
                    Info,
                    LOG,
                    "{}: session {} ended: nobody used it for {} s",
                    s.addr,
                    s.id,
                    s.keep_alive.map(|k| k.as_secs()).unwrap_or(0)
                );
                s.stop();
                return;
            }
        }
    });
}

/// `POST /api/ps4/rp/stop {addr, session?}` → `{ok, stopped}` (false: nothing was running).
pub async fn stop(
    State(st): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(b): Json<SessionArg>,
) -> Response {
    let addr = tri!(need(b.addr));
    if let Some(r) = crate::together_guard::check(Some(&addr), &headers, b.confirm_friends) {
        return r;
    }
    let Some(s) = st.rp.get(&addr) else {
        return Json(json!({ "ok": true, "stopped": false })).into_response();
    };
    if b.session.is_some_and(|id| id != s.id) && s.shared.phase() != Phase::Idle {
        return stale(s.id);
    }
    let stopped = s.stop();
    if stopped {
        ps4upload_core::clog!(Info, LOG, "stop {addr} (session {})", s.id);
    }
    Json(json!({ "ok": true, "stopped": stopped })).into_response()
}

/// A PS4 and, when named, the session meant.
#[derive(Deserialize, Default)]
pub struct SessionArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    /// Stop even though friends are playing through Play Together (together_guard.rs).
    #[serde(default, deserialize_with = "crate::together_guard::de_confirm")]
    confirm_friends: bool,
}

fn stale(running: u64) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": format!("That is not the session running with this PS4 (that is {running})."),
            "reason": "stale_session",
            "session": running,
        })),
    )
        .into_response()
}

/// The running session `b` names (the newest running one when it names no PS4).
fn running_for(st: &AppState, b: &SessionArg) -> Result<Arc<Session>, Box<Response>> {
    crate::rp_auto::session_for(st, b.addr.as_deref(), b.session)
}

/// `GET /api/ps4/rp/session[?addr=]` → the running session (`{addr, session, phase, playing,
/// attached, passcode, keyboard, stats, …}`; `addr` null when nothing runs) and `last_session`,
/// how the last one ended.
pub async fn session(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let s = match q.addr.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => st.rp.get(a),
        None => st.rp.running().or_else(|| st.rp.newest()),
    };
    let mut v = match s.filter(|s| s.shared.phase() != Phase::Idle) {
        Some(s) => s.json(),
        None => json!({
            "addr": null,
            "host": null,
            "session": null,
            "phase": "idle",
            "playing": false,
            "last_end": st.rp.last_session().map(|l| l["end"].clone()),
        }),
    };
    v["last_session"] = st.rp.last_session().unwrap_or(Value::Null);
    Json(v).into_response()
}

#[derive(Deserialize, Default)]
pub struct ReplayQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// `1`: each sound frame with the console's index first (`[u16 BE index][Opus]`), as the
    /// player gets it; `0`: the Opus packet alone. Left out, with the index unless `addr` is
    /// given.
    index: Option<String>,
}

/// `GET /api/ps4/rp/replay[?addr=][&index=1]` → the instant replay's frames (rp_replay.rs), for
/// the page to save as a clip. 404 when no session runs, replay is off, or nothing is held yet.
pub async fn replay(State(st): State<AppState>, Query(q): Query<ReplayQuery>) -> Response {
    let index = match q.index.as_deref() {
        Some(v) => matches!(v.trim(), "1" | "true"),
        None => q.addr.is_none(),
    };
    let s = match q.addr.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => st.rp.get(a),
        None => st.rp.running(),
    };
    let parts = s
        .filter(|s| s.shared.phase() != Phase::Idle)
        .and_then(|s| s.shared.replay_parts());
    let snap = match parts {
        // Up to 256 MiB of copying: not on a reactor thread.
        Some((vh, ah, mut frames)) => tokio::task::spawn_blocking(move || {
            if !index {
                crate::rp_replay::without_index(&mut frames);
            }
            crate::rp_replay::encode(&vh, ah.as_deref(), &frames)
        })
        .await
        .ok(),
        None => None,
    };
    match snap {
        Some(b) => (
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
            axum::body::Bytes::from(b),
        )
            .into_response(),
        None => api_err(
            StatusCode::NOT_FOUND,
            "no_replay",
            "No replay yet: turn on Instant replay while a stream plays, and wait a few seconds.",
        ),
    }
}

/// `GET /api/ps4/rp/controller[?addr=]` → what the PS4 is sent: the pages' controller, the
/// automation one, both merged (`sent`), and the trigger peaks since the session started.
pub async fn controller(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let s = match q.addr.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => st.rp.get(a),
        None => st.rp.running().or_else(|| st.rp.newest()),
    };
    let Some(s) = s else {
        return Json(json!({ "addr": null, "session": null, "running": false })).into_response();
    };
    let m = s.pads();
    let analog = |peak: u8| peak > 0 && peak < 255;
    Json(json!({
        "addr": s.addr,
        "session": s.id,
        "running": s.shared.phase() != Phase::Idle,
        "host": s.addr,
        "page": state_json(&m.page),
        // What feeds the page's controller, as the player said (rp_page.rs).
        "from": s.shared.pad_from(),
        "automation": m.auto.as_ref().map(state_json),
        "sent": {
            "state": state_json(&m.sent),
            "peak_l2": m.peak_l2,
            "peak_r2": m.peak_r2,
        },
        // Only 0 or 255 ever came: the triggers act as buttons. Unknown until one was pressed.
        "triggers_analog": if m.peak_l2 == 0 && m.peak_r2 == 0 {
            Value::Null
        } else {
            json!(analog(m.peak_l2) || analog(m.peak_r2))
        },
    }))
    .into_response()
}

/// `GET /api/ps4/rp/pair/attempts` → `{attempts: [{at_ms, addr, ok, code?, reason?, detail?}]}`,
/// the last ten pairing tries since the engine started, oldest first. Never a PIN or a key.
pub async fn pair_attempts(State(st): State<AppState>) -> Response {
    Json(json!({ "attempts": st.rp.attempts() })).into_response()
}

#[derive(Deserialize, Default)]
pub struct PasscodeBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    digits: Option<String>,
    #[serde(default)]
    cancel: bool,
}

/// `POST /api/ps4/rp/passcode {addr, session?, digits | cancel}` → `{ok}`: the user's sign-in
/// passcode, while the session says `passcode: true`. Passed to the PS4, never kept or logged.
pub async fn passcode(State(st): State<AppState>, Json(b): Json<PasscodeBody>) -> Response {
    let arg = SessionArg {
        addr: b.addr,
        session: b.session,
        confirm_friends: false,
    };
    let s = tri!(running_for(&st, &arg));
    s.touch();
    let answer = match (b.digits, b.cancel) {
        (_, true) => Passcode::Cancel,
        (Some(d), false) => {
            if !ps4upload_rp::rp_stream::valid_passcode(d.trim()) {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "The passcode is four digits.",
                );
            }
            Passcode::Digits(d.trim().to_string())
        }
        (None, false) => {
            return api_err(StatusCode::BAD_REQUEST, "bad_request", "digits or cancel")
        }
    };
    if s.shared.passcode_asked().is_none() {
        return api_err(
            StatusCode::CONFLICT,
            "no_passcode_asked",
            "The PS4 is not asking for a passcode now.",
        );
    }
    if !s.shared.answer_passcode(answer) {
        return api_err(
            StatusCode::CONFLICT,
            "no_passcode_asked",
            "The PS4 is not asking for a passcode now.",
        );
    }
    Json(json!({ "ok": true, "session": s.id })).into_response()
}

#[derive(Deserialize, Default)]
pub struct KeyboardBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    text: Option<String>,
    #[serde(default)]
    accept: bool,
    #[serde(default)]
    reject: bool,
}

/// `POST /api/ps4/rp/keyboard {addr, session?, text?, accept?, reject?}` → `{ok}`: type into the
/// PS4's on-screen keyboard while it is open, for a session started with `keyboard: true`.
pub async fn keyboard(State(st): State<AppState>, Json(b): Json<KeyboardBody>) -> Response {
    let arg = SessionArg {
        addr: b.addr,
        session: b.session,
        confirm_friends: false,
    };
    let s = tri!(running_for(&st, &arg));
    s.touch();
    if !s.shared.keyboard_enabled() {
        return api_err(
            StatusCode::CONFLICT,
            "keyboard_not_enabled",
            "This session was started without the keyboard. Stop it and start it with keyboard: \
             true.",
        );
    }
    if s.shared.keyboard_open().is_none() {
        return api_err(
            StatusCode::CONFLICT,
            "keyboard_closed",
            "The PS4's on-screen keyboard is not open.",
        );
    }
    let mut inputs = Vec::new();
    if let Some(t) = b.text {
        if t.len() > crate::rp_ws::MAX_KEYBOARD_TEXT {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "the text is too long",
            );
        }
        inputs.push(KeyboardInput::Text(t));
    }
    if b.accept {
        inputs.push(KeyboardInput::Accept);
    } else if b.reject {
        inputs.push(KeyboardInput::Reject);
    }
    if inputs.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "text, accept or reject",
        );
    }
    for i in inputs {
        if !s.shared.keyboard_send(i) {
            return api_err(
                StatusCode::TOO_MANY_REQUESTS,
                "busy",
                "Too much typing is waiting. Try again.",
            );
        }
    }
    Json(json!({ "ok": true, "session": s.id })).into_response()
}

#[derive(Deserialize, Default)]
pub struct SettingsBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    #[serde(default)]
    keyframe: bool,
    /// Instant replay on with this window (15, 30 or 60 s), or off (0).
    replay_s: Option<u64>,
    /// The picture, sound and controller on this device on or off.
    picture: Option<bool>,
    height: Option<u32>,
    fps: Option<u32>,
    bitrate_kbps: Option<u32>,
}

/// `POST /api/ps4/rp/settings {addr, session?, keyframe?, replay_s?, picture?}` → `{ok, session,
/// keyframe, picture, replay_on}`: what can change while a session runs. A picture size, frame
/// rate or bitrate is set at the start: 409 `restart_needed`.
pub async fn settings(State(st): State<AppState>, Json(b): Json<SettingsBody>) -> Response {
    let arg = SessionArg {
        addr: b.addr,
        session: b.session,
        confirm_friends: false,
    };
    let s = tri!(running_for(&st, &arg));
    s.touch();
    if b.height.is_some_and(|h| h != s.cfg.height)
        || b.fps.is_some_and(|f| f != s.cfg.fps)
        || b.bitrate_kbps
            .is_some_and(|k| k != 0 && k != s.cfg.bitrate_kbps)
    {
        return api_err(
            StatusCode::CONFLICT,
            "restart_needed",
            "The picture size, frame rate and bitrate are set when a session starts: stop it, \
             then start it again with the new values.",
        );
    }
    if b.keyframe {
        s.shared.ask_keyframe();
    }
    if b.replay_s.is_some() {
        s.shared.set_replay(b.replay_s);
    }
    if let Some(on) = b.picture {
        s.set_picture(on);
    }
    Json(json!({
        "ok": true,
        "session": s.id,
        "keyframe": b.keyframe,
        "picture": !s.shared.picture_off(),
        "replay_on": s.shared.replay_s().is_some(),
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
pub struct PictureBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    on: Option<bool>,
}

/// `POST /api/ps4/rp/picture {addr, session?, on}` → `{ok, host, session, picture}`: the picture,
/// sound and controller on this device off (or back on) for the session. Go live and Play Together
/// keep the stream.
pub async fn picture(State(st): State<AppState>, Json(b): Json<PictureBody>) -> Response {
    let Some(on) = b.on else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "on is required: true or false",
        );
    };
    let arg = SessionArg {
        addr: b.addr,
        session: b.session,
        confirm_friends: false,
    };
    let s = tri!(running_for(&st, &arg));
    s.touch();
    s.set_picture(on);
    Json(json!({ "ok": true, "host": s.addr, "session": s.id, "picture": on })).into_response()
}

#[derive(Deserialize, Default)]
pub struct MicBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    session: Option<u64>,
    on: Option<bool>,
    /// Opus packets in base64, oldest first: 48 kHz stereo, 10 ms each. Dropped while the mic is
    /// off, or while a page shows the session (it sends its own).
    #[serde(default)]
    opus_b64: Vec<String>,
}

/// `POST /api/ps4/rp/mic {addr, session?, on?, opus_b64?}` → `{ok, session, on, queued}`: the
/// microphone of a session started with `mic: true`, on or off, and its sound.
pub async fn mic(State(st): State<AppState>, Json(b): Json<MicBody>) -> Response {
    use base64::Engine as _;
    let arg = SessionArg {
        addr: b.addr,
        session: b.session,
        confirm_friends: false,
    };
    let s = tri!(running_for(&st, &arg));
    s.touch();
    if !s.shared.mic_enabled() {
        return api_err(
            StatusCode::CONFLICT,
            "mic_not_enabled",
            "This session was not started with mic: true.",
        );
    }
    let frames: Option<Vec<Vec<u8>>> = b
        .opus_b64
        .iter()
        .map(|f| {
            base64::engine::general_purpose::STANDARD
                .decode(f)
                .ok()
                .filter(|p| !p.is_empty() && p.len() <= 1275)
        })
        .collect();
    let Some(frames) = frames.filter(|f| b.on.is_some() || !f.is_empty()) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "send on, or opus_b64: a list of base64 Opus packets",
        );
    };
    if let Some(on) = b.on {
        s.shared.mic_switch(on);
    }
    let mut queued = 0;
    if s.shared.viewer_count() == 0 {
        queued = frames.iter().filter(|f| s.shared.mic_frame(f)).count();
    }
    Json(json!({ "ok": true, "session": s.id, "on": s.shared.mic_on(), "queued": queued }))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creds() -> Credentials {
        Credentials {
            regist_key: "00112233445566778899aabbccddeeff".into(),
            rp_key: "ffeeddccbbaa99887766554433221100".into(),
            mac: "AABBCCDDEEFF".into(),
            nickname: "PS4-123".into(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!(
            "ps4upload-rp-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A stream thread that panics leaves its session over, not "starting" for ever (which made
    /// every later start with that PS4 `busy`).
    #[test]
    fn a_session_whose_thread_panicked_is_over() {
        let rp = Arc::new(RpState::default());
        let (tx, _rx) = mpsc::channel();
        let session = Arc::new(Session::new(
            rp.next_id(),
            "192.0.2.10",
            StreamConfig::preset(720, 30),
            Arc::new(Shared::new()),
            tx,
            None,
        ));
        assert!(rp.insert(session.clone()).is_ok());
        let (rp2, s2) = (rp.clone(), session.clone());
        let t = std::thread::spawn(move || {
            let _end = EndOnDrop {
                rp: &rp2,
                session: &s2,
                done: false,
            };
            panic!("as a bug in the stream would");
        });
        assert!(t.join().is_err());
        assert_eq!(session.shared.phase(), Phase::Idle);
        assert!(session.shared.error().is_some());
        assert_eq!(rp.last_session().unwrap()["session"], session.id);
        // The PS4 can be started again.
        let (tx, _rx) = mpsc::channel();
        let again = Arc::new(Session::new(
            rp.next_id(),
            "192.0.2.10",
            StreamConfig::preset(720, 30),
            Arc::new(Shared::new()),
            tx,
            None,
        ));
        assert!(rp.insert(again).is_ok());
    }

    /// An app that was closed, or lost its network, with a session on: the session does not
    /// stream to nobody for ever. A page that shows it keeps it.
    #[test]
    fn a_session_nobody_shows_is_abandoned_and_one_on_show_is_not() {
        let (tx, _rx) = mpsc::channel();
        let wait = Duration::from_millis(100);
        let s = Session::new(
            1,
            "192.0.2.77",
            StreamConfig::preset(720, 30),
            Arc::new(Shared::new()),
            tx,
            Some(wait),
        );
        assert!(!s.abandoned(), "its page may be on its way");
        let (page, _queue) = s.shared.add_viewer();
        std::thread::sleep(wait * 2);
        assert!(!s.abandoned(), "a page shows it");
        s.shared.remove_viewer(page);
        // (Another test's broadcast may be on for a moment, which holds every session.)
        let until = Instant::now() + Duration::from_secs(30);
        while !s.abandoned() {
            assert!(Instant::now() < until, "nobody shows it");
            std::thread::sleep(wait);
        }
    }

    fn session_with(rp: &RpState, addr: &str) -> Arc<Session> {
        let (tx, _rx) = mpsc::channel();
        Arc::new(Session::new(
            rp.next_id(),
            addr,
            StreamConfig::preset(720, 30),
            Arc::new(Shared::new()),
            tx,
            None,
        ))
    }

    /// A PS4 written with a port (the helper's, as some callers write a console) is the same
    /// PS4: one session, one pairing. As two keys a second session started for the PS4's one
    /// slot, and the pairing made without the port was "not paired" with it.
    #[test]
    fn a_ps4_with_and_without_a_port_is_one_ps4() {
        let rp = RpState::default();
        let first = session_with(&rp, "192.0.2.10");
        assert!(rp.insert(first.clone()).is_ok());
        for same in ["192.0.2.10:9130", " 192.0.2.10:9295 ", "192.0.2.10"] {
            let again = session_with(&rp, same);
            assert!(rp.insert(again).is_err(), "{same}: a second session");
            assert_eq!(rp.get(same).map(|s| s.id), Some(first.id), "{same}");
        }
        assert!(rp.insert(session_with(&rp, "192.0.2.11:9130")).is_ok());
        assert_eq!(key("[FE80::1]:9130"), key("fe80::1"));
        assert_eq!(key("PS4.local:9130"), "ps4.local");

        let d = scratch("port");
        save(&d, "192.0.2.10", &creds()).unwrap();
        assert!(load(&d, "192.0.2.10:9130").is_some());
        assert!(forget_stored(&d, "192.0.2.10:9130").unwrap());
        assert!(load(&d, "192.0.2.10").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stop, then Start at once: the start waits for the session before it to be over and then
    /// starts, where it answered 409 `busy`. One that still runs is `busy` at once, as before.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_start_waits_for_the_session_before_it_to_end() {
        let d = scratch("ending");
        // Loopback: nothing answers Remote Play there, so the new session ends by itself.
        save(&d, "127.0.0.1", &creds()).unwrap();
        let mut st = crate::tests::state(None);
        st.data_dir = Some(d.clone());
        let body = || {
            Json(serde_json::from_value::<StartBody>(json!({"addr": "127.0.0.1:9130"})).unwrap())
        };
        let read = |r: Response| async move {
            let code = r.status().as_u16();
            let b = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
            (
                code,
                serde_json::from_slice::<Value>(&b).unwrap_or_default(),
            )
        };

        let old = session_with(&st.rp, "127.0.0.1");
        assert!(st.rp.insert(old.clone()).is_ok());
        // Running: busy, with no wait.
        let t = Instant::now();
        let (code, v) = read(start(State(st.clone()), body()).await).await;
        assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{v}");
        assert!(
            v["error"].as_str().unwrap().contains("already running"),
            "{v}"
        );
        assert!(t.elapsed() < Duration::from_secs(2));

        // Stopped and still ending: the start waits, then starts a new session.
        assert!(old.stop());
        assert!(ending(&old));
        let sh = old.shared.clone();
        let ender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            sh.finish(None);
        });
        let t = Instant::now();
        let (code, v) = read(start(State(st.clone()), body()).await).await;
        ender.join().unwrap();
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["started"], true, "{v}");
        assert!(v["session_id"].as_u64().unwrap() > old.id, "{v}");
        assert!(t.elapsed() >= Duration::from_millis(250), "it did not wait");

        // The new one is stopped and over before the test's folder goes.
        let new = st.rp.get("127.0.0.1").unwrap();
        new.stop();
        let until = Instant::now() + Duration::from_secs(60);
        while new.shared.phase() != Phase::Idle && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(new.shared.phase(), Phase::Idle);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_pairing_is_kept_by_mac_found_by_address_and_forgotten() {
        let d = scratch("store");
        assert!(load(&d, "192.0.2.10").is_none());
        let p = save(&d, "192.0.2.10", &creds()).unwrap();
        assert_eq!(p.file_name().unwrap(), "aabbccddeeff.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let s = load(&d, " 192.0.2.10 ").unwrap();
        assert_eq!(s.creds, creds());
        assert!(load(&d, "192.0.2.11").is_none());
        // The same PS4 at a new address: one file, found at the new address only.
        save(&d, "192.0.2.11", &creds()).unwrap();
        assert!(load(&d, "192.0.2.10").is_none());
        assert!(load(&d, "192.0.2.11").is_some());
        assert_eq!(std::fs::read_dir(d.join("rp")).unwrap().count(), 1);
        assert!(forget_stored(&d, "192.0.2.11").unwrap());
        assert!(!forget_stored(&d, "192.0.2.11").unwrap());
        assert!(load(&d, "192.0.2.11").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Two users of one PS4: each keeps a pairing, the last one paired or picked is played as,
    /// and one can be forgotten alone.
    #[test]
    fn a_ps4_may_be_paired_as_several_users() {
        let d = scratch("users");
        let other = Credentials {
            regist_key: "aa112233445566778899aabbccddeeff".into(),
            ..creds()
        };
        save_user(&d, "192.0.2.10", &creds(), "AAAA", "Anna").unwrap();
        save_user(&d, "192.0.2.10", &other, "BBBB", "Ben").unwrap();
        let v = crate::rp_users::view(&d, "192.0.2.10");
        assert_eq!(v.len(), 2);
        assert_eq!(load(&d, "192.0.2.10").unwrap().user_name, "Ben");
        let pick = |u: &str| crate::rp_users::pick(&d, "192.0.2.10", Some(u)).ok();
        let (anna, _) = pick("anna").unwrap();
        assert_eq!(anna.account_id, "AAAA");
        for same in ["AAAA", "Anna", anna.creds.regist_key.as_str()] {
            let id = crate::rp_users::pairing_id(same);
            let by = if same.len() > 20 { id.as_str() } else { same };
            assert_eq!(pick(by).unwrap().0.user_name, "Anna", "{by}");
        }
        assert!(pick("Zoe").is_none());
        std::thread::sleep(Duration::from_millis(5));
        mark_chosen(&d, &anna).unwrap();
        assert_eq!(load(&d, "192.0.2.10").unwrap().user_name, "Anna");
        // Paired again: replaced, not added, and it keeps its name.
        save_user(&d, "192.0.2.10", &creds(), "AAAA", "").unwrap();
        assert_eq!(stored_for(&d, "192.0.2.10").len(), 2);
        assert_eq!(load(&d, "192.0.2.10").unwrap().user_name, "Anna");
        // The PS4 has a new address: both users are there.
        save_user(&d, "192.0.2.11", &other, "BBBB", "Ben").unwrap();
        assert!(stored_for(&d, "192.0.2.10").is_empty());
        assert_eq!(stored_for(&d, "192.0.2.11").len(), 2);
        let (ben, _) = crate::rp_users::pick(&d, "192.0.2.11", Some("Ben"))
            .ok()
            .unwrap();
        assert!(forget_user(&d, &ben).unwrap());
        assert_eq!(load(&d, "192.0.2.11").unwrap().user_name, "Anna");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn file_names_stay_in_the_folder() {
        assert_eq!(file_stem("AABBCCDDEEFF", "x"), "aabbccddeeff");
        assert_eq!(file_stem("", "192.0.2.10"), "192.0.2.10");
        assert_eq!(file_stem("", "../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_stem("zz", "ps4.local"), "ps4.local");
        assert_eq!(file_stem("", ""), "_");
    }

    #[test]
    fn pairing_errors_say_what_to_do() {
        let e = anyhow::Error::new(NotAnswering {
            detail: "no answer".into(),
        });
        let r = regist_error(&e);
        assert_eq!(r.status(), StatusCode::GATEWAY_TIMEOUT);
        let e = anyhow::anyhow!("the PIN was wrong or has expired (reason 80108B09)");
        assert_eq!(regist_error(&e).status(), StatusCode::FORBIDDEN);
        let e = anyhow::anyhow!("the console refused the registration");
        assert_eq!(regist_error(&e).status(), StatusCode::BAD_GATEWAY);
    }
}
