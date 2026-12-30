// Ported from PS5Upload's engine (join.rs and its modules). Not tried on a PS4 yet.
//! **On a PS4** (read this first; the rest describes the protocol as both engines speak it): PS4
//! Remote Play carries one controller, the session's own, and the PS4 helper makes no guest
//! controllers yet (vpad.rs). So a guest plays only on that controller ([`STREAM_SEAT`], Player
//! 1, one player: [`Party::player_cap`]), one at a time, and everyone else in the room watches as
//! a viewer until the host passes them the controller (`POST /api/join/seat {"to": "pass"}`,
//! room_rp.rs). A helper that has guest controllers (`vpad.*`, asked with `vpad.status`:
//! [`vpad::has_pads`]) gives guests 2-4 controllers of their own, as on a PS5, and the text
//! below about Players 2-4, helper pads and the user picker on the TV applies; without one it
//! does not.
//!
//! Play Together (#641): friends join the host's Remote Play as Player 2-4.
//!
//! The host (the computer running the Remote Play session) opens Play Together for the console
//! being played and hands out an invite link (`http://<this computer>:<port>/join#i=<key>`). A
//! guest's browser opens `GET /join` (the guest page) and connects `GET /api/join/ws`; the host
//! allows them, and they get Player N: their own virtual DualSense on the console (the helper's
//! `vpad.*`, `crate::vpad`), the session's picture and sound, and their controller's
//! rumble and light bar.
//!
//! **Guest socket** (`/api/join/ws`, the only Play Together route a LAN peer reaches). A friend's
//! PS5 running PS5Upload Play also reaches it over Tailscale when this computer is on the tailnet
//! through PS5Upload itself (no Tailscale app here): the engine's own node serves the engine's port
//! to a guest listener that holds only this socket and PS5Upload Play's (`crate::tailnet_guest`),
//! and the handler sees the friend's 100.x address, as it would a LAN peer's:
//! * first message `{"hello": {"invite"?: key, "code"?: short code, "resume"?: token, "name":
//!   "…"}}` (`invite`: the link; `code`: typed, case and dashes ignored; neither: a "Playing
//!   nearby" join from the mesh presence; every new guest asks the host); answers
//!   `{"stage": "asking"}` (waiting for the host), `{"stage": "waiting", "why": "host_stopped"}`
//!   (a guest coming back while the host restarts Play), then `{"stage": "joined", "player": n,
//!   "token": t, "hevc": bool, "track": bool}` (`track`: an internet guest's pictures come on the
//!   RTP video track its page offered, not on the channel; join_net/rtc.rs) or `{"stage": "refused", "why": "key" | "expired" | "full" |
//!   "denied" | "no_answer" (the host did not answer in time) | "closed" | "not_playing" |
//!   "old_helper" | "unreachable" | "slow_down" (5 wrong codes in a minute) | "seat_taken" (a
//!   resume to the stream's controller, which the host needs back, with no pad free)}`.
//! * the hello may say what the guest plays on ([`ClientInfo`]): `"client": {"kind": "ps5",
//!   "app": "play", "v": "13.0.0", "caps": {"hevc", "main10", "raw_pad", "timing"}}` (all
//!   optional, short words only, unknown keys ignored). The host sees it (`client_kind`,
//!   `client_app`, `client_v` on the ask and the guest); a guest whose app said it cannot decode
//!   the session's codec gets `codec_warning` ("hevc", "main10") in "joined" and its status, the
//!   host the same on the ask and the guest (nobody is refused for it). `raw_pad`: its pad
//!   frames carry libScePad's button bits; `timing`: its pictures come as kind 7 (with the
//!   engine's time, as the host's page can ask) and its pongs carry `engine_us`.
//! * play again ([`crate::join_friends`]): `"remember": true` in the hello gets a friend pass in
//!   "joined" (`"friend": pass`) once the host lets them in; `"again": pass` later asks the host
//!   for the console it was for, also with Play Together closed while that console is being played
//!   (opened for the ask, closed again unless the host lets them in); refused `"friend"` (a pass
//!   this engine doesn't know), `"slow_down"` (asked again within 20 s) or `"not_playing"`.
//!   `"pass": pass` (13.0.2) only says who this is, beside an invite, a code or a nearby ask: the
//!   host's ask then shows "Played with you before" (`friend` in the views); never a way in.
//!   `"inbox": {"room", "hub"}` names the guest app's waiting room on the hub (for the host's
//!   "Send invite to <friend>'s PS5").
//! * guest → engine: binary pad frames ([`parse_pad`]), `{"ping": t}` (answered `{"pong": t}`),
//!   `{"leave": 1}`.
//! * engine → guest: the session's picture and sound exactly as the watch party gets them (same
//!   binary kinds, `rp_stream_api::add_player`), `{"status": {...}}` every second,
//!   `{"rumble": [l, r], "light": [r, g, b]}` when the game changes them, `{"bye": "kicked" |
//!   "closed" | "replaced" | "host_stopped" | "lost" (the console no longer has their
//!   controller) | "seat_taken" (the host needed the stream's controller back and no pad was
//!   free)}` (the socket then closes). The engine also sends a
//!   WebSocket ping every second; the browser's automatic pong gives the guest's round trip.
//!
//! **Viewers** (13.0.8): a guest who watches and hears the game with no player's seat. A room
//! has two limits that never count against each other: players (`max_players`, 1-3 guests) and
//! viewers (`room.viewers`, 0-4, default 2; saved as `watchers`), so a room full of players still
//! takes viewers. On the wire (every addition is a new key: an older page or app sends none and
//! ignores them all):
//! * the hello may say `"role": "viewer"` (a knock over the hub: `{"knock": {…, "role":
//!   "viewer"}}`, join_net/lobby.rs). Only that word, only in a new guest's hello; anything else
//!   is a player. A client sends it only to an engine whose capabilities list `"viewers"`
//!   (`caps` in the preview, the card, "joined"): an older engine would take it for a player.
//!   The door is a player's: the invite or code, the room's password, the friends rule, or the
//!   host's answer (the ask shows `"role": "viewer"`, the TV says "wants to watch"); the lock,
//!   blocks and visibility apply alike. Refusals carry `"role": "viewer"`; `full` then counts
//!   the viewers' places (`allowed`, `in`), and `no_viewers` says the room takes none.
//! * `{"stage": "joined", "role": "viewer", "player": 0, "viewer": {"paused": bool, "why": null
//!   | "players" | "host", "talk": bool}, …}` (a player's has `"role": "player"`); a knock's
//!   answer `{"stage": "knocked", "role": "viewer", …}`. A resume keeps the room's role.
//! * engine → guest: `{"role": {"role": "viewer" | "player", "player": n, "was": n}}` when the
//!   host moves them between a seat and watching (same socket, no reconnect; with `"viewer": {…}`
//!   beside it when they now watch); `{"viewer": {"paused", "why", "talk"}}` whenever a pause or
//!   the host's leave to talk changes (`why`: `"players"` = paused to keep the game smooth,
//!   `"host"` = the host paused them). The status carries `role` and `viewer` every second, and
//!   `room.viewers: [{name, id, you, paused}]`, `room.viewers_max` beside `room.players`.
//! * guest → engine: a viewer's pad frames, `{"keyframe": true}`, `{"ready": …}` and
//!   `{"release": …}` are dropped here ([`play`], [`Party::input_to`]; counted in
//!   `viewers[].dropped`). Chat is theirs; their voice is refused (`comms_refused`, `why:
//!   "viewer"`) unless the host lets them talk (join_comms.rs). No message from a guest changes
//!   a role: only the host's side does (`POST /api/join/seat`, join_room_api.rs).
//! * a viewer may ask the host for a seat: `{"seat_ask": true}`, answered on the same socket
//!   with `{"seat_ask": {"ok": true, "shown_s": 120}}` (the host sees it for that long) or
//!   `{"seat_ask": {"ok": false, "why": "full" | "slow_down" | "old_client" | "player",
//!   "retry_s": n}}` (`full`: no player's seat is free; `slow_down`: one ask per
//!   [`SEAT_ASK_GAP`] per guest, `retry_s` says when; `old_client`: their hello does not list
//!   `"viewers"`, so the host could not move them; `player`: they have a seat). Nothing else
//!   happens: the host sees `asks_seat: true` and `asks_seat_s` (seconds since the ask) on that
//!   viewer's row in `GET /api/join` (and in the PS5 app's view) for [`SEAT_ASK_SHOWN`], and
//!   answers with the seat move they already have (`POST /api/join/seat {id, to: "seat"}`), or
//!   with "not now" (`POST /api/join/viewer {id, seat_ask: false}`, [`Party::decline_seat_ask`]:
//!   the ask stops showing and the viewer is told `{"seat_ask": {"ok": false, "why": "not_now",
//!   "retry_s": n}}`), or not at all. The viewer's status has `viewer.asked_seat` while it
//!   shows. A move either way ends the ask.
//! * they never cost the players anything: one bounded queue per guest that only the stream's
//!   `try_send` fills (a slow viewer skips to a later keyframe by itself), no keyframe asked of
//!   the console on a viewer's behalf except one shared ask after
//!   [`crate::room_rp::VIEWER_KEY_WAIT`] with none, at most one per
//!   [`crate::room_rp::VIEWER_KEY_GAP`], and they are paused, newest first, while a
//!   player's link shows trouble ([`Party::tick_viewers`], [`TROUBLE_RTT_MS`]).
//! * the host's views: `GET /api/join` has `viewers` (never in `guests`), `viewers_in`,
//!   `viewers_max`, `players_trouble`, and `role` on each of `pending`; the host acts on a
//!   viewer by `id` (`/api/join/kick`, `/seat`, `/viewer`, `/mute`). An ask to play whose client
//!   lists `"viewers"` (`pending[].can_watch`) may be answered `allow: "watch"` ("Let them
//!   watch"): the same door already passed, a viewer's place instead of a seat ([`decide_on`]).
//!
//! **Internet guests** ([`crate::join_net`]) carry the same messages over a WebRTC data channel
//! labelled `"join"` instead of the socket: the guest session ([`guest_session`]) runs over
//! [`GuestSocket`], which both implement. Binary messages are cut into pieces there
//! (`join_net::chunk`), and a ping goes as a framed message the page answers.
//!
//! The `token` is the guest's resume credential: a guest whose socket drops keeps their player
//! (and the console keeps their controller and their signed-in user: the engine keeps heart-
//! beating the helper's slot) for [`RESUME_WINDOW`], and comes back with `{"hello": {"resume":
//! token}}`, no approval needed. One socket per token: a second one replaces the first.
//!
//! Play Together is tied to the host's running session on that console: a guest cannot join
//! while none runs, and when it ends every guest is told `host_stopped`, their pads are removed
//! after [`HOST_GRACE`], and Play Together closes unless the host plays again within
//! [`HOST_RESTART_WINDOW`] (then guests come back with their token).
//!
//! **Host API** (this computer by a loopback name, or a peer `PS4UPLOAD_ALLOW_IP` admits: the web
//! UI of a NAS engine): `GET /api/join?addr=`, `POST /api/join/open | close | invite | decide |
//! kick | playing | settings` (see [`router`]), and `GET /api/join/relay?url=` (an app joining a
//! friend through its own engine).
//!
//! **On the TV:** while a guest asks, the host's console shows a notification too (the helper's
//! `toast.send`, [`notice_ask`]): the host may be in a game with PS5Upload out of sight. One per
//! ask, a few a minute at most, best effort.
//!
//! **To the helper**, one link thread per console ([`link`]) sends each player's latest state
//! (coalesced, but a press is never lost: [`link::SlotIo::plan`]), one call in flight, a heartbeat
//! every [`vpad::HEARTBEAT`], reopens the pads after a helper restart, and polls the rumble and
//! light bar.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::vpad::{self, Motion, PadState, Touch};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use ps4upload_rp::ControllerState;
use tokio::sync::{mpsc, oneshot};

use crate::pad_link::{random_key, same_key};
use crate::room_rp::host_key;

/// How far ahead an invite's end is set. While its room is open the end moves on by itself
/// ([`Party::tick`]): a link sent in a chat works for as long as the room does, until New link or
/// Close room. And how long an invite nobody took up keeps a session with no page of the host's
/// ([`needs_session`]).
const INVITE_TTL: Duration = Duration::from_secs(30 * 60);
/// A guest whose socket dropped keeps their player this long.
pub(crate) const RESUME_WINDOW: Duration = Duration::from_secs(60);
/// After the host's session ends, the guests' pads stay this long (a quick restart keeps them).
const HOST_GRACE: Duration = Duration::from_secs(5);
/// After the host's session ends, Play Together closes unless the host plays again this soon.
const HOST_RESTART_WINDOW: Duration = Duration::from_secs(60);
/// Guests playing at once at most, with a helper that has guest controllers (Players 2-4). PS4
/// Remote Play itself carries one controller (the session's own, [`STREAM_SEAT`]): without guest
/// controllers one guest plays at a time and the others watch until the host passes it
/// ([`Party::player_cap`], [`vpad::guest_cap`]).
pub(crate) const MAX_GUESTS: u8 = 3;
/// How long a guest waits for the host's answer.
const ASK_WAIT: Duration = Duration::from_secs(90);
/// How long an ask waits for an answer before it goes on the TV as well. A notification there can't
/// be taken back: a host who answers in the app at once got one that asked for what was done.
const NOTICE_AFTER: Duration = Duration::from_secs(5);
/// A guest must say hello this soon after connecting.
const HELLO_WAIT: Duration = Duration::from_secs(10);
/// How long the helper may take to make a guest's pad.
const OPEN_WAIT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });
/// How often a guest hears its status (and the engine pings it).
const STATUS_EVERY: Duration = Duration::from_secs(1);
/// Pictures queued for a player before it skips to the next keyframe (the host page's queue).
pub(crate) const PLAYER_QUEUE: usize = 6;
/// A guest who left stays on the host's list this long.
const LEFT_SHOWN: Duration = Duration::from_secs(30);
/// Guest connects per address per minute.
const CONNECTS_PER_MIN: usize = 10;
/// This computer's own guest sockets per minute (its browser, its tests): more, but not unbounded.
const LOOPBACK_CONNECTS_PER_MIN: usize = 120;
/// The largest message a guest's socket takes. Theirs are a hello (a key, a token, a name), a
/// ping, a leave and pad frames (at most 51 bytes): all well under 1 KiB. The host's way out
/// (pictures, sound, status) is not limited by it.
pub(crate) const GUEST_MSG_MAX: usize = 4096;
/// A guest's pad frames reach the helper link at most this many a second on average (a pad
/// sends 60-120), with bursts of [`PAD_BURST`] (frames bunched up by the network); more are
/// folded into the latest, never queued.
const PAD_RATE: f64 = 250.0;
const PAD_BURST: f64 = 32.0;
/// How often each open Play Together checks the host's session, expiries and resumes.
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// The player who uses the session's own controller: on a PS4 the only one a guest can have. No
/// slot, no "Who's using this controller?": it plays as the user the session signed in. A guest
/// gets it when no page of the host's shows the session, or when the host passes it.
const STREAM_SEAT: u8 = 1;
/// After a guest's pick on the TV, ✕ still needs a move first this long: the menus after it
/// (Add User, the one-time guest's Quick Play) may offer the host's user again.
const PICK_SETTLE: Duration = Duration::from_secs(20);
/// Only one player picks on the TV at a time per console (Quick Play, 13.1.12): the others wait
/// their turn with a quiet pad. A turn with no pick ends after this (the player then "hasn't
/// picked yet" until the host gives them another try).
const PICK_TURN_MAX: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 45 });
/// A pick of a user another controller uses (the host's, or another player's) is undone at once;
/// this many in [`WRONG_PICK_WINDOW`] and their controller stays off until the host gives it back.
const WRONG_PICKS_MAX: usize = 3;
const WRONG_PICK_WINDOW: Duration = Duration::from_secs(600);
/// A wrong pick shows on the player's card and page this long (or until they pick again).
const WRONG_PICK_SHOWN: Duration = Duration::from_secs(60);
/// After a pick of the host's own user, the host is told how to get it back this long.
const HOST_FIX_SHOWN: Duration = Duration::from_secs(180);
/// The PS5 has at most this many users signed in at once: with that many and no free guest, a
/// player can't get one (Quick Play adds a user).
const USERS_SIGNED_IN_MAX: usize = 4;
/// States the PS5 refused in a row (none taken since) before a guest and the host are told their
/// presses aren't reaching the TV (#1079: a PS5 on 4.03 refused every state of every guest pad).
const PAD_REFUSED_RUN: u64 = 3;
/// The d-pad: a press of one moves the console's focus off the user it offered.
const DPAD: u32 = vpad::button::UP | vpad::button::DOWN | vpad::button::LEFT | vpad::button::RIGHT;
/// The left stick this far from its centre moves the focus as the d-pad does.
const STICK_NAV: u8 = 80;
/// How often, while a guest picks a user on the TV, the console's user in front (the host's) is
/// looked up again, for the guest's "don't pick <name>" hint.
const FRONT_USER_EVERY: Duration = Duration::from_secs(10);
/// Guest → engine binary kind: one pad state.
pub(crate) const KIND_PAD: u8 = 0x01;
/// The optional motion block's tag inside a pad frame.
const PAD_MOTION: u8 = 0x02;
/// Viewers pause before players suffer ([`Party::tick_viewers`]). A player is **in trouble**
/// while they are connected and any of these holds: pictures of theirs were skipped to a
/// keyframe in the last 5 s (`behind`), their page says its picture stood still for more than
/// 150 ms since its last report ("stutters" or "poor"), or their round trip is at least
/// [`TROUBLE_RTT_MS`] and at least twice their own average (a far-away friend's steady 200 ms is
/// not trouble; a jump to it is).
///
/// Trouble for [`VIEWER_PAUSE_AFTER`] without a break pauses the newest viewer still watching;
/// each further [`VIEWER_PAUSE_STEP`] of it pauses the next. Viewers the room paused come back
/// oldest first: the first once every player has been fine for the resume wait
/// ([`VIEWER_RESUME_AFTER`] to begin with), the next after as long again. Trouble that returns
/// within [`VIEWER_PROBATION`] of a resume doubles that wait (to [`VIEWER_RESUME_MAX`] at most),
/// so a link that cannot carry the viewers does not flap between the two; the wait goes back to
/// its start after [`VIEWER_CALM`] with everyone watching. A viewer the host paused stays paused
/// until the host resumes them.
const TROUBLE_RTT_MS: u32 = 150;
const VIEWER_PAUSE_AFTER: Duration = Duration::from_secs(2);
const VIEWER_PAUSE_STEP: Duration = Duration::from_secs(4);
const VIEWER_RESUME_AFTER: Duration = Duration::from_secs(10);
const VIEWER_RESUME_MAX: Duration = Duration::from_secs(120);
const VIEWER_PROBATION: Duration = Duration::from_secs(30);
const VIEWER_CALM: Duration = Duration::from_secs(60);
/// A viewer's ask for a seat (`{"seat_ask": true}`, [`Party::seat_ask`]): one per guest per
/// [`SEAT_ASK_GAP`], shown to the host on their row for [`SEAT_ASK_SHOWN`].
const SEAT_ASK_GAP: Duration = Duration::from_secs(30);
const SEAT_ASK_SHOWN: Duration = Duration::from_secs(120);
/// Spectator ids for players (pad_link's phones count up from 1).
const SPECTATOR_BASE: u64 = 1 << 62;
/// A guest's gyro is held to this (rad/s: a DualSense reads up to 2000 deg/s, 34.9 rad/s).
const GYRO_MAX: f32 = 40.0;
/// A guest's accelerometer is held to this (g: a DualSense reads up to 8 g).
const ACCEL_MAX: f32 = 16.0;
/// Motion beyond this is no reading at all: the motion block is dropped.
const MOTION_ABSURD: f32 = 1e5;

// ── Guest pad frames ─────────────────────────────────────────────────────────────────────────────

/// One guest's input as far as this engine can follow it, for a bug report. A friend whose presses
/// do nothing on the TV ("Who's using this controller?" on a PS5 on 4.03) is either sending
/// nothing pressed (`pressed` 0: their page or app holds the input back), held back here
/// (`x_held`: ✕ with no move first), refused by the console (`refused`, `err`), or taken by it
/// (`taken`) and still not acted on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PadTrace {
    /// Pad states from the guest with a button down (the left stick pushed far counts as the
    /// d-pad).
    pressed: u64,
    /// The buttons (libScePad's bits) of the last such state.
    last_buttons: u32,
    /// ✕ presses held back while the TV may offer the host's user.
    x_held: u64,
    /// States the helper put on the pad, and those the console refused, with the last refusal's
    /// errno ([`link::Event::Io`]).
    taken: u64,
    refused: u64,
    err: Option<i32>,
    /// States refused since the console last took one (all of them while it took none).
    refused_run: u64,
}

impl PadTrace {
    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "pressed": self.pressed,
            "last_buttons": format!("{:#x}", self.last_buttons),
            "x_held": self.x_held,
            "taken": self.taken,
            "refused": self.refused,
            "err": self.err,
            "refused_run": self.refused_run,
        })
    }

    /// The link's counts (cumulative for the pad it has now; lower ones are a new pad's).
    fn counts(&mut self, taken: u64, refused: u64) {
        if taken < self.taken || refused < self.refused {
            // A new pad: its own counts.
            self.refused_run = if taken == 0 { refused } else { 0 };
        } else if taken > self.taken {
            self.refused_run = 0;
        } else {
            self.refused_run += refused - self.refused;
        }
        self.taken = taken;
        self.refused = refused;
    }

    /// The PS5 keeps refusing this guest's controller: nothing they press reaches the TV.
    fn input_refused(&self) -> bool {
        self.refused_run >= PAD_REFUSED_RUN
    }

    /// Their input can have reached the TV: the PS5 took a state and isn't refusing them now.
    fn reaches_tv(&self) -> bool {
        self.taken > 0 && !self.input_refused()
    }
}

/// A guest's binary pad frame: `[0x01][u32 LE seq][u32 LE buttons][u8 lx ly rx ry l2 r2]
/// [u8 ntouch][ntouch × (u8 id, u16 LE x, u16 LE y)]` and optionally `[0x02][6 × f32 LE: gyro
/// x y z, accel x y z]`. None when malformed (more than two fingers, a short or long frame,
/// motion that is not a finite number). Motion beyond [`MOTION_ABSURD`] is dropped (the frame's
/// buttons, sticks and touch still count); the rest is held to what a DualSense reads
/// ([`GYRO_MAX`], [`ACCEL_MAX`]), so the helper never refuses a state for it. `buttons` are the
/// apps' bits (`PadButton`, the same as Remote Play's), turned into the helper's (libScePad's,
/// `vpad::from_app`); sticks 0-255 (128 at rest), touch in 1920 × 1080, gyro in rad/s, accel in
/// g. `seq` is the guest's (it may start anywhere): the link numbers what it sends to the helper
/// itself. `raw`: the guest's app said its buttons are libScePad's already (`caps.raw_pad`, a
/// native PS5 app): kept as they are (`vpad::from_raw`).
pub(crate) fn parse_pad(b: &[u8], raw: bool) -> Option<(u32, PadState)> {
    if b.len() < 16 || b[0] != KIND_PAD {
        return None;
    }
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let seq = u32_at(1);
    let buttons = u32_at(5);
    let n = b[15] as usize;
    if n > vpad::MAX_TOUCH {
        return None;
    }
    let touch_end = 16 + n * 5;
    if b.len() < touch_end {
        return None;
    }
    let touch = (0..n)
        .map(|i| {
            let o = 16 + i * 5;
            Touch {
                id: b[o],
                x: u16::from_le_bytes([b[o + 1], b[o + 2]]),
                y: u16::from_le_bytes([b[o + 3], b[o + 4]]),
            }
        })
        .collect();
    let motion = match &b[touch_end..] {
        [] => None,
        [PAD_MOTION, rest @ ..] if rest.len() == 24 => {
            let f = |i: usize| {
                f32::from_le_bytes([
                    rest[i * 4],
                    rest[i * 4 + 1],
                    rest[i * 4 + 2],
                    rest[i * 4 + 3],
                ])
            };
            let v: Vec<f32> = (0..6).map(f).collect();
            if v.iter().any(|x| !x.is_finite()) {
                return None;
            }
            if v.iter().any(|x| x.abs() > MOTION_ABSURD) {
                // no sensor reads that: the motion block goes, the rest of the frame stays
                None
            } else {
                let g = |x: f32| x.clamp(-GYRO_MAX, GYRO_MAX);
                let a = |x: f32| x.clamp(-ACCEL_MAX, ACCEL_MAX);
                Some(Motion {
                    gyro: [g(v[0]), g(v[1]), g(v[2])],
                    accel: [a(v[3]), a(v[4]), a(v[5])],
                })
            }
        }
        _ => return None,
    };
    Some((
        seq,
        PadState {
            buttons: if raw {
                vpad::from_raw(buttons, b[13], b[14])
            } else {
                vpad::from_app(buttons, b[13], b[14])
            },
            lx: b[9],
            ly: b[10],
            rx: b[11],
            ry: b[12],
            l2: b[13],
            r2: b[14],
            touch,
            motion,
        },
    ))
}

// ── State ────────────────────────────────────────────────────────────────────────────────────────

/// The host's choices (one set for every console).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Settings {
    /// Take PS and Create from guests who are playing (they keep them while picking a user).
    /// On unless the host turns it off: a friend's PS could quit the game, or update the console
    /// past its exploit (#649).
    pub block_system_buttons: bool,
    /// Guests at most (1-3).
    pub max_players: u8,
    /// A friend may get the stream's own controller (Player 1, the session's user) while this
    /// device shows no picture and no phone plays on it. On unless the host turns it off: on a
    /// PS4 it is the only controller a friend can play on (settings read without it say on too).
    #[serde(default = "yes")]
    pub stream_seat: bool,
    /// The host may make internet invites (a room on the signalling hub, WebRTC to the guest:
    /// crate::join_net). On unless the host turns it off.
    #[serde(default = "yes")]
    pub internet_invites: bool,
    /// The signalling hub (`wss://`; `ws://` only to this computer).
    #[serde(default = "default_hub")]
    pub hub_url: String,
    /// Where the guest pages are: internet links open `<page_base>join/`, `pad/` or `share/`
    /// (crate::join_net::page_base). The website's unless the host runs their own.
    #[serde(default = "default_page_base")]
    pub page_base: String,
    /// STUN servers (`host:port`) the engine asks for its outside address.
    #[serde(default = "default_stun")]
    pub stun: Vec<String>,
    /// Ask the router for a port (UPnP-IGD, NAT-PMP / PCP) while an internet invite is open.
    #[serde(default = "yes")]
    pub upnp: bool,
    /// The UDP port internet friends connect to (every address of this computer). 0: the engine
    /// picks one on its first run and keeps it, so a port forwarded on the router stays right
    /// (#822). Kept across restarts; a change takes effect the next time the engine starts.
    #[serde(default)]
    pub port: u16,
    /// Internet guests whose page offers it get the picture as an RTP video track (the browser's
    /// own jitter buffer, retransmission and decoder: crate::join_net::rtc), not on the data
    /// channel. On unless the host turns it off; off, or a page that offers no track, keeps the
    /// data channel.
    #[serde(default = "yes")]
    pub video_track: bool,
    /// PS5Upload Play may find this engine on the LAN (crate::play_discovery). On unless the host
    /// turns it off.
    #[serde(default = "yes")]
    pub play_discovery: bool,
    /// The Play Room's settings (crate::join_room; no secrets: the password lives apart).
    #[serde(default)]
    pub room: crate::join_room::RoomCfg,
}

fn yes() -> bool {
    true
}

// The defaults are this run's: the built-in ones, or what a self-hosted engine's environment set
// (crate::self_host).
fn default_hub() -> String {
    crate::room_env::defaults().hub_url.clone()
}

fn default_page_base() -> String {
    crate::room_env::defaults().page_base.clone()
}

fn default_stun() -> Vec<String> {
    crate::room_env::defaults().stun.clone()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            block_system_buttons: true,
            max_players: MAX_GUESTS,
            stream_seat: true,
            internet_invites: true,
            hub_url: default_hub(),
            page_base: default_page_base(),
            stun: default_stun(),
            upnp: true,
            port: 0,
            video_track: true,
            play_discovery: true,
            room: crate::join_room::RoomCfg::default(),
        }
    }
}

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

pub(crate) fn settings() -> Settings {
    SETTINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// At most one log line a second of one kind for one guest, and how many were skipped since
/// the last one that went out.
#[derive(Debug, Default, Clone)]
struct LogGate {
    last: Option<Instant>,
    skipped: u32,
}

impl LogGate {
    const EVERY: Duration = Duration::from_secs(1);

    /// `Some(skipped since the last)` when a line may go out now; `None` (counted) when not.
    fn pass(&mut self, now: Instant) -> Option<u32> {
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < Self::EVERY)
        {
            self.skipped = self.skipped.saturating_add(1);
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.skipped))
    }

    /// What a line adds for the lines skipped before it.
    fn more(skipped: u32) -> String {
        if skipped == 0 {
            String::new()
        } else {
            format!(" ({skipped} more not logged)")
        }
    }
}

// ── Kept across restarts ─────────────────────────────────────────────────────────────────────────

/// Where the engine keeps "Invites work", the internet friends' port, and the hub, page base and
/// STUN servers while they differ from this run's defaults, and the host's switches while they
/// differ from theirs (in its data folder). "Guests play as" lasts one engine run.
const INVITES_FILE: &str = "play_together.json";

/// "Invites work" as the API says it: "anywhere" (the one link: the internet invite, which also
/// works on the Wi-Fi) or "wifi" (the home network's link only): `internet_invites` on or off.
pub(crate) fn invites_word(anywhere: bool) -> &'static str {
    if anywhere {
        "anywhere"
    } else {
        "wifi"
    }
}

/// The settings as the API shows them: every field, `invites` (the same choice as
/// `internet_invites`, in the words of Settings › App › Play Together), and `sources`: where
/// `hub_url`, `page_base` and `stun` come from ("custom": set in Settings; "environment": a
/// self-hosted engine's variables; "default"), and `built_in_hub`: this engine's own hub when
/// it runs one (crate::builtin_hub: `{port, public_url, stun_ports}`, read-only), else null.
pub(crate) fn settings_view(s: &Settings) -> serde_json::Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    v["invites"] = invites_word(s.internet_invites).into();
    v["sources"] = crate::room_env::defaults().sources(&s.hub_url, &s.page_base, &s.stun);
    v["built_in_hub"] = crate::room_env::builtin_hub_view();
    v
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StoredInvites {
    /// "anywhere" or "wifi".
    #[serde(default)]
    invites: Option<String>,
    /// The older name of the same choice (internet invites on or off), read too.
    #[serde(default, skip_serializing)]
    internet_invites: Option<bool>,
    /// Settings::port (absent: none chosen yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    /// Settings::hub_url, page_base and stun, each only while it is not the default (absent: the
    /// default, which a self-hosted engine's environment may change from run to run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hub_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stun: Option<Vec<String>>,
    /// The host's switches in the Play Together panel (Block PS & Create, Play as me, the most
    /// players, Ask the router, Picture as video), each only while it is not the default (absent:
    /// the default), so the next Play Together and the next run start as the host left them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    block_system_buttons: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_players: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stream_seat: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upnp: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    video_track: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    play_discovery: Option<bool>,
    /// The Play Room (crate::join_room::RoomCfg::stored): only what differs from its defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    room: Option<serde_json::Value>,
}

/// What the file says, each part checked as the settings check it (None: nothing saved, or
/// nothing usable).
#[derive(Debug, Default, PartialEq, Eq)]
struct Saved {
    /// true: anywhere.
    anywhere: Option<bool>,
    port: Option<u16>,
    hub_url: Option<String>,
    page_base: Option<String>,
    stun: Option<Vec<String>>,
    block_system_buttons: Option<bool>,
    max_players: Option<u8>,
    stream_seat: Option<bool>,
    upnp: Option<bool>,
    video_track: Option<bool>,
    play_discovery: Option<bool>,
    room: Option<crate::join_room::RoomCfg>,
}

/// Each field read on its own: one that doesn't parse (a hand-edited `max_players: 300`) is
/// left at its default, and every other kept setting still loads.
fn read_invites(path: &std::path::Path) -> Saved {
    let Some(serde_json::Value::Object(o)) =
        crate::settings_store::read_kept_or_aside::<serde_json::Value>(path)
    else {
        return Saved::default();
    };
    fn field<T: serde::de::DeserializeOwned>(
        o: &serde_json::Map<String, serde_json::Value>,
        key: &str,
    ) -> Option<T> {
        serde_json::from_value(o.get(key)?.clone()).ok()
    }
    let s = StoredInvites {
        invites: field(&o, "invites"),
        internet_invites: field(&o, "internet_invites"),
        port: field(&o, "port"),
        hub_url: field(&o, "hub_url"),
        page_base: field(&o, "page_base"),
        stun: field(&o, "stun"),
        block_system_buttons: field(&o, "block_system_buttons"),
        max_players: field(&o, "max_players"),
        stream_seat: field(&o, "stream_seat"),
        upnp: field(&o, "upnp"),
        video_track: field(&o, "video_track"),
        play_discovery: field(&o, "play_discovery"),
        room: o.get("room").cloned(),
    };
    let anywhere = match s.invites.as_deref() {
        Some("anywhere") => Some(true),
        Some("wifi") => Some(false),
        _ => s.internet_invites,
    };
    Saved {
        anywhere,
        port: s.port.filter(|p| port_ok(*p) && *p != 0),
        hub_url: s.hub_url.filter(|h| crate::join_net::hub_url_ok(h)),
        page_base: s.page_base.and_then(|b| crate::join_net::page_base(&b)),
        stun: s.stun.and_then(|v| clean_stun(&v)),
        block_system_buttons: s.block_system_buttons,
        max_players: s.max_players.filter(|n| (1..=MAX_GUESTS).contains(n)),
        stream_seat: s.stream_seat,
        upnp: s.upnp,
        video_track: s.video_track,
        play_discovery: s.play_discovery,
        room: s
            .room
            .as_ref()
            .map(|r| crate::join_room::RoomCfg::from_stored(Some(r))),
    }
}

/// A port the settings take: 0 (the engine picks) or 1024-65535 (no privileged port).
pub(crate) fn port_ok(p: u16) -> bool {
    p == 0 || p >= 1024
}

/// Writes what is kept of `s`: the hub, page base and STUN servers only where they differ from
/// `d` (so a reset to the default leaves nothing behind, and a default from the environment is
/// not frozen into the file).
fn write_invites(
    path: &std::path::Path,
    s: &Settings,
    d: &crate::room_env::Defaults,
) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| crate::room_env::describe("the Play Together setting", dir, &e))?;
    }
    let body = serde_json::to_vec_pretty(&StoredInvites {
        invites: Some(invites_word(s.internet_invites).to_string()),
        internet_invites: None,
        port: (s.port != 0).then_some(s.port),
        hub_url: (s.hub_url != d.hub_url).then(|| s.hub_url.clone()),
        page_base: (s.page_base != d.page_base).then(|| s.page_base.clone()),
        stun: (s.stun != d.stun).then(|| s.stun.clone()),
        block_system_buttons: (!s.block_system_buttons).then_some(false),
        max_players: (s.max_players != MAX_GUESTS).then_some(s.max_players),
        stream_seat: (!s.stream_seat).then_some(false),
        upnp: (!s.upnp).then_some(false),
        video_track: (!s.video_track).then_some(false),
        play_discovery: (!s.play_discovery).then_some(false),
        room: s.room.stored(),
    })
    .map_err(|e| e.to_string())?;
    // Written aside, on the disk, and renamed over: a crash mid-write never leaves half a file
    // (nor, after a power cut, the name on an empty one). Each write has its own file aside:
    // two at once on one name mixed their bytes (a short body over a long one kept the long
    // one's tail), and the file then read as nothing saved.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "json.{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&body)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(|e| crate::room_env::describe("the Play Together setting", path, &e))
}

/// `s` with what was saved put on it: a saved setting wins over the defaults (the environment's
/// too).
fn apply_saved(s: &mut Settings, saved: Saved) {
    if let Some(a) = saved.anywhere {
        s.internet_invites = a;
    }
    if let Some(p) = saved.port {
        s.port = p;
    }
    if let Some(h) = saved.hub_url {
        s.hub_url = h;
    }
    if let Some(b) = saved.page_base {
        s.page_base = b;
    }
    if let Some(v) = saved.stun {
        s.stun = v;
    }
    if let Some(v) = saved.block_system_buttons {
        s.block_system_buttons = v;
    }
    if let Some(v) = saved.max_players {
        s.max_players = v;
    }
    if let Some(v) = saved.stream_seat {
        s.stream_seat = v;
    }
    if let Some(v) = saved.upnp {
        s.upnp = v;
    }
    if let Some(v) = saved.video_track {
        s.video_track = v;
    }
    if let Some(v) = saved.play_discovery {
        s.play_discovery = v;
    }
    if let Some(v) = saved.room {
        s.room = v;
    }
}

fn invites_path() -> Option<std::path::PathBuf> {
    ps4upload_core::state_dir::state_dir().map(|d| d.join(INVITES_FILE))
}

/// The kept settings as they were last set; called once as the engine starts. Nothing saved
/// (every engine before 12.1 kept Allow internet invites for one run only, on at each start):
/// anywhere, and the defaults.
pub(crate) fn load_invites() {
    let Some(saved) = invites_path().map(|p| read_invites(&p)) else {
        return;
    };
    let mut g = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = g.clone().unwrap_or_default();
    apply_saved(&mut s, saved);
    *g = Some(s);
}

/// The port the engine picked for internet friends (Settings::port 0): kept for the next runs.
pub(crate) fn keep_picked_port(port: u16) {
    if cfg!(test) || port == 0 {
        return;
    }
    let s = {
        let mut g = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = g.clone().unwrap_or_default();
        if s.port != 0 {
            return;
        }
        s.port = port;
        *g = Some(s.clone());
        s
    };
    save_invites(&s);
}

/// Saves what is kept of the settings (never from the tests: they would write the user's own
/// data folder).
fn save_invites(s: &Settings) {
    if cfg!(test) {
        return;
    }
    // One save at a time, of the settings as they are now: two at once (two switches flipped
    // together) could otherwise rename the older one last and keep it.
    static SAVING: Mutex<()> = Mutex::new(());
    let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let now = SETTINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| s.clone());
    if let Some(p) = invites_path() {
        if let Err(e) = write_invites(&p, &now, crate::room_env::defaults()) {
            crate::log_at!(Warn, "together", "join: {e}");
        }
    }
}

/// The PS5 user a player plays as when they have one: given by the host (`POST
/// /api/join/assign`, optional since Quick Play in 13.1.12), picked by the player on the TV, or a
/// Quick Play guest an earlier player left free. The helper seats the player's pad in it as it is
/// made (`vpad.open` with `bind_user`), so the console does not ask "Who's using this
/// controller?" again. It belongs to the player, not to a player number: it follows them when
/// they move, comes back with them within the return window, and is free again once they leave
/// or move to watching.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SeatProfile {
    /// Their player number now, 2-4.
    pub player: u8,
    /// The console's user id (`user.list`).
    pub user: u32,
    /// The user's name as the console showed it when the host gave it.
    #[serde(default)]
    pub name: String,
    /// The user was in front when it was given (and is not the host's: the host's own is never
    /// given). The helper seats the one in front only with this flag.
    #[serde(default)]
    pub owner: bool,
}

/// Who gave a player their user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum By {
    /// The host ("Give a PS5 user instead", `POST /api/join/assign`).
    #[default]
    Host,
    /// The player picked it on the TV (a Quick Play guest, or a free profile): kept so a pad made
    /// again (Give controller back, a rejoin, a helper restart) is seated in it with no picker.
    Picked,
    /// The engine gave them a Quick Play guest an earlier player left signed in.
    Leftover,
    /// The engine gave them a free local user (signed in, no PlayStation account, not the host's,
    /// on no pad) when their picking turn came: no picker at all (13.1.13).
    Auto,
}

/// What a player plays as: the user and its name, whether it was in front then, and who gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Assigned {
    pub user: u32,
    pub name: String,
    pub owner: bool,
    pub by: By,
}

impl Assigned {
    fn seat(&self, player: u8) -> SeatProfile {
        SeatProfile {
            player,
            user: self.user,
            name: self.name.clone(),
            owner: self.owner,
        }
    }
}

/// Tests about something else than who plays as whom: every new player on these consoles is
/// given a user at once (0x100 + their number), as if the host had.
#[cfg(test)]
static TEST_AUTO_USERS: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

#[cfg(test)]
fn test_auto_user(console: &str, player: u8) -> Option<Assigned> {
    let on = TEST_AUTO_USERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|s| s.contains(&host_key(console)));
    on.then(|| Assigned {
        user: 0x100 + u32::from(player),
        name: format!("User{player}"),
        owner: false,
        by: By::Host,
    })
}

/// The user given to guest `id` on `key`'s party, as the seat for `player` (their number now).
fn assigned_seat(key: &str, id: u64, player: u8) -> Option<SeatProfile> {
    with_party(key, |p| {
        p.guests
            .iter()
            .find(|g| g.id == id)
            .and_then(|g| g.assigned.as_ref())
            .map(|a| a.seat(player))
    })
    .flatten()
}

/// Another user (or none, or one where there was none): the pad must be seated again.
fn seat_changed(had: Option<&SeatProfile>, want: Option<&SeatProfile>) -> bool {
    had.map(seat_bind_of) != want.map(seat_bind_of)
}

fn seat_bind_of(p: &SeatProfile) -> vpad::Bind {
    vpad::Bind {
        user: p.user,
        owner: p.owner,
    }
}

/// The host's own user on each console (by [`host_key`]): Player 1, the user the stream plays
/// as, chosen and confirmed by the host before the room opens (`POST /api/join/host_user`). Never
/// given to a player. Unknown: the user in front is taken for the host's, as before.
static HOST_USER: Mutex<Option<HashMap<String, (u32, String)>>> = Mutex::new(None);

pub(crate) fn host_user(console: &str) -> Option<(u32, String)> {
    HOST_USER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&host_key(console)).cloned())
}

pub(crate) fn set_host_user(console: &str, v: Option<(u32, String)>) {
    let mut g = HOST_USER.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    match v {
        Some(v) => m.insert(host_key(console), v),
        None => m.remove(&host_key(console)),
    };
}

/// Tests: the local users (no PlayStation account) of each console, as the helper would say.
#[cfg(test)]
pub(crate) static TEST_LOCAL_USERS: Mutex<Option<HashMap<String, Vec<u32>>>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn set_test_local_users(console: &str, v: Option<Vec<u32>>) {
    let mut g = TEST_LOCAL_USERS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    match v {
        Some(v) => m.insert(host_key(console), v),
        None => m.remove(&host_key(console)),
    };
}

/// The users on `console` with no PlayStation account (local users), as the running stream's
/// watch last read the registry ([`crate::rp_user_watch::local_users`]); None when not known,
/// and then nobody is taken for local.
pub(crate) fn local_users(console: &str) -> Option<Vec<u32>> {
    #[cfg(test)]
    {
        return TEST_LOCAL_USERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|m| m.get(&host_key(console)).cloned());
    }
    #[allow(unreachable_code)]
    crate::room_env::local_users(console).map(|v| v.into_iter().map(|(id, _)| id).collect())
}

/// The user each player played as last time on a console (by [`host_key`], then the friend pass
/// id or the device tag): offered first in the host's list when they come back. This engine's
/// run only; never given without the host's confirm.
type LastUsers = HashMap<String, HashMap<String, (u32, String)>>;
static LAST_USER: Mutex<Option<LastUsers>> = Mutex::new(None);

fn who_key(g: &Guest) -> Option<String> {
    g.meta
        .friend
        .as_ref()
        .map(|f| format!("f:{f}"))
        .or_else(|| g.meta.tag.as_ref().map(|t| format!("t:{t}")))
}

fn remember_user(console: &str, g: &Guest) {
    let (Some(who), Some(a)) = (who_key(g), g.assigned.as_ref()) else {
        return;
    };
    let mut m = LAST_USER.lock().unwrap_or_else(|e| e.into_inner());
    m.get_or_insert_with(HashMap::new)
        .entry(host_key(console))
        .or_default()
        .insert(who, (a.user, a.name.clone()));
}

/// `{id, name}` of the user `g` played as last time here, or null.
fn last_user(console: &str, g: &Guest) -> serde_json::Value {
    let Some(who) = who_key(g) else {
        return serde_json::Value::Null;
    };
    LAST_USER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&host_key(console)))
        .and_then(|m| m.get(&who))
        .map(|(id, name)| serde_json::json!({"id": id, "name": name}))
        .unwrap_or(serde_json::Value::Null)
}

/// The PS5's users as last read here (by [`host_key`]): the signed-in ones (read by `GET
/// /api/join/profiles`, every assign, and PS5Upload Play's `users` intent), and every user on it
/// (read at most once per [`STORED_USERS_EVERY`]: the ones to sign in first). PS5Upload Play's
/// list for giving a player a user is made from it ([`users_view`]).
#[derive(Default)]
struct SeenUsers {
    signed_in: Vec<vpad::ConsoleUser>,
    stored: Vec<(u32, String)>,
}
static SEEN_USERS: Mutex<Option<HashMap<String, SeenUsers>>> = Mutex::new(None);

fn with_seen<R>(console: &str, f: impl FnOnce(&mut SeenUsers) -> R) -> R {
    let mut g = SEEN_USERS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new)
        .entry(host_key(console))
        .or_default())
}

/// The users signed in on `console` were read now: kept for the views, and a player whose user
/// signed out on the PS5 (after a restart, most often) has their input stopped and their page
/// waits, until it is signed in again.
pub(crate) fn users_seen(console: &str, users: &[vpad::ConsoleUser]) {
    with_seen(console, |s| s.signed_in = users.to_vec());
    let fx = with_party(&host_key(console), |p| {
        let mut fx = Vec::new();
        for g in p.guests.iter_mut().filter(|g| g.active()) {
            let Some(a) = g.assigned.as_ref() else {
                continue;
            };
            let gone = g.slot_open && !users.iter().any(|u| u.id == a.user);
            if gone != g.user_gone {
                g.user_gone = gone;
                fx.push(Effect::Log(format!(
                    "join: Player {}'s user on {} is {}",
                    g.player,
                    p.console,
                    if gone {
                        "signed out: their input stops"
                    } else {
                        "signed in again"
                    }
                )));
            }
        }
        fx
    })
    .unwrap_or_default();
    apply(console, fx);
}

/// Why user `user` can't be given to guest `id` now, or Ok with its name and whether it is in
/// front. `users`: the users signed in on the PS4 (only those can be given).
/// - `signed_out`: not signed in on the PS4;
/// - `host_user`: the host's own (the one the host chose, or, not chosen, the one in front);
/// - `in_use`: another player (here or within their return window) has it.
pub(crate) fn assign_check(
    users: &[vpad::ConsoleUser],
    host: Option<u32>,
    taken: &[u32],
    user: u32,
) -> Result<(String, bool), &'static str> {
    let Some(u) = users.iter().find(|u| u.id == user) else {
        return Err("signed_out");
    };
    let host = host.or_else(|| users.iter().find(|u| u.foreground).map(|u| u.id));
    match host {
        Some(h) if h == user => return Err("host_user"),
        // Nobody known to be the host's: any one could be.
        None => return Err("host_unknown"),
        _ => {}
    }
    if taken.contains(&user) {
        return Err("in_use");
    }
    Ok((clean_name(Some(&u.name)), u.foreground))
}

/// What goes to a guest's socket.
#[derive(Debug)]
pub(crate) enum Out {
    Text(serde_json::Value),
    /// `{"bye": why}`, then the socket closes.
    Bye(&'static str),
}

/// A guest's socket: its generation (a newer socket replaces it) and its queue.
struct Conn {
    gen: u64,
    tx: mpsc::Sender<Out>,
}

/// One guest's health, written by its socket without the lock.
#[derive(Default)]
pub(crate) struct Stats {
    /// The last round trip in ms (0 = not measured yet).
    rtt_ms: AtomicU32,
    rtt_max: AtomicU32,
    rtt_sum: AtomicU64,
    rtt_n: AtomicU64,
    /// Pictures skipped to the next keyframe (a full queue).
    skipped: Arc<AtomicU64>,
    /// Pictures waiting in its queue.
    queue: AtomicUsize,
    pad_frames: AtomicU64,
    /// Pictures were skipped in the last few seconds: this guest's connection can't keep up.
    behind: AtomicBool,
    /// The guest's keyframe asks that reached the console (at most one a [`KEY_ASK_GAP`]).
    key_asks: AtomicU64,
    /// What the guest's page said last about its picture (`{"stats": …}`, every 2 s at most).
    page: Mutex<Option<PageReport>>,
    /// Their role as the stream and their socket read it without the lock: a viewer (no seat:
    /// nothing of theirs reaches the console) and whether their picture and sound are paused.
    /// Only the host's side sets it ([`Party::admit_viewer`], the seat moves, the pauses): no
    /// message from a guest does.
    watch: Arc<crate::room_rp::WatchOnly>,
    /// What a viewer's socket sent that is a player's to send and was dropped here (pad frames,
    /// keyframe asks).
    viewer_dropped: AtomicU64,
}

/// A guest page's report on its picture: totals since its picture started, kept as numbers only.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PageReport {
    /// Pictures drawn, dropped (waiting for a keyframe, or behind), arriving over 50 ms after
    /// the one before.
    frames: u64,
    dropped: u64,
    late: u64,
    /// Average decode time over the last report, ms.
    decode_ms: f64,
    /// Over 100 ms without a new picture: how often, in all, the longest (ms).
    stalls: u64,
    stall_ms: u64,
    worst_stall_ms: u64,
    /// Times the picture waited for a keyframe.
    key_waits: u64,
    /// "webcodecs" or "mse" (the picture on the data channel), "track" (the video track: the
    /// numbers are the browser's own, `getStats` inbound-rtp).
    decoder: Option<&'static str>,
    /// The video track's: the browser's jitter buffer delay (average, ms), and the NACKs and PLIs
    /// it sent.
    jitter_ms: Option<f64>,
    nacks: Option<u64>,
    plis: Option<u64>,
    /// Times the page started the track's picture again because it stood still while its bytes
    /// kept coming (an iPhone's first try froze until the page was opened again).
    restarts: Option<u64>,
    /// What stops the picture on the page ("decode": its decoder failed, "no_hevc"), and the
    /// codec it set up (e.g. "avc1.640028"): a page that never drew a picture says why (#720).
    problem: Option<&'static str>,
    codec: Option<String>,
    /// The sound once it started (#720: an iPhone guest's sound stuttered and the host's log had
    /// nothing about it): its path ("webcodecs" or "wasm", decoded on the page and scheduled;
    /// "mse", the media player), and its counters: decoded, covered (a lost packet concealed),
    /// late (an underrun: it ran dry), dropped (too far ahead), and the media player's jumps.
    sound: Option<&'static str>,
    snd_decoded: Option<u64>,
    snd_concealed: Option<u64>,
    snd_underruns: Option<u64>,
    snd_dropped: Option<u64>,
    snd_jumps: Option<u64>,
    /// The way the guest's app or page chose and how good it measures it (join_route.rs):
    /// `route` ("lan", "tailscale", "internet"), `tier` (a tier word), its round trip, jitter and
    /// loss (per thousand), how often it changed way, how many backups it keeps and the best
    /// one's tier.
    route: Option<&'static str>,
    tier: Option<crate::join_route::Tier>,
    route_rtt_ms: Option<u64>,
    route_jitter_ms: Option<u64>,
    route_loss: Option<u64>,
    route_switches: Option<u64>,
    backups: Option<u64>,
    backup_tier: Option<crate::join_route::Tier>,
    /// Stalled time since the report before (ms), and when this one came.
    stall_ms_recent: u64,
    at: Option<Instant>,
}

/// Reports closer together than this are ignored (the page sends one every 2 s).
const PAGE_REPORT_GAP: Duration = Duration::from_millis(1500);

impl PageReport {
    /// The page's `{"stats": …}`, its numbers taken (anything else ignored); None when it has none.
    fn from_page(v: &serde_json::Value) -> Option<PageReport> {
        let o = v.as_object()?;
        let n = |k: &str| {
            o.get(k)
                .and_then(|x| x.as_f64())
                .filter(|x| x.is_finite() && *x >= 0.0)
                .map(|x| x.min(1e12))
        };
        Some(PageReport {
            frames: n("frames")? as u64,
            dropped: n("dropped").unwrap_or(0.0) as u64,
            late: n("late").unwrap_or(0.0) as u64,
            decode_ms: (n("decode_ms").unwrap_or(0.0).min(10_000.0) * 10.0).round() / 10.0,
            stalls: n("stalls").unwrap_or(0.0) as u64,
            stall_ms: n("stall_ms").unwrap_or(0.0) as u64,
            worst_stall_ms: n("worst_stall_ms").unwrap_or(0.0) as u64,
            key_waits: n("key_waits").unwrap_or(0.0) as u64,
            decoder: match o.get("decoder").and_then(|d| d.as_str()) {
                Some("webcodecs") => Some("webcodecs"),
                Some("mse") => Some("mse"),
                Some("track") => Some("track"),
                // A native app's own decoder (the PS5's, the PS4's).
                Some("native") => Some("native"),
                Some("ps5") => Some("ps5"),
                Some("ps4") => Some("ps4"),
                _ => None,
            },
            jitter_ms: n("jitter_ms").map(|x| (x.min(60_000.0) * 10.0).round() / 10.0),
            nacks: n("nacks").map(|x| x as u64),
            plis: n("plis").map(|x| x as u64),
            restarts: n("restarts").map(|x| x as u64),
            problem: match o.get("problem").and_then(|d| d.as_str()) {
                Some("decode") => Some("decode"),
                Some("no_hevc") => Some("no_hevc"),
                _ => None,
            },
            codec: o
                .get("codec")
                .and_then(|d| d.as_str())
                .filter(|c| {
                    !c.is_empty()
                        && c.len() <= 40
                        && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
                })
                .map(str::to_string),
            sound: match o.get("snd").and_then(|d| d.as_str()) {
                Some("webcodecs") => Some("webcodecs"),
                Some("wasm") => Some("wasm"),
                Some("mse") => Some("mse"),
                Some("native") => Some("native"),
                Some("ps5") => Some("ps5"),
                Some("ps4") => Some("ps4"),
                _ => None,
            },
            snd_decoded: n("snd_decoded").map(|x| x as u64),
            snd_concealed: n("snd_concealed").map(|x| x as u64),
            snd_underruns: n("snd_underruns").map(|x| x as u64),
            snd_dropped: n("snd_dropped").map(|x| x as u64),
            snd_jumps: n("snd_jumps").map(|x| x as u64),
            route: o
                .get("route")
                .and_then(|d| d.as_str())
                .and_then(crate::join_route::route_word),
            tier: o
                .get("tier")
                .and_then(|d| d.as_str())
                .and_then(crate::join_route::Tier::from_word),
            route_rtt_ms: n("route_rtt_ms").map(|x| x.min(60_000.0) as u64),
            route_jitter_ms: n("route_jitter_ms").map(|x| x.min(60_000.0) as u64),
            route_loss: n("route_loss").map(|x| x.min(1000.0) as u64),
            route_switches: n("route_switches").map(|x| x as u64),
            backups: n("backups").map(|x| x.min(16.0) as u64),
            backup_tier: o
                .get("backup_tier")
                .and_then(|d| d.as_str())
                .and_then(crate::join_route::Tier::from_word),
            ..PageReport::default()
        })
    }

    /// The sound's part of the "left" line, when the page said how its sound went.
    fn sound_line(&self) -> String {
        let Some(path) = self.sound else {
            return String::new();
        };
        let mut parts = Vec::new();
        for (v, what) in [
            (self.snd_decoded, "decoded"),
            (self.snd_concealed, "covered"),
            (self.snd_underruns, "ran dry"),
            (self.snd_dropped, "dropped"),
            (self.snd_jumps, "jumps"),
        ] {
            if let Some(v) = v {
                parts.push(format!("{v} {what}"));
            }
        }
        if parts.is_empty() {
            format!("; sound {path}")
        } else {
            format!("; sound {path}: {}", parts.join(", "))
        }
    }

    /// How the picture looks to the guest now: "smooth", "stutters" or "poor", from the time it
    /// stood still since the report before (a page that stopped reporting says nothing).
    fn quality(&self, now: Instant) -> Option<&'static str> {
        let at = self.at?;
        if now.saturating_duration_since(at) > Duration::from_secs(10) {
            return None;
        }
        Some(match self.stall_ms_recent {
            0..=150 => "smooth",
            151..=600 => "stutters",
            _ => "poor",
        })
    }

    fn json(&self, now: Instant) -> serde_json::Value {
        serde_json::json!({
            "frames": self.frames,
            "dropped": self.dropped,
            "late": self.late,
            "decode_ms": self.decode_ms,
            "stalls": self.stalls,
            "stall_ms": self.stall_ms,
            "worst_stall_ms": self.worst_stall_ms,
            "key_waits": self.key_waits,
            "decoder": self.decoder,
            "jitter_ms": self.jitter_ms,
            "nacks": self.nacks,
            "plis": self.plis,
            "restarts": self.restarts,
            "problem": self.problem,
            "codec": self.codec,
            "sound": self.sound,
            "snd_underruns": self.snd_underruns,
            "snd_dropped": self.snd_dropped,
            "snd_concealed": self.snd_concealed,
            "snd_jumps": self.snd_jumps,
            "route": self.route,
            "tier": self.tier.map(|t| t.word()),
            "route_rtt_ms": self.route_rtt_ms,
            "route_jitter_ms": self.route_jitter_ms,
            "route_loss": self.route_loss,
            "route_switches": self.route_switches,
            "backups": self.backups,
            "backup_tier": self.backup_tier.map(|t| t.word()),
            "stall_ms_recent": self.stall_ms_recent,
            "age_s": self.at.map(|t| now.saturating_duration_since(t).as_secs()),
            "quality": self.quality(now),
        })
    }
}

impl Stats {
    /// A page report: kept unless the last came under [`PAGE_REPORT_GAP`] ago. A report whose
    /// totals went down is a new picture (a reconnect): its stalled time counts from zero.
    /// Returns the way it says it uses now when that changed (for the log): (before, now).
    fn page_report(
        &self,
        v: &serde_json::Value,
        now: Instant,
    ) -> Option<(Option<&'static str>, &'static str)> {
        let mut r = PageReport::from_page(v)?;
        let mut g = self.page.lock().unwrap_or_else(|e| e.into_inner());
        let before = g.as_ref();
        if before
            .and_then(|b| b.at)
            .is_some_and(|t| now.saturating_duration_since(t) < PAGE_REPORT_GAP)
        {
            return None;
        }
        r.stall_ms_recent = match before {
            Some(b) if r.stall_ms >= b.stall_ms && r.frames >= b.frames => r.stall_ms - b.stall_ms,
            _ => r.stall_ms,
        };
        let was = before.and_then(|b| b.route);
        let changed = r.route.filter(|w| Some(*w) != was).map(|w| (was, w));
        r.at = Some(now);
        *g = Some(r);
        changed
    }

    /// The way and tier the guest said in a report under 10 s old.
    fn said_route(&self, now: Instant) -> (Option<&'static str>, Option<crate::join_route::Tier>) {
        let g = self.page.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_ref() {
            Some(r)
                if r.at.is_some_and(|t| {
                    now.saturating_duration_since(t) <= Duration::from_secs(10)
                }) =>
            {
                (r.route, r.tier)
            }
            _ => (None, None),
        }
    }

    fn page_json(&self, now: Instant) -> serde_json::Value {
        self.page
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|r| r.json(now))
            .unwrap_or(serde_json::Value::Null)
    }

    /// For the "left" line: how the page's picture went, from its last report.
    fn page_line(&self) -> String {
        let g = self.page.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_ref() {
            None => "the page never reported its picture".into(),
            Some(r) => format!(
                "picture {} {}{}: {} drawn, {} stalls{}{}{}",
                r.decoder.unwrap_or("?"),
                r.codec.as_deref().unwrap_or("?"),
                r.problem.map(|p| format!(" ({p})")).unwrap_or_default(),
                r.frames,
                r.stalls,
                r.restarts
                    .filter(|&n| n > 0)
                    .map(|n| format!(", started again {n} times (it stood still)"))
                    .unwrap_or_default(),
                r.jitter_ms
                    .map(|j| format!(", jitter {j} ms"))
                    .unwrap_or_default(),
                r.sound_line(),
            ),
        }
    }

    fn quality(&self, now: Instant) -> Option<&'static str> {
        self.page
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|r| r.quality(now))
    }

    fn rtt(&self, ms: u32) {
        self.rtt_ms.store(ms.max(1), Ordering::Relaxed);
        self.rtt_max.fetch_max(ms, Ordering::Relaxed);
        self.rtt_sum.fetch_add(ms as u64, Ordering::Relaxed);
        self.rtt_n.fetch_add(1, Ordering::Relaxed);
    }
    fn rtt_now(&self) -> Option<u32> {
        Some(self.rtt_ms.load(Ordering::Relaxed)).filter(|&v| v > 0)
    }

    /// This player's link shows trouble now (the rule: [`TROUBLE_RTT_MS`]'s comment).
    fn trouble(&self, now: Instant) -> bool {
        if self.behind.load(Ordering::Relaxed) {
            return true;
        }
        if matches!(self.quality(now), Some("stutters" | "poor")) {
            return true;
        }
        let n = self.rtt_n.load(Ordering::Relaxed);
        let avg = self.rtt_sum.load(Ordering::Relaxed).checked_div(n);
        match (self.rtt_now(), avg) {
            // (a first measurement has nothing to be compared with)
            (Some(rtt), Some(avg)) if n >= 3 => {
                rtt >= TROUBLE_RTT_MS && u64::from(rtt) >= avg.saturating_mul(2)
            }
            _ => false,
        }
    }
}

/// Why a viewer's picture and sound are held back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pause {
    /// A player's link showed trouble: the game comes first. Ends by itself.
    Players,
    /// The host paused them: until the host resumes them.
    Host,
}

impl Pause {
    fn word(self) -> &'static str {
        match self {
            Pause::Players => "players",
            Pause::Host => "host",
        }
    }
}

/// The room's watch over its viewers ([`Party::tick_viewers`]).
#[derive(Debug)]
struct ViewerGuard {
    trouble_since: Option<Instant>,
    fine_since: Option<Instant>,
    last_pause: Option<Instant>,
    last_resume: Option<Instant>,
    /// How long players must be fine before a viewer comes back (grows when a resume did not hold).
    resume_wait: Duration,
}

impl Default for ViewerGuard {
    fn default() -> Self {
        ViewerGuard {
            trouble_since: None,
            fine_since: None,
            last_pause: None,
            last_resume: None,
            resume_wait: VIEWER_RESUME_AFTER,
        }
    }
}

pub(crate) struct Guest {
    id: u64,
    name: String,
    player: u8,
    /// The guest's resume credential (sent to the guest only).
    token: String,
    /// The helper slot's owner token (sent to the console only).
    pad_token: String,
    conn: Option<Conn>,
    /// The address of their last socket (never shown or logged): see [`holds_a_place`].
    ip: Option<IpAddr>,
    /// Since when the guest's socket is gone (Reconnecting).
    away_since: Option<Instant>,
    /// A socket of theirs has been attached at least once (a knock's guest that never connected
    /// has not: [`release_unconnected`]).
    ever_attached: bool,
    /// A player with no pad yet because the host gave them a user that is not seated yet (`POST
    /// /api/join/assign`; the helper's companion may be starting): they wait (`wait_profile`); the
    /// pad is made, seated, once it can be ([`seat_waiting`]). Without a given user a player gets
    /// a pad with nobody on it and picks on the TV (Quick Play, 13.1.12).
    awaits_seat: bool,
    /// The user they play as is signed out on the PS5 now (seen by `GET /api/join/profiles`):
    /// their input stops until it is signed in again, and their page says to wait.
    user_gone: bool,
    /// The PS5 user the host gave them (`POST /api/join/assign`): theirs while they stay (also
    /// away within the return window), free again once they leave or move to watching.
    assigned: Option<Assigned>,
    /// Quick Play (13.1.12): their place in the picking turns, wrong picks, take back.
    qp: quickplay::QuickPick,
    left: Option<(Instant, &'static str)>,
    /// The guest picked a user on the TV (✕ after PS on "Who's using this controller?"), their
    /// pad was seated in a profile, or the host said they are in.
    playing: bool,
    /// While picking: PS was pressed on this pad (the console asks who they are), so the next ✕
    /// picks a user and ends the picking.
    ps_pressed: bool,
    /// When their pad was last made with no profile (the console asks who they are).
    asked_at: Option<Instant>,
    /// When they last picked a user on the TV (their first ✕ that went through).
    picked_at: Option<Instant>,
    /// ✕ needs a move first ([`Party::saw_input`]): while they pick, and until this after the pick.
    cross_guard: bool,
    settle_until: Option<Instant>,
    /// A move (d-pad, left stick) since their last ✕; ✕ down in their last state; the ✕ press
    /// now down goes through.
    moved: bool,
    cross_down: bool,
    /// PS down in their last state: each new PS press after the pick is logged, with whether it
    /// was taken or sent on (a friend's "PS does nothing" report needs that line).
    ps_down: bool,
    /// When their last PS press reached the PS4 (Block PS & Create off): a stream that ends soon
    /// after most likely ended because the PS4 switched to their user.
    ps_sent_at: Option<Instant>,
    cross_open: bool,
    /// The PS-press and held-back-✕ lines, each at most one a second ([`LogGate`]): nothing
    /// limits how fast a guest's page sends pad states.
    ps_log: LogGate,
    cross_log: LogGate,
    /// For a bug report on "nothing moves on the TV": what of the guest's input reached this
    /// engine and what the console did with it ([`PadTrace`]).
    trace: PadTrace,
    /// The PS5 ended the host's stream while they picked a user on the TV: most likely they picked
    /// the host's own ([`Party::blame_pick`]). Their page says so from then on.
    took_host: bool,
    /// Seated in the profile the host chose ("Guests play as"): its id and name. The console
    /// does not ask, and PS and Create are blocked from the start.
    plays_as: Option<(u32, String)>,
    /// The host's choice their pad was last opened with (the link asks the helper for it on every
    /// reopen): a resume compares it with the choice now and seats the pad again when it changed.
    seat: Option<SeatProfile>,
    /// A profile was chosen for their player but not given to their pad (the console asks):
    /// why (`link::unseated`).
    seat_note: Option<&'static str>,
    /// On [`STREAM_SEAT`]: when their last state arrived, while one is held on the controller.
    seat_input_at: Option<Instant>,
    /// Leaving the stream's controller for a helper pad (the host's side needs it back).
    seat_move: SeatMove,
    /// On [`STREAM_SEAT`] because the host passed them the controller and keeps watching
    /// (`room_api::pass_seat`, #1076): where they were (0: watching, else their Player number).
    /// The host's "Take back" returns a viewer to watching. Only counts while [`Guest::on_seat`].
    passed_from: Option<u8>,
    /// The helper has the pad (closed while the host is away).
    slot_open: bool,
    joined_at: Instant,
    stats: Arc<Stats>,
    /// An internet guest's peer connection (their last one), None on the LAN.
    net: Option<Arc<crate::join_net::PeerInfo>>,
    /// What their app said about itself (their last hello).
    client: ClientInfo,
    /// Their app may not show this session's picture ([`ClientInfo::codec_warning`]).
    codec_warning: Option<&'static str>,
    /// How they came, their device tag, protocol (Play Rooms, crate::join_room).
    meta: Meta,
    /// Many controllers: the host let every player from this guest's PS5 in (`allow: "group"`), so
    /// another controller there gets in without asking (still within the room's size).
    group_ok: bool,
    /// A viewer (`stats.watch.on`): since when they watch (the newest is paused first, the oldest
    /// comes back first), why they are paused, and whether the host lets them talk (a viewer
    /// only listens otherwise).
    watch_since: Option<Instant>,
    pause: Option<Pause>,
    may_talk: bool,
    /// A viewer asked the host for a seat then ([`Party::seat_ask`]).
    seat_ask: Option<Instant>,
    /// The host said "not now" to that ask ([`Party::decline_seat_ask`]): it no longer shows.
    seat_ask_no: bool,
}

/// Who an ask or a guest is, for the room's rules (crate::join_room): how they came, their
/// device's tag (shown as "Sam · 4F2A") and its hash (blocks), their protocol and capabilities,
/// whether a password was checked, and what blocks and limits key on (never shown).
#[derive(Clone, Debug, Default)]
pub(crate) struct Meta {
    pub via: Option<crate::join_room::Via>,
    pub tag: Option<String>,
    pub proto: Option<u32>,
    pub caps: Vec<String>,
    pub password_ok: Option<bool>,
    pub rtt_hint: Option<u32>,
    pub who: crate::join_room::Who,
    /// Many controllers: the guest id of the first player from the same PS5 (the media holder).
    pub group: Option<u64>,
    /// A stranger though not from Rooms: another controller of a PS5 whose first player came from
    /// the public Rooms list, or a "friends" knock over the hub (nothing proves it).
    pub group_stranger: bool,
    /// The host's own device ("It's me"): this computer, or a PS5 whose PS5Upload Play is paired
    /// with this engine. Shown on the ask; only such an ask may be answered "It's me" (Player 1).
    pub own: bool,
    /// Seated on the stream's controller by "It's me": the host on another device of theirs keeps
    /// it while no host page drives it, whatever "A friend on the stream's controller" says.
    pub me: bool,
    /// The id of the friend pass they hold here (join_friends.rs): the one they came with (Play
    /// again) or the one they were given once let in. A remove or block takes it back.
    pub friend: Option<String>,
    /// They showed a valid friend pass in this hello (join_friends.rs): the only proof that they
    /// played here before, and what the host's ask shows with it ("Played with you before").
    /// Never set from a name, a device tag or a word in the hello.
    pub proof: Option<crate::join_friends::Proof>,
    /// No proof, and their name reads the same as a friend's of this console (that friend's
    /// name): the ask says "Not the Sam you played with".
    pub like_friend: Option<String>,
    /// Play Together was closed and opened for this ask (Play again): the host answers it,
    /// whatever "People you've played with get in without asking" says.
    pub opened_for_ask: bool,
    /// They asked to watch (`"role": "viewer"`), not to play: the same door, a viewer's place.
    /// What they are once in is the room's to say ([`Guest::viewer`]), never this.
    pub viewer: bool,
    /// They knocked with the room's current code (13.1.10, checked: [`lobby_code`]): the way in
    /// is open whatever the room's visibility (`join_room::Asker::code`).
    pub code: bool,
    /// "Play as me": the host on another device of theirs, in through their private owner link
    /// ([`OwnerLink`]) and nothing else. Set only by [`seat_owner`], never from anything the
    /// guest says. Their input goes to the stream's own controller merged with the host's page
    /// ([`crate::room_rp::push_owner_pad`]): no helper pad, no "Who's using this
    /// controller?", no seat moves.
    pub owner: bool,
    /// "Play from another device" (0.0.21, [`self_play`]): this owner came with a code or as a
    /// remembered device (never from anything the guest says), and which device (its id, once
    /// remembered).
    pub self_play: bool,
    pub self_device: Option<String>,
}

impl Meta {
    /// Asked to play, and may be let in to watch instead ("Let them watch"): their page or app
    /// knows viewers, and they are not another controller of a PS5 already in.
    fn can_watch(&self) -> bool {
        !self.viewer && self.group.is_none() && self.caps.iter().any(|c| c == "viewers")
    }
    fn via(&self) -> crate::join_room::Via {
        self.via.unwrap_or(crate::join_room::Via::Invite)
    }
    /// Came from the public Rooms list (or plays beside someone who did): never Player 1, never
    /// the host's profile, PS & Create blocked.
    fn stranger(&self) -> bool {
        self.via().stranger() || self.group_stranger
    }
    /// The proof for `console`'s room (a pass is for one console), as the views show it: null
    /// without one.
    fn proof_json(&self, console: &str) -> serde_json::Value {
        match &self.proof {
            Some(p) if p.console == host_key(console) => p.json(),
            _ => serde_json::Value::Null,
        }
    }
}

/// A guest on [`STREAM_SEAT`] giving it back to the host's side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SeatMove {
    #[default]
    No,
    /// The seat is let go; a helper pad is made once they are back (their socket is gone).
    Wanted,
    /// A helper pad is being made for them ([`move_off_seat`]).
    Running,
    /// A viewer the host gives a seat: their player number is held and its pad is being made
    /// (`room_api::to_seat`). They stay a viewer (nothing of theirs reaches the console) until
    /// it is theirs.
    Seating,
}

impl Guest {
    /// Can be asked "Ready?": connected now, and their page or app knows the ready check.
    pub(crate) fn can_answer_ready(&self) -> bool {
        self.conn.is_some() && self.meta.caps.iter().any(|c| c == "ready")
    }

    /// Their connection, as the host's panel and together_status show it: `path` ("lan",
    /// "tailscale", "internet") and `rtt_ms`. An internet guest's is its peer connection's (the
    /// pair ICE selected, with its numbers); a LAN guest's socket says only where it comes from
    /// (never the address itself).
    /// The guest's way ("lan", "tailscale", "internet") and tier word, and whose reading the tier
    /// is: "guest" (its app or page measured and said it), "engine" (from the round trip and
    /// whether it keeps up), or null before either knows (join_route.rs).
    fn route_tier(
        &self,
        now: Instant,
    ) -> (
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    ) {
        let (said_route, said_tier) = self.stats.said_route(now);
        let route = said_route
            .or_else(|| self.net.as_ref().and_then(|n| n.net_path()))
            .or_else(|| {
                self.ip.filter(|_| self.net.is_none()).map(|ip| {
                    match crate::join_net::rtc::reach_rank(ip) {
                        1 => "tailscale",
                        0 => "lan",
                        _ => "internet",
                    }
                })
            });
        if let Some(t) = said_tier {
            return (route, Some(t.word()), Some("guest"));
        }
        let rtt = self
            .net
            .as_ref()
            .and_then(|n| n.rtt_ms())
            .or(self.stats.rtt_now());
        let t = crate::join_route::engine_tier(
            rtt,
            self.stats.behind.load(Ordering::Relaxed),
            self.stats.quality(now),
        );
        (route, t.map(|t| t.word()), t.map(|_| "engine"))
    }

    fn link_json(&self) -> serde_json::Value {
        match &self.net {
            Some(n) => n.link_json(),
            None => serde_json::json!({
                "path": self.ip.map(|ip| match crate::join_net::rtc::reach_rank(ip) {
                    1 => "tailscale",
                    0 => "lan",
                    _ => "internet",
                }),
                "rtt_ms": self.stats.rtt_now(),
            }),
        }
    }

    /// Their pad was made (or made again) as `r` says: seated in the profile the host chose, so
    /// they play at once (PS and Create blocked from the first frame when the host blocks them,
    /// no picking window); or the console asks them who they are, as without a choice (with the
    /// reason when a choice could not be used).
    /// `seat` is the choice the pad was opened with (None: a reopen, which asks for the same one).
    fn pad_made(&mut self, r: &link::OpenResult, seat: Option<Option<SeatProfile>>) {
        if let Some(seat) = seat {
            self.seat = seat;
        }
        match r {
            link::OpenResult::Seated(user) => {
                // The name of the choice it was seated in: the choice now may be another one.
                let name = self
                    .seat
                    .as_ref()
                    .filter(|p| p.user == *user)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.plays_as = Some((*user, name));
                self.seat_note = None;
                self.playing = true;
                // Nothing to pick: ✕ is theirs from the first state.
                self.cross_guard = false;
                self.qp.made(Instant::now());
            }
            // The pad they had: signed in (or not yet) as it was.
            link::OpenResult::Kept => {}
            other => {
                self.plays_as = None;
                self.seat_note = match other {
                    link::OpenResult::Unseated(note) => Some(note),
                    _ => None,
                };
                self.playing = false;
                self.ps_pressed = false;
                self.asked_at = Some(Instant::now());
                // Nobody on it: their place in the picking turns (kept through an undo).
                self.qp.made(Instant::now());
                self.qp.queued_at.get_or_insert(Instant::now());
                if self.assigned.as_ref().is_some_and(|a| a.by != By::Host) {
                    // A user they had (picked, or a free guest) could not be given again.
                    self.assigned = None;
                }
                // A new pad: the console offers the user in front again, ✕ waits for a move.
                self.cross_guard = true;
                self.settle_until = None;
                self.moved = false;
                self.cross_open = false;
            }
        }
    }

    /// The pad keeps its profile (the same user), whose name may have changed since: the name
    /// shown is the choice's now.
    fn seat_renamed(&mut self, want: Option<SeatProfile>) {
        if let (Some((user, name)), Some(w)) = (self.plays_as.as_mut(), want.as_ref()) {
            if *user == w.user {
                name.clone_from(&w.name);
            }
        }
        if want.is_some() {
            self.seat = want;
        }
    }

    /// On the stream's controller, and keeping it.
    fn on_seat(&self) -> bool {
        self.active() && self.player == STREAM_SEAT && self.seat_move == SeatMove::No
    }
    /// Their role is viewer (also while the host is giving them a seat and its pad is not made).
    fn viewer(&self) -> bool {
        self.stats.watch.viewer()
    }
    /// Counts as a viewer (takes one of the viewers' places, no player's): not one who is being
    /// given a seat, whose player number is already held.
    fn watching(&self) -> bool {
        self.viewer() && self.seat_move != SeatMove::Seating
    }
    /// A viewer the host passed the controller to (#1076): in the host's own seat, so they take no
    /// player's place, and keep their viewer's place to go back to.
    fn passed_viewer(&self) -> bool {
        self.on_seat() && self.passed_from == Some(0)
    }
    /// Their ask for a seat still shows to the host: made while watching as they do now (a move
    /// to a seat or back to watching ends it), less than [`SEAT_ASK_SHOWN`] ago.
    fn asks_seat(&self, now: Instant) -> Option<Duration> {
        let at = self
            .seat_ask
            .filter(|_| self.watching() && !self.seat_ask_no)?;
        if self.watch_since.is_some_and(|w| at < w) {
            return None;
        }
        Some(now.saturating_duration_since(at)).filter(|d| *d < SEAT_ASK_SHOWN)
    }
    fn role(&self) -> &'static str {
        if self.viewer() {
            "viewer"
        } else if self.meta.owner {
            "owner"
        } else {
            "player"
        }
    }
    /// What a viewer is told and shown about themselves.
    fn viewer_json(&self) -> serde_json::Value {
        serde_json::json!({
            "paused": self.pause.is_some(),
            "why": self.pause.map(Pause::word),
            "talk": self.may_talk,
        })
    }
    fn state(&self) -> &'static str {
        if self.left.is_some() {
            "left"
        } else if self.conn.is_none() {
            "reconnecting"
        } else if self.viewer() {
            if self.pause.is_some() {
                "paused"
            } else {
                "watching"
            }
        } else if self.playing {
            "playing"
        } else {
            "picking_user"
        }
    }
    fn active(&self) -> bool {
        self.left.is_none()
    }
}

/// The host's answer to an ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Allow,
    /// Allow, and let every further player from that PS5 in without asking (many controllers).
    AllowGroup,
    /// "It's me": the host's own device, let in as Player 1 (the stream's controller) when free.
    Me,
    /// "Let them watch": someone who asked to play is let in as a viewer instead (no seat). Only
    /// for a page or app that knows viewers; someone who asked to watch gets it as a plain Allow.
    Watch,
    Deny,
    /// The host did not answer in time.
    NoAnswer,
    /// The host stopped playing while the guest waited.
    HostStopped,
    /// Play Together closed while the guest waited.
    Closed,
}

struct Ask {
    id: u64,
    name: String,
    /// The guest's app, for the host's prompt ("on a PS5").
    client: ClientInfo,
    answer: oneshot::Sender<Decision>,
    /// How they came, their tag, password result (Play Rooms).
    meta: Meta,
}

struct Invite {
    key: String,
    /// The short code (6 characters of [`CODE_ALPHABET`]) a guest may type instead of the link.
    code: String,
    until: Instant,
    /// Until when it keeps the host's session running with nobody in and no page of the host's:
    /// from when the host last asked for it, never moved on by itself.
    holds_until: Instant,
}

/// An invite as the host's page and the presence show it.
#[derive(Clone, Debug)]
pub(crate) struct InviteInfo {
    key: String,
    code: String,
    until: Instant,
}

/// Short codes use no look-alikes (no I, L, O, 0, 1).
pub(crate) const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// Characters in a short code.
pub(crate) const CODE_LEN: usize = 6;
/// Wrong short codes per address per minute before it must wait.
const WRONG_CODES_PER_MIN: usize = 5;

/// A new short code (uniform over the alphabet).
pub(crate) fn new_code() -> Option<String> {
    let n = CODE_ALPHABET.len();
    let limit = 256 - 256 % n; // bytes at or past this would favour the first letters
    let mut out = String::with_capacity(CODE_LEN);
    while out.len() < CODE_LEN {
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).ok()?;
        for x in b {
            if (x as usize) < limit && out.len() < CODE_LEN {
                out.push(CODE_ALPHABET[x as usize % n] as char);
            }
        }
    }
    Some(out)
}

/// A typed code as the invite keeps it: case, dashes and spaces do not matter.
pub(crate) fn normalize_code(c: &str) -> String {
    c.chars()
        .filter(|ch| !matches!(ch, '-' | ' ' | '\u{2010}'..='\u{2015}'))
        .flat_map(char::to_uppercase)
        .take(16)
        .collect()
}

/// `K7M2QX` as people read it: `K7M-2QX`.
pub(crate) fn code_display(c: &str) -> String {
    if c.len() == CODE_LEN {
        format!("{}-{}", &c[..3], &c[3..])
    } else {
        c.to_string()
    }
}

/// Something to do once the lock is let go.
pub(crate) enum Effect {
    Say(mpsc::Sender<Out>, Out),
    Link(link::Cmd),
    Log(String),
    /// The guest (by id) on [`STREAM_SEAT`]'s controller state (None: let go). Dropped unless
    /// they are the one who has it, so a kicked guest's late input never lands.
    SeatPad(u64, Option<ControllerState>),
    /// Which guest has the stream's controller (None: none), so the host's page is kept off it.
    Seat(Option<u64>),
    /// "Play as me": the owner guest (by id)'s state on the stream's controller, merged with the
    /// host's page (None: let go). Dropped unless they are the owner the session knows.
    OwnerPad(u64, Option<ControllerState>),
    /// "Play as me": which guest is the host on another device (None: none).
    Owner(Option<u64>),
    /// Move this guest off the stream's controller onto a helper pad ([`move_off_seat`]).
    MoveOff(u64),
    /// A guest's role in the room's chat and voice changed (crate::join_comms::set_role): `(id,
    /// viewer, may talk, player)`.
    Role(u64, bool, bool, Option<u8>),
    /// Make this guest's pad again (after a close already sent): seated in this user, or with
    /// nobody on it so the TV's picker shows ([`quickplay::remake_pad`]).
    Remake(u64, Option<SeatProfile>),
    /// Drive the TV's picker for this guest (`PS4UPLOAD_QUICKPLAY_AUTO`, [`quickplay::run_script`]).
    AutoPick(u64),
    /// Someone who played left: remembered in Recent players (join_history.rs).
    Played {
        name: String,
        tag: Option<String>,
        came: &'static str,
        played_s: u64,
        /// Their friend pass's id and the game the room showed (join_friends.rs `played`).
        friend: Option<String>,
        game: Option<String>,
    },
}

/// Play Together for one console.
pub(crate) struct Party {
    console: String,
    /// The host's Remote Play session it belongs to.
    session: u64,
    /// Since when the host's session is gone.
    host_gone: Option<Instant>,
    host_name: String,
    invite: Option<Invite>,
    /// The room's code (13.1.10): one for as long as the room is open, whatever the invite's
    /// 30 minutes ([`INVITE_TTL`]) do. A lapsed invite made again keeps it; only New link
    /// (`renew`) or closing the room changes it. Its fingerprint is on the room's card (`ck`),
    /// and a knock on a room found by it is checked against it ([`lobby_code`]).
    room_code: Option<String>,
    pending: Vec<Ask>,
    guests: Vec<Guest>,
    settings: Settings,
    /// Where guests reach this engine, as the host's last request said.
    pub(crate) reach: Reach,
    /// The internet invite's room on the hub (closed when this goes).
    internet: Option<crate::join_net::hub::Room>,
    /// The helper's companion for "Guests play as" (`vpad::Companion`): its state when last kept up
    /// (None: no profile chosen, or not asked yet), and when.
    companion: Option<String>,
    companion_at: Option<Instant>,
    /// The console's user in front (the one the host's stream plays as): its name, for a picking
    /// guest's "don't pick <name>" hint (None: not known), and when it was last looked up.
    front_user: Option<String>,
    front_at: Option<Instant>,
    /// The Play Room's run-time state (lock, blocks, mutes, listing; crate::join_room).
    pub(crate) room: crate::join_room::RoomRun,
    /// Why and when the host's stream ended while the room was open (13.1.13): the host's
    /// "Restart with the same settings" card; cleared when the host plays again.
    pub(crate) ended: Option<StreamEnd>,
    /// Quick Play's picking turns (13.1.12): one player picks on the TV at a time, the rest wait
    /// with a quiet pad ([`quickplay`]); and when a player last picked the host's own user.
    pub(crate) picks: quickplay::Turns,
    /// "It's me": the stream's controller is still free for the host's own device (no host page
    /// drives it), as the watch last saw it.
    owner_seat_kept: bool,
    /// Names held by asks on their way in (by ask id): taken from the moment the name was
    /// checked until the guest is seated or the ask ends, so two asks can't both take one name
    /// ([`NameClaim`]).
    claims: Vec<(u64, String)>,
    /// Pausing viewers before players suffer.
    viewers: ViewerGuard,
    /// "Play as me": the host's private link for their own devices (one at a time).
    owner_link: Option<OwnerLink>,
    /// "Play from another device" with no Play Room open ([`self_play`]): held for the host's
    /// own other device only. Never listed, no invite, no room settings, not shown as a room;
    /// gone when that device is. Opening a Play Room makes it an ordinary one (the device stays).
    private: bool,
    /// Opened by a friend's ask to play again, and the host has let nobody in yet: until then
    /// everyone asks, whatever the approvals say (a second ask would else walk into the room the
    /// first one opened).
    for_ask: bool,
}

/// "Play as me" (0.0.21): a private link the host makes for themselves. Whoever opens it plays
/// as the host (the stream's own controller, the signed-in user), with no ask. Its key is
/// random like an invite's and travels only in the link's `#` part; it is never an invite key,
/// a code, a lobby knock or anything a guest can name. The first device that opens it has it:
/// another device with the same link is refused ("key"). It lasts until the host ends it, makes
/// a new one, or the room closes.
#[derive(Clone, Debug)]
pub(crate) struct OwnerLink {
    key: String,
    made: Instant,
    /// SHA-256 of the device tag of the device that opened it first (None: not opened yet).
    device: Option<String>,
}

/// Why a hello with a "Play as me" key does not get in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OwnerRefusal {
    /// No such link (never made, ended, replaced).
    Key,
    /// Another device already has it.
    OtherDevice,
    /// The opening page sent no device tag (it must have one to hold the link).
    NoDevice,
}

impl OwnerRefusal {
    fn word(self) -> &'static str {
        match self {
            OwnerRefusal::Key => "no such link",
            OwnerRefusal::OtherDevice => "another device has it",
            OwnerRefusal::NoDevice => "the page sent no device tag",
        }
    }
}

impl Party {
    /// The guest playing as the host through their "Play as me" link, if one is in.
    fn owner_id(&self) -> Option<u64> {
        self.guests
            .iter()
            .find(|g| g.active() && g.meta.owner)
            .map(|g| g.id)
    }

    /// `key` is this room's "Play as me" link (in constant time).
    fn owner_key_is(&self, key: &str) -> bool {
        self.owner_link
            .as_ref()
            .is_some_and(|l| same_key(&l.key, key))
    }

    /// A new "Play as me" link, made by the host (the host API only): the old link stops
    /// working and whoever plays on it is out. Its key, and what to do once the lock is let go.
    /// None: no randomness.
    pub(crate) fn make_owner_link(&mut self, now: Instant) -> Option<(String, Vec<Effect>)> {
        let key = random_key()?;
        let fx = self.end_owner_link(now);
        self.owner_link = Some(OwnerLink {
            key: key.clone(),
            made: now,
            device: None,
        });
        Some((key, fx))
    }

    /// The host ends their "Play as me" link: it stops working, and the device on it is out
    /// (told `ended`, what it held let go). Nothing else changes: the host's stream, the room and
    /// the other guests stay.
    pub(crate) fn end_owner_link(&mut self, now: Instant) -> Vec<Effect> {
        self.owner_link = None;
        let ids: Vec<u64> = self
            .guests
            .iter()
            .filter(|g| g.active() && g.meta.owner)
            .map(|g| g.id)
            .collect();
        let mut fx = Vec::new();
        for id in ids {
            fx.extend(self.leave(id, "ended", now));
        }
        fx
    }

    /// A hello with `key` from `device` (its tag's SHA-256): the link is this room's, and the
    /// device is the one that has it (the first to open it gets it).
    fn owner_claim(&mut self, key: &str, device: Option<&str>) -> Result<(), OwnerRefusal> {
        let link = self
            .owner_link
            .as_mut()
            .filter(|l| same_key(&l.key, key))
            .ok_or(OwnerRefusal::Key)?;
        let device = device.ok_or(OwnerRefusal::NoDevice)?;
        match &link.device {
            Some(d) if d != device => Err(OwnerRefusal::OtherDevice),
            Some(_) => Ok(()),
            None => {
                link.device = Some(device.to_string());
                Ok(())
            }
        }
    }

    /// Seats the host's own device as the owner (no ask: the host made the link for
    /// themselves). An earlier owner place (a reload without its token, the same device) goes
    /// first. No player number (0): no helper pad, no slot, never counted as a player.
    fn admit_owner(&mut self, name: &str, meta: Meta, now: Instant) -> Option<(u64, Vec<Effect>)> {
        // "Play from another device": the one before is told another device plays now.
        let why = if meta.self_play { "taken" } else { "left" };
        let mut fx = Vec::new();
        let old: Vec<u64> = self
            .guests
            .iter()
            .filter(|g| g.active() && g.meta.owner)
            .map(|g| g.id)
            .collect();
        for o in old {
            fx.extend(self.leave(o, why, now));
            // The other controllers beside it go with it.
            let beside: Vec<u64> = self
                .guests
                .iter()
                .filter(|g| g.active() && g.meta.group == Some(o))
                .map(|g| g.id)
                .collect();
            for g in beside {
                fx.extend(self.leave(g, why, now));
            }
        }
        let id = self.admit(name, 0, now)?.id;
        let g = self.guest_mut(id)?;
        g.meta = meta;
        g.meta.owner = true;
        g.meta.viewer = false;
        // The stream's user is already signed in: nothing to pick, no ✕ held back.
        g.playing = true;
        g.cross_guard = false;
        g.joined_at = now;
        fx.push(Effect::Owner(Some(id)));
        Some((id, fx))
    }

    /// "Play as me": socket `gen` of guest `id` sent a pad state. True when they are the owner
    /// and it goes to the stream's controller ([`Effect::OwnerPad`]); false: not the owner (or
    /// not this socket any more), and the caller goes the usual way, where an owner's input
    /// finds nowhere to go ([`Party::input_to`]).
    fn owner_input(&mut self, id: u64, gen: u64, now: Instant) -> bool {
        if !self.is_current(id, gen) {
            return false;
        }
        match self
            .guest_mut(id)
            .filter(|g| g.active() && g.meta.owner && !g.viewer())
        {
            Some(g) => {
                g.seat_input_at = Some(now);
                true
            }
            None => false,
        }
    }

    /// The "Play as me" link as the host's views show it (null: none): the link to open on
    /// the host's own device (the internet one when there is one, else the home network's),
    /// whether a device has opened it, and who plays on it now.
    fn owner_link_json(&self, now: Instant) -> serde_json::Value {
        let Some(l) = &self.owner_link else {
            return serde_json::Value::Null;
        };
        let tail = format!("&me=1&n={}", crate::join_net::pct(&self.host_name));
        let all = bases(&self.console, &self.reach);
        let fp = crate::join_net::fingerprint()
            .map(|f| format!("&fp={f}"))
            .unwrap_or_default();
        let lan = all.first().map(|b| {
            format!(
                "{b}{}/join#i={}{fp}{tail}",
                crate::room_env::base_path(),
                l.key
            )
        });
        let net = self
            .internet
            .as_ref()
            .filter(|r| !r.offline() && !r.ended())
            .and_then(|r| {
                let page = |b: &String| format!("{b}{}/join", crate::room_env::base_path());
                r.json(&l.key, all.first().map(page).as_deref(), None)["url"]
                    .as_str()
                    .map(|u| format!("{u}{tail}"))
            });
        let guest = self
            .guests
            .iter()
            .find(|g| g.active() && g.meta.owner)
            .map(|g| {
                serde_json::json!({
                    "id": g.id,
                    "name": g.name,
                    "connected": g.conn.is_some(),
                    "since_s": now.saturating_duration_since(g.joined_at).as_secs(),
                })
            });
        serde_json::json!({
            "url": net.clone().or_else(|| lan.clone()),
            "works": if net.is_some() { "anywhere" } else { "wifi" },
            "lan_url": lan,
            "made_s": now.saturating_duration_since(l.made).as_secs(),
            // A device has it: the link works on that device only from now on.
            "opened": l.device.is_some(),
            "guest": guest,
        })
    }
}

/// How guests reach this engine.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reach {
    /// The port guests use at this engine's own addresses.
    pub port: u16,
    /// Scheme, name and port the host's browser used, when it is not this computer's loopback (the
    /// web UI of an engine on a NAS or behind a proxy): guests can likely use it too.
    pub web_base: Option<String>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

impl Party {
    pub(crate) fn new(console: &str, session: u64, host_name: String, settings: Settings) -> Self {
        Self::new_with(console, session, host_name, settings, false)
    }

    /// A private room for the host's own other device ([`self_play`]): it takes no room code.
    pub(crate) fn new_private(
        console: &str,
        session: u64,
        host_name: String,
        settings: Settings,
    ) -> Self {
        Self::new_with(console, session, host_name, settings, true)
    }

    /// Held for "Play from another device" only, not a Play Room.
    pub(crate) fn is_private(&self) -> bool {
        self.private
    }

    /// The host's other device ("Play from another device") is in.
    fn self_device_in(&self) -> bool {
        self.guests
            .iter()
            .any(|g| g.active() && g.meta.owner && g.meta.self_play)
    }

    /// It is in and connected: one whose page closed keeps its place for [`RESUME_WINDOW`], but
    /// the time until Play ends already runs.
    fn self_device_connected(&self) -> bool {
        self.guests
            .iter()
            .any(|g| g.active() && g.conn.is_some() && g.meta.owner && g.meta.self_play)
    }

    /// The host closes their Play Room while their other device plays: everyone else goes, the
    /// invite and the internet room with them, and what is left is private again.
    fn close_to_private(&mut self, now: Instant) -> Vec<Effect> {
        let mut fx = Vec::new();
        let others: Vec<u64> = self
            .guests
            .iter()
            .filter(|g| !(g.meta.owner && g.meta.self_play))
            .map(|g| g.id)
            .collect();
        for id in others {
            fx.extend(self.leave(id, "closed", now));
        }
        for a in self.pending.drain(..) {
            let _ = a.answer.send(Decision::Closed);
        }
        self.invite = None;
        self.owner_link = None;
        self.internet = None;
        self.room_code = None;
        self.private = true;
        fx
    }

    fn new_with(
        console: &str,
        session: u64,
        host_name: String,
        settings: Settings,
        private: bool,
    ) -> Self {
        Party {
            console: console.to_string(),
            session,
            host_gone: None,
            host_name,
            invite: None,
            room_code: if private {
                None
            } else {
                take_end_code(console, Instant::now())
            },
            pending: Vec::new(),
            guests: Vec::new(),
            settings,
            reach: Reach::default(),
            internet: None,
            companion: None,
            companion_at: None,
            front_user: None,
            front_at: None,
            room: crate::join_room::RoomRun::new(Instant::now()),
            ended: None,
            picks: quickplay::Turns::default(),
            owner_seat_kept: false,
            claims: Vec::new(),
            viewers: ViewerGuard::default(),
            owner_link: None,
            private,
            for_ask: false,
        }
    }

    /// The invite (a new one when there is none, it expired, or `renew`).
    fn invite(&mut self, renew: bool, now: Instant) -> Option<InviteInfo> {
        if renew || self.invite.as_ref().is_none_or(|i| i.until <= now) {
            if let Some(old) = &self.invite {
                self.room.remember_invite(&old.key, &old.code, now);
            }
            // The room's code stays while the room is open: a link that lapsed gets a new key
            // (and its 30 minutes), the code people already shared still works.
            let code = match (&self.room_code, renew) {
                (Some(c), false) => c.clone(),
                _ => new_code()?,
            };
            self.invite = Some(Invite {
                key: random_key()?,
                code: code.clone(),
                until: now + INVITE_TTL,
                holds_until: now + INVITE_TTL,
            });
            self.room_code = Some(code);
        }
        if let Some(i) = &mut self.invite {
            i.holds_until = now + INVITE_TTL;
        }
        self.current_invite(now)
    }

    fn current_invite(&self, now: Instant) -> Option<InviteInfo> {
        self.invite
            .as_ref()
            .filter(|i| i.until > now)
            .map(|i| InviteInfo {
                key: i.key.clone(),
                code: i.code.clone(),
                until: i.until,
            })
    }

    /// The internet half of the invite `inv` (None without a room or an invite).
    fn internet_json(&self, inv: Option<&InviteInfo>) -> Option<serde_json::Value> {
        let inv = inv?;
        let room = self.internet.as_ref()?;
        // The home network's page, the link's hint for a guest who cannot reach the hub (and where
        // an app guest signals without it), and the same page on Tailscale (the Tailscale app's
        // address, when this computer has one).
        let all = bases(&self.console, &self.reach);
        let page = |b: &String| format!("{b}{}/join", crate::room_env::base_path());
        let lan = all.first().map(page);
        let ts = crate::pad_link::tailscale_ip()
            .map(|ip| crate::pad_link::ip_base(ip, self.reach.port))
            .filter(|b| all.contains(b))
            .map(|b| page(&b));
        Some(room.json(&inv.key, lan.as_deref(), ts.as_deref()))
    }

    fn key_ok(&self, key: &str, now: Instant) -> bool {
        self.invite
            .as_ref()
            .is_some_and(|i| i.until > now && same_key(&i.key, key))
    }

    /// The room's code (the invite's short code; kept while the room is open, see
    /// [`Party::room_code`]): what its card's `ck` is made from and a knock by code is checked
    /// against. None before the room's first invite.
    pub(crate) fn invite_code(&self) -> Option<String> {
        self.room_code.clone()
    }

    /// `code` (already normalized) is the invite's short code.
    fn code_ok(&self, code: &str, now: Instant) -> bool {
        self.invite
            .as_ref()
            .is_some_and(|i| i.until > now && same_key(&i.code, code))
    }

    /// Players in (the guests with a seat). Viewers are counted on their own
    /// ([`Self::viewers_in`]): neither takes the other's places.
    fn guests_in(&self) -> usize {
        self.guests
            .iter()
            .filter(|g| g.active() && !g.watching() && !g.passed_viewer() && !g.meta.owner)
            .count()
    }

    /// Viewers in (a viewer the host passed the controller to keeps their place: #1076).
    fn viewers_in(&self) -> usize {
        self.guests
            .iter()
            .filter(|g| g.active() && (g.watching() || g.passed_viewer()))
            .count()
    }

    /// Viewers this room takes (0: none).
    fn viewers_max(&self) -> u8 {
        self.settings.room.viewers_max()
    }

    /// Everyone who comes in watches ("Just watch"). Never a room opened to answer one ask: that
    /// friend asked to play, and the host said yes to it.
    pub(crate) fn watch_only(&self) -> bool {
        self.settings.room.watch_only && !self.for_ask
    }

    /// A new viewer: a guest with no player number and no pad, whose socket's input never
    /// reaches the console ([`Self::input_to`], [`play`]).
    fn admit_viewer(&mut self, name: &str, now: Instant) -> Option<&mut Guest> {
        let id = self.admit(name, 0, now)?.id;
        let g = self.guest_mut(id)?;
        g.stats.watch.on.store(true, Ordering::Relaxed);
        g.stats.watch.paused.store(false, Ordering::Relaxed);
        g.watch_since = Some(now);
        g.cross_guard = false;
        // Nothing to pick on the TV: they watch from the start.
        g.playing = true;
        Some(g)
    }

    /// A player the host may move to watching: their page or app knows viewers, and they are not
    /// one of several controllers of one PS5 ([`room_api::to_viewer`]'s `old_client`, `group`).
    fn may_watch(&self, g: &Guest) -> bool {
        !g.viewer() && self.group_of(g).is_none() && g.meta.caps.iter().any(|c| c == "viewers")
    }

    /// A viewer asks the host for a seat: what they are answered (`{"seat_ask": …}`'s value).
    /// It changes no role and takes no seat: the host sees it on their row and moves them, or
    /// does not. Refused when no player's seat is free, and held to one per [`SEAT_ASK_GAP`].
    fn seat_ask(&mut self, id: u64, now: Instant) -> serde_json::Value {
        let no = |why: &str| serde_json::json!({"ok": false, "why": why});
        let free = self.guests_in() < usize::from(self.player_cap());
        let console = self.console.clone();
        let Some(g) = self.guest_mut(id).filter(|g| g.active() && g.watching()) else {
            return no("player");
        };
        if !g.meta.caps.iter().any(|c| c == "viewers") {
            return no("old_client");
        }
        if let Some(left) = g
            .seat_ask
            .and_then(|t| SEAT_ASK_GAP.checked_sub(now.saturating_duration_since(t)))
            .filter(|l| !l.is_zero())
        {
            let mut v = no("slow_down");
            v["retry_s"] = left.as_secs().max(1).into();
            return v;
        }
        if !free {
            return no("full");
        }
        g.seat_ask = Some(now);
        g.seat_ask_no = false;
        crate::log_at!(
            Info,
            "together",
            "join: viewer {id} on {console} asks for a seat"
        );
        serde_json::json!({"ok": true, "shown_s": SEAT_ASK_SHOWN.as_secs()})
    }

    /// The host says "not now" to viewer `id`'s ask for a seat: it stops showing, and the viewer
    /// is told `{"seat_ask": {"ok": false, "why": "not_now", "retry_s": n}}` (when they may ask
    /// again: the ask's own [`SEAT_ASK_GAP`] still holds). Err("no_ask") when no ask of theirs
    /// shows now.
    pub(crate) fn decline_seat_ask(
        &mut self,
        id: u64,
        now: Instant,
    ) -> Result<Vec<Effect>, &'static str> {
        let console = self.console.clone();
        let g = self
            .guest_mut(id)
            .filter(|g| g.active() && g.asks_seat(now).is_some())
            .ok_or("no_ask")?;
        g.seat_ask_no = true;
        let left = g
            .seat_ask
            .and_then(|t| SEAT_ASK_GAP.checked_sub(now.saturating_duration_since(t)))
            .map_or(0, |l| l.as_secs());
        let mut fx = vec![Effect::Log(format!(
            "join: the host said not now to viewer {id}'s ask for a seat on {console}"
        ))];
        if let Some(c) = &g.conn {
            fx.push(Effect::Say(
                c.tx.clone(),
                Out::Text(serde_json::json!({"seat_ask": {"ok": false, "why": "not_now", "retry_s": left}})),
            ));
        }
        Ok(fx)
    }

    /// Pauses a viewer (`Some(why)`) or lets them watch again (None): the stream stops feeding
    /// them at once ([`crate::room_rp::WatchOnly`]) and they are told.
    fn set_pause(&mut self, id: u64, pause: Option<Pause>) -> Vec<Effect> {
        let console = self.console.clone();
        let Some(g) = self.guest_mut(id).filter(|g| g.active() && g.viewer()) else {
            return Vec::new();
        };
        if g.pause == pause {
            return Vec::new();
        }
        g.pause = pause;
        g.stats
            .watch
            .paused
            .store(pause.is_some(), Ordering::Relaxed);
        let mut fx = vec![Effect::Log(match pause {
            Some(why) => format!(
                "join: viewer {id} on {console} paused ({})",
                match why {
                    Pause::Players => "a player's link shows trouble",
                    Pause::Host => "the host",
                }
            ),
            None => format!("join: viewer {id} on {console} watches again"),
        })];
        if let Some(c) = &g.conn {
            fx.push(Effect::Say(
                c.tx.clone(),
                Out::Text(serde_json::json!({"viewer": g.viewer_json()})),
            ));
        }
        fx
    }

    /// A connected player's link shows trouble now.
    fn players_in_trouble(&self, now: Instant) -> bool {
        self.guests
            .iter()
            .any(|g| g.active() && !g.viewer() && g.conn.is_some() && g.stats.trouble(now))
    }

    /// Viewers pause before players suffer (the rule: [`TROUBLE_RTT_MS`]'s comment).
    fn tick_viewers(&mut self, now: Instant) -> Vec<Effect> {
        let since = |t: Option<Instant>| t.map(|t| now.saturating_duration_since(t));
        let watching: Vec<(u64, Instant, Option<Pause>)> = self
            .guests
            .iter()
            .filter(|g| g.active() && g.viewer())
            .map(|g| (g.id, g.watch_since.unwrap_or(g.joined_at), g.pause))
            .collect();
        if watching.is_empty() {
            self.viewers = ViewerGuard::default();
            return Vec::new();
        }
        let trouble = self.players_in_trouble(now);
        let v = &mut self.viewers;
        if trouble {
            v.fine_since = None;
            let t0 = *v.trouble_since.get_or_insert(now);
            let long_enough = now.saturating_duration_since(t0) >= VIEWER_PAUSE_AFTER;
            let stepped = since(v.last_pause).is_none_or(|d| d >= VIEWER_PAUSE_STEP);
            // The newest viewer still watching goes first.
            let next = watching
                .iter()
                .filter(|(_, _, p)| p.is_none())
                .max_by_key(|(id, at, _)| (*at, *id))
                .map(|(id, ..)| *id);
            if let (true, true, Some(id)) = (long_enough, stepped, next) {
                v.last_pause = Some(now);
                // A resume that did not hold: the next one waits longer.
                if since(v.last_resume).is_some_and(|d| d < VIEWER_PROBATION) {
                    v.resume_wait = (v.resume_wait * 2).min(VIEWER_RESUME_MAX);
                }
                return self.set_pause(id, Some(Pause::Players));
            }
            return Vec::new();
        }
        v.trouble_since = None;
        let fine = now.saturating_duration_since(*v.fine_since.get_or_insert(now));
        // The oldest viewer the room paused comes back first.
        let next = watching
            .iter()
            .filter(|(_, _, p)| *p == Some(Pause::Players))
            .min_by_key(|(id, at, _)| (*at, *id))
            .map(|(id, ..)| *id);
        match next {
            Some(id) => {
                let waited = fine >= v.resume_wait;
                let stepped = since(v.last_resume).is_none_or(|d| d >= v.resume_wait);
                if waited && stepped {
                    v.last_resume = Some(now);
                    return self.set_pause(id, None);
                }
            }
            None if fine >= VIEWER_CALM => v.resume_wait = VIEWER_RESUME_AFTER,
            None => {}
        }
        Vec::new()
    }

    /// A free helper pad's player number: none on a PS4 (no guest controllers, vpad.rs).
    /// A player number with a pad of its own (2-4), when the helper has guest controllers.
    fn free_player(&self, tried: &[u8]) -> Option<u8> {
        if !vpad::has_pads(&self.console) {
            return None; // only the session's controller on this PS4
        }
        let last = (vpad::FIRST_SLOT + self.player_cap() - 1).min(vpad::LAST_SLOT);
        (vpad::FIRST_SLOT..=last).find(|p| {
            !tried.contains(p) && !self.guests.iter().any(|g| g.active() && g.player == *p)
        })
    }

    /// The most players at once: the room's size, held to what the PS4 can give (one controller,
    /// or three more with the helper's guest controllers).
    pub(crate) fn player_cap(&self) -> u8 {
        self.settings
            .max_players
            .clamp(1, vpad::guest_cap(&self.console))
    }

    /// The next guest's player number: the stream's controller when the host allows it
    /// ([`Settings::stream_seat`]) and `seat_free` says nobody on the host's side uses it, else a
    /// helper pad. Never more guests than the host allows.
    fn next_player(&self, tried: &[u8], seat_free: bool) -> Option<u8> {
        if self.guests_in() >= usize::from(self.player_cap()) {
            return None;
        }
        if seat_free
            && self.settings.stream_seat
            && !self
                .guests
                .iter()
                .any(|g| g.active() && g.player == STREAM_SEAT)
        {
            return Some(STREAM_SEAT);
        }
        self.free_player(tried)
    }

    /// The users given to the players here now, by their numbers now.
    fn seats(&self) -> Vec<SeatProfile> {
        let mut v: Vec<SeatProfile> = self
            .guests
            .iter()
            .filter(|g| g.active() && (vpad::FIRST_SLOT..=vpad::LAST_SLOT).contains(&g.player))
            .filter_map(|g| g.assigned.as_ref().map(|a| a.seat(g.player)))
            .collect();
        v.sort_by_key(|s| s.player);
        v
    }

    fn taken_users(&self, id: u64) -> Vec<u32> {
        self.guests
            .iter()
            .filter(|g| g.active() && g.id != id)
            .filter_map(|g| g.assigned.as_ref().map(|a| a.user))
            .collect()
    }

    fn guest_mut(&mut self, id: u64) -> Option<&mut Guest> {
        self.guests.iter_mut().find(|g| g.id == id)
    }

    /// The guest holding `token` (still in), compared in constant time.
    fn by_token(&self, token: &str) -> Option<u64> {
        let mut found = None;
        for g in &self.guests {
            if same_key(&g.token, token) && g.active() {
                found = Some(g.id);
            }
        }
        found
    }

    /// Many controllers: the group of the player (still in) holding `token`, as the console and
    /// the group's first player's id (that player's own id when they are the first).
    fn group_by_token(&self, token: &str) -> Option<(String, u64)> {
        let id = self.by_token(token)?;
        let g = self.guests.iter().find(|g| g.id == id)?;
        // A viewer's token names no player to play beside: "another controller of a PS5 already
        // in" is not a way from watching to a seat (nor past the password the Rooms door asks).
        if g.viewer() {
            return None;
        }
        Some((self.console.clone(), g.meta.group.unwrap_or(id)))
    }

    /// Whether someone may come in here at all: into a Play Room as its rules say; into the host's
    /// private session only as another controller beside the host's own device in it. `group` is
    /// that device's id, found by its token ([`Self::group_by_token`]), never by a name.
    fn admits(&self, group: Option<u64>) -> bool {
        !self.private
            || group.is_some_and(|lead| {
                self.guests
                    .iter()
                    .any(|g| g.id == lead && g.active() && g.meta.owner && g.meta.self_play)
            })
    }

    /// Many controllers: a further controller of group `lead`'s PS5 asks. Whether the host let
    /// every player from that PS5 in, and whether it came as a stranger: from the first player,
    /// or (once they left with `release`) from another player of that PS5 still in. None: nobody
    /// from it plays any more.
    fn group_answer(&self, lead: u64) -> Option<(bool, bool)> {
        if let Some(g) = self.guests.iter().find(|g| g.id == lead && g.active()) {
            // (In the host's private session the first device is the host's own: nobody to ask.)
            return Some((g.group_ok || self.private, g.meta.stranger()));
        }
        let mut members = self
            .guests
            .iter()
            .filter(|g| g.active() && g.meta.group == Some(lead));
        let first = members.next()?;
        let ok = first.group_ok || members.any(|g| g.group_ok);
        Some((ok, first.meta.stranger()))
    }

    /// The host let every player from group `lead`'s PS5 in: kept on each of them still in, so
    /// it outlives the first player's `release`.
    fn allow_group(&mut self, lead: u64) {
        for g in self.guests.iter_mut() {
            if g.active() && (g.id == lead || g.meta.group == Some(lead)) {
                g.group_ok = true;
            }
        }
    }

    /// A new guest takes Player `player` (its pad not made yet).
    fn admit(&mut self, name: &str, player: u8, now: Instant) -> Option<&Guest> {
        let token = random_key()?;
        let pad_token = random_key()?;
        self.guests.retain(|g| g.active() || g.player != player);
        self.guests.push(Guest {
            id: next_id(),
            name: name.to_string(),
            player,
            token,
            pad_token,
            conn: None,
            ip: None,
            away_since: Some(now),
            ever_attached: false,
            awaits_seat: false,
            user_gone: false,
            assigned: None,
            qp: quickplay::QuickPick::default(),
            left: None,
            playing: false,
            ps_pressed: false,
            asked_at: None,
            picked_at: None,
            cross_guard: player != STREAM_SEAT,
            settle_until: None,
            moved: false,
            cross_down: false,
            ps_down: false,
            ps_sent_at: None,
            cross_open: false,
            ps_log: LogGate::default(),
            cross_log: LogGate::default(),
            trace: PadTrace::default(),
            took_host: false,
            plays_as: None,
            seat: None,
            seat_note: None,
            seat_input_at: None,
            seat_move: SeatMove::No,
            passed_from: None,
            slot_open: false,
            joined_at: now,
            stats: Arc::default(),
            net: None,
            client: ClientInfo::default(),
            codec_warning: None,
            meta: Meta::default(),
            group_ok: false,
            watch_since: None,
            pause: None,
            may_talk: false,
            seat_ask: None,
            seat_ask_no: false,
        });
        self.guests.last()
    }

    /// The guest's socket `conn` is theirs now: an older socket is told it was replaced.
    fn attach(&mut self, id: u64, gen: u64, tx: mpsc::Sender<Out>) -> Vec<Effect> {
        let mut fx = Vec::new();
        // Only one still in: a guest removed between being let in (or resuming) and this socket
        // starting gets no socket, so no picture, sound or talk reaches them.
        if let Some(g) = self.guest_mut(id).filter(|g| g.active()) {
            if let Some(old) = g.conn.replace(Conn { gen, tx }) {
                fx.push(Effect::Say(old.tx, Out::Bye("replaced")));
            }
            g.away_since = None;
            g.ever_attached = true;
        }
        fx
    }

    /// The guest's socket `gen` closed: their pad goes neutral, their player waits for them.
    fn detach(&mut self, id: u64, gen: u64, now: Instant) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(g) = self.guest_mut(id) {
            if g.conn.as_ref().is_some_and(|c| c.gen == gen) {
                g.conn = None;
                g.away_since = Some(now);
                if g.slot_open {
                    fx.push(Effect::Link(link::Cmd::Neutral {
                        slot: g.player,
                        token: g.pad_token.clone(),
                    }));
                }
                if g.meta.owner {
                    // Dropped (a car out of signal, a page that crashed): nothing they held
                    // stays pressed on the PS4. Their place waits for them as any guest's does.
                    g.seat_input_at = None;
                    fx.push(Effect::OwnerPad(g.id, None));
                } else if g.player == STREAM_SEAT {
                    g.seat_input_at = None;
                    fx.push(Effect::SeatPad(g.id, None));
                }
            }
        }
        fx
    }

    /// Many controllers: a player from guest `id`'s PS5 (their group) still plays.
    fn group_playing(&self, id: u64) -> bool {
        self.guests
            .iter()
            .any(|g| g.active() && g.meta.group == Some(id))
    }

    /// Many controllers: after the first player `lead` left (`release`), the player of that PS5
    /// still in whom its socket's chat and voice speak as (the lowest player number): id, name,
    /// player. None when nobody from it plays.
    fn group_heir(&self, lead: u64) -> Option<(u64, String, u8)> {
        self.guests
            .iter()
            .filter(|g| g.active() && g.meta.group == Some(lead))
            .min_by_key(|g| g.player)
            .map(|g| (g.id, g.name.clone(), g.player))
    }

    /// The group a guest is shown in (many controllers): the first player's id, for them and for
    /// every other player from their PS5; None when they play alone.
    fn group_of(&self, g: &Guest) -> Option<u64> {
        g.meta
            .group
            .or_else(|| self.group_playing(g.id).then_some(g.id))
    }

    /// The names from a PS5 asking to add a player (many controllers): those of its group already
    /// in, then the one asking. Empty for an ask that isn't another controller.
    fn ask_players(&self, a: &Ask) -> Vec<String> {
        let Some(lead) = a.meta.group else {
            return Vec::new();
        };
        let mut v: Vec<String> = self
            .guests
            .iter()
            .filter(|g| g.active() && (g.id == lead || g.meta.group == Some(lead)))
            .map(|g| g.name.clone())
            .collect();
        v.push(a.name.clone());
        v
    }

    /// Many controllers: the first player of a PS5 leaves while others from it play on. Their
    /// pad and place go; their socket stays (it carries the picture and sound for the others).
    /// None when nobody else from that PS5 plays: a plain leave then.
    fn release(&mut self, id: u64, now: Instant) -> Option<Vec<Effect>> {
        if !self.group_playing(id) {
            return None;
        }
        // The socket is the session's to keep: nothing is said on it.
        self.guest_mut(id)?.conn = None;
        Some(self.leave(id, "left", now))
    }

    /// The guest is out (`why`: left, kicked, timeout, closed, lost): their socket is told, their
    /// pad removed, their token no longer works.
    fn leave(&mut self, id: u64, why: &'static str, now: Instant) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.room.ready_gone(id, now);
        let game = self.room.game.as_ref().map(|x| x.title.clone());
        let console = self.console.clone();
        let Some(g) = self.guest_mut(id) else {
            return fx;
        };
        if g.left.is_some() {
            return fx;
        }
        g.left = Some((now, why));
        g.away_since = None;
        // Their user is free again (and offered first when they come back).
        remember_user(&console, g);
        g.assigned = None;
        g.user_gone = false;
        if let Some(c) = g.conn.take() {
            let bye = match why {
                // Play Rooms pages say "<host> removed you from the room."
                "kicked" if g.meta.proto.is_some() => Some("removed"),
                "kicked" => Some("kicked"),
                "closed" => Some("closed"),
                "lost" => Some("lost"),
                "seat_taken" => Some("seat_taken"),
                // The host ended their "Play as me" link.
                "ended" => Some("ended"),
                // Another device of the host's plays now.
                "taken" => Some("taken"),
                _ => None,
            };
            if let Some(b) = bye {
                fx.push(Effect::Say(c.tx, Out::Bye(b)));
            }
        }
        if g.slot_open {
            g.slot_open = false;
            fx.push(Effect::Link(link::Cmd::Close {
                slot: g.player,
                token: g.pad_token.clone(),
            }));
        }
        if g.meta.owner {
            // "Play as me" ends here: what they held is let go and the session forgets them.
            // Only their input goes: the host's stream, the room and everyone else stay.
            g.seat_input_at = None;
            fx.push(Effect::OwnerPad(g.id, None));
            fx.push(Effect::Owner(None));
        } else if g.player == STREAM_SEAT && g.seat_move == SeatMove::No {
            // (One moving off it already let it go.)
            g.seat_input_at = None;
            fx.push(Effect::SeatPad(g.id, None));
            fx.push(Effect::Seat(None));
        }
        g.seat_move = SeatMove::No;
        // Recent players (join_history.rs, the host's only): who played, how long, how they came.
        // Not someone who only watched.
        let played = now.duration_since(g.joined_at);
        let viewer = g.viewer();
        // The host themselves is nobody's recent player.
        if !viewer && !g.meta.owner {
            fx.push(Effect::Played {
                name: g.name.clone(),
                tag: g.meta.tag.clone(),
                came: g.meta.via().word(),
                played_s: played.as_secs(),
                friend: g.meta.friend.clone(),
                game,
            });
        }
        // Gone: nothing of theirs is held back any more (their record is shown as left).
        g.pause = None;
        let s = &g.stats;
        let n = s.rtt_n.load(Ordering::Relaxed);
        let avg = s.rtt_sum.load(Ordering::Relaxed).checked_div(n);
        // An internet guest's video track drops pictures itself when the link falls behind.
        let track = g
            .net
            .as_ref()
            .and_then(|n| n.track_with(|t| t.on.then_some((t.dropped, t.jumps, t.wait_max_ms))))
            .flatten();
        let dropped = track.map_or(0, |t| t.0);
        // …and its datagrams at the engine's socket (#720): the ones that had to wait for room
        // there, and the ones that never went out.
        let udp = g.net.as_ref().map(|n| n.udp()).map_or(String::new(), |u| {
            format!(
                "; {} datagrams out ({} waited for the socket, {} lost there)",
                u.sent, u.waited, u.lost
            )
        });
        fx.push(Effect::Log(format!(
            "join: {} left ({why}) after {}s: rtt avg {} ms, max {} ms; {} pictures skipped to a keyframe{}; {} pad frames ({} with a button down, {} ✕ held back; the console took {} states, refused {}{}); {}{udp}",
            if viewer {
                format!(
                    "a viewer ({} of their messages were a player's and dropped)",
                    s.viewer_dropped.load(Ordering::Relaxed)
                )
            } else {
                format!("Player {}", g.player)
            },
            now.duration_since(g.joined_at).as_secs(),
            avg.map(|a| a.to_string()).unwrap_or_else(|| "?".into()),
            s.rtt_max.load(Ordering::Relaxed),
            s.skipped.load(Ordering::Relaxed) + dropped,
            track.map_or(String::new(), |(_, jumps, waited_ms)| {
                format!(
                    " ({jumps} times the link fell behind on the video track, a picture waited up to {waited_ms} ms for it)"
                )
            }),
            s.pad_frames.load(Ordering::Relaxed),
            g.trace.pressed,
            g.trace.x_held,
            g.trace.taken,
            g.trace.refused,
            g.trace
                .err
                .map(|e| format!(", last errno {e}"))
                .unwrap_or_default(),
            s.page_line(),
        )));
        fx
    }

    /// Everyone out, every ask answered: Play Together closes.
    fn close(&mut self, now: Instant) -> Vec<Effect> {
        let mut fx = Vec::new();
        for id in self.guests.iter().map(|g| g.id).collect::<Vec<_>>() {
            fx.extend(self.leave(id, "closed", now));
        }
        for a in self.pending.drain(..) {
            let _ = a.answer.send(Decision::Closed);
        }
        self.invite = None;
        self.owner_link = None;
        fx
    }

    /// The pad of `slot` was made anew (the helper restarted): seated in the host's choice again
    /// (`seat`), or the console asks the guest who they are again.
    fn reopened(&mut self, slot: u8, seat: &link::OpenResult) {
        if let Some(g) = self
            .guests
            .iter_mut()
            .find(|g| g.active() && g.player == slot)
        {
            g.pad_made(seat, None);
        }
    }

    /// Is socket `gen` still this guest's? A replaced socket whose "replaced" notice was lost
    /// (its queue full on a stalled connection) must not drive the pad or hear the status.
    fn is_current(&self, id: u64, gen: u64) -> bool {
        self.guests
            .iter()
            .any(|g| g.id == id && g.conn.as_ref().is_some_and(|c| c.gen == gen))
    }

    /// The bits to take from the guest's input now (None: they are not in).
    #[cfg(test)]
    fn strip_mask(&self, id: u64) -> Option<(u8, u32)> {
        self.input_to(id).map(|(slot, strip, _)| (slot, strip))
    }

    /// Where the guest's input goes now: their player, the bits to take from it, and their pad's
    /// token (the link takes a state only for the pad that token owns).
    fn input_to(&self, id: u64) -> Option<(u8, u32, &str)> {
        let g = self.guests.iter().find(|g| g.id == id && g.active())?;
        if g.viewer() {
            return None; // a viewer has no pad and no seat: nothing of theirs goes anywhere
        }
        if g.meta.owner {
            // "Play as me" never reaches a helper pad ([`Party::pad_route`]).
            return None;
        }
        if g.seat_move != SeatMove::No {
            return None; // between the stream's controller and their pad: nowhere to go yet
        }
        if g.awaits_seat || g.user_gone {
            // No pad until the host gives them a user; their user signed out: nothing goes.
            return None;
        }
        if g.qp.quiet() {
            // Taken back, stopped after wrong picks, their turn ran out, or the engine drives
            // the picker for them: nothing of theirs goes.
            return None;
        }
        let now = Instant::now();
        if g.needs_pick(now) && self.picks.holder(self, now) != Some(g.id) {
            // Waiting their turn to pick: their pad stays quiet.
            return None;
        }
        // While picking a user only what chooses goes (the d-pad, the left stick, ✕, ○) and PS
        // once to bring the picker up (again after ○). Once they picked, People from the public
        // Rooms list (and everyone when the host blocks them) have PS & Create taken.
        let block = self.settings.block_system_buttons || g.meta.stranger();
        let mut strip = match (block, g.playing) {
            (_, false) => quickplay::PICK_STRIP | if g.qp.ps_pass { 0 } else { vpad::button::PS },
            (false, true) => 0,
            (true, true) => vpad::button::SYSTEM,
        };
        // A ✕ with no move before it while the TV may be asking who they are: held back, so the
        // user the console offers first (the host's own) is never picked by a plain ✕.
        if g.cross_guard && !g.cross_open {
            strip |= vpad::button::CROSS;
        }
        // The guarded picker: the cursor may be on the host's profile (13.1.13).
        if g.qp.cursor.cross_blocked && self.picker_up(g, now) {
            strip |= vpad::button::CROSS;
        }
        Some((g.player, strip, &g.pad_token))
    }

    /// A guest's input, before anything is taken from it (`buttons` with the left stick as the
    /// d-pad, [`stick_as_dpad`]); returns a line for the log.
    ///
    /// On a pad of their own with no profile chosen, the console asks who is using it ("Who's
    /// using this controller?", or whether to sign in as the user in front) as soon as it sees the
    /// pad, PS or not, with the host's own user offered first. ✕ on it moves the host's user to
    /// the guest's pad and the PS5 ends the host's stream. So, while they pick, a ✕ reaches the
    /// console only when they moved (d-pad, left stick) since the last ✕: the move takes the
    /// console off the user it offered. The first ✕ that goes through is their pick: they are in
    /// (PS and Create are taken from then on when the host blocks them), and ✕ keeps needing a
    /// move for [`PICK_SETTLE`] more, through the menus that may follow (Add User, Quick Play).
    /// The helper does not say when the console signs a user in on the pad; this is the press
    /// that does it.
    fn saw_input(&mut self, id: u64, buttons: u32, now: Instant) -> Option<String> {
        // Quick Play's picking rules first (PS once per picker, the turn, the engine's own
        // picking), then the rest; a line from either is logged.
        // Only a player waiting their turn to pick has PS held back for that.
        let picking = self.picks.holder(self, now) == Some(id);
        let my_turn = picking || !self.guests.iter().any(|g| g.id == id && g.needs_pick(now));
        let new_cross = self
            .guests
            .iter()
            .any(|g| g.id == id && buttons & vpad::button::CROSS != 0 && !g.cross_down);
        let auto = quickplay::script_on(&self.console);
        let console = self.console.clone();
        let qp_line = self
            .guests
            .iter_mut()
            .find(|g| g.id == id && g.active() && !g.viewer())
            .filter(|g| !g.playing && g.player != STREAM_SEAT && !g.qp.quiet())
            .and_then(|g| {
                let new_ps = buttons & vpad::button::PS != 0 && !g.ps_down;
                let player = g.player;
                g.qp.saw_pick_input(buttons, new_ps, my_turn, auto, now)
                    .map(|line| format!("join: Player {player} on {console} {line}"))
            });
        // The guarded picker: ✕ never reaches the PS5 while the cursor may be on the host's
        // profile (13.1.13, [`quickplay::Cursor`]).
        let qp_line = match (qp_line, self.saw_picker(id, buttons, now)) {
            (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
            (a, b) => a.or(b),
        };
        let rest = self.saw_input_rest(id, buttons, now);
        // A ✕ that reached the picker on their turn: a pad still in the host's user a moment
        // later is a pick of the host's profile ([`Party::check_host_picks`]).
        if let Some(g) = self
            .guests
            .iter_mut()
            .find(|g| g.id == id && g.active() && !g.viewer())
        {
            let through = new_cross
                && !(g.cross_guard && !g.cross_open)
                && !g.qp.cursor.cross_blocked
                && g.trace.reaches_tv()
                && !g.qp.quiet();
            g.qp.saw_cross(buttons, through, picking, now);
            if through {
                g.qp.cursor.went_through();
            }
        }
        match (qp_line, rest) {
            (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
            (a, b) => a.or(b),
        }
    }

    fn saw_input_rest(&mut self, id: u64, buttons: u32, now: Instant) -> Option<String> {
        // As `input_to` takes it: a stranger's PS never reaches the PS4.
        let block = self.settings.block_system_buttons
            || self.guests.iter().any(|g| g.id == id && g.meta.stranger());
        let g = self
            .guests
            .iter_mut()
            .find(|g| g.id == id && g.active() && !g.viewer())?;
        if buttons != 0 {
            g.trace.pressed += 1;
            g.trace.last_buttons = buttons;
        }
        let ps = buttons & vpad::button::PS != 0;
        let new_ps = ps && !g.ps_down;
        g.ps_down = ps;
        let player = g.player;
        if new_ps && g.playing && !block {
            g.ps_sent_at = Some(now);
        }
        let ps_line = if new_ps && g.playing {
            g.ps_log.pass(now).map(|skipped| {
                format!(
                    "join: Player {player} pressed PS: {}{}",
                    if block {
                        "taken (Block PS & Create is on)"
                    } else {
                        "sent to the PS4"
                    },
                    LogGate::more(skipped)
                )
            })
        } else {
            None
        };
        let cross = buttons & vpad::button::CROSS != 0;
        let new_press = cross && !g.cross_down;
        g.cross_down = cross;
        g.cross_guard = g.player != STREAM_SEAT
            && g.plays_as.is_none()
            && (!g.playing || g.settle_until.is_some_and(|u| now < u));
        if !g.cross_guard {
            g.cross_open = true;
            return ps_line;
        }
        // Each press goes through or is held back as a whole (a held ✕ never flickers).
        if new_press {
            g.cross_open = g.moved;
            g.moved = false;
        }
        // PS while they pick puts the question up again, the host's user offered first: a move
        // before it was on the last one. (A move in the same state as the PS still counts.)
        if new_ps && !g.playing {
            g.moved = false;
        }
        if buttons & DPAD != 0 {
            g.moved = true;
        }
        if g.playing {
            return ps_line;
        }
        let first_ps = buttons & vpad::button::PS != 0 && !g.ps_pressed;
        if first_ps {
            g.ps_pressed = true;
        }
        if new_press && g.qp.cursor.cross_blocked {
            // Held back by the guarded picker (logged there): nothing was picked.
            g.trace.x_held += 1;
            return None;
        }
        if new_press && g.cross_open && !g.trace.reaches_tv() {
            // No state of theirs reached the TV (#1079): this ✕ picked nothing, and PS has to
            // keep working for them.
            let (taken, refused) = (g.trace.taken, g.trace.refused);
            return g.cross_log.pass(now).map(|skipped| {
                format!(
                    "join: Player {player} pressed ✕, but the PS4 took none of their input ({taken} states taken, {refused} refused): no user picked{}",
                    LogGate::more(skipped)
                )
            });
        }
        if new_press && g.cross_open {
            g.playing = true;
            g.picked_at = Some(now);
            g.settle_until = Some(now + PICK_SETTLE);
            return Some(format!(
                "join: Player {} picked a user on the TV{}",
                g.player,
                if block {
                    "; PS and Create are off for them"
                } else {
                    ""
                }
            ));
        }
        if new_press {
            g.trace.x_held += 1;
            return g.cross_log.pass(now).map(|skipped| {
                format!(
                    "join: Player {player}'s ✕ held back: no move since the TV offered a user (the host's own comes first){}",
                    LogGate::more(skipped)
                )
            });
        }
        first_ps.then(|| {
            format!(
                "join: Player {} pressed PS: the TV asks who is using their controller",
                g.player
            )
        })
    }

    /// The stream's controller goes back to the host's side, at once: the guest on it stops
    /// driving it, and moves to a helper pad of their own ([`move_off_seat`], now when their
    /// socket is up, else when they come back) or, with none free, is let go (`seat_taken`).
    fn give_back_seat(&mut self, why: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        let host_here = self.host_gone.is_none();
        let console = self.console.clone();
        let now = Instant::now();
        for g in self.guests.iter_mut().filter(|g| g.on_seat()) {
            g.seat_input_at = None;
            if g.passed_from.take() == Some(0) {
                // Passed the controller from watching (#1076): back to watching, no pad made.
                fx.push(Effect::SeatPad(g.id, None));
                fx.push(Effect::Seat(None));
                fx.extend(watch_again(g, now));
                fx.push(Effect::Log(format!(
                    "join: the host took the stream's controller on {console} back ({why}); guest {} watches again",
                    g.id
                )));
                continue;
            }
            g.playing = false;
            g.seat_move = if g.conn.is_some() && host_here {
                fx.push(Effect::MoveOff(g.id));
                SeatMove::Running
            } else {
                SeatMove::Wanted
            };
            fx.push(Effect::SeatPad(g.id, None));
            fx.push(Effect::Seat(None));
            fx.push(Effect::Log(format!(
                "join: the stream's controller on {console} goes back to the host ({why}); its guest moves to a pad of their own"
            )));
        }
        fx
    }

    /// Time passes; `live` is the host's running session on this console, if any. Returns what
    /// to do, and false once Play Together has closed.
    #[cfg(test)]
    pub(crate) fn tick(&mut self, now: Instant, live: Option<u64>) -> (Vec<Effect>, bool) {
        self.tick_seat(now, live, true)
    }

    /// [`Party::tick`], `seat_kept` saying the stream's controller is still free on the host's
    /// side ([`crate::room_rp::stream_seat_kept`]): when it is not, a guest on it gives it
    /// back.
    pub(crate) fn tick_seat(
        &mut self,
        now: Instant,
        live: Option<u64>,
        seat_kept: bool,
    ) -> (Vec<Effect>, bool) {
        let mut fx = Vec::new();
        match (live, self.host_gone) {
            (Some(s), None) if s == self.session => {}
            (Some(s), gone) => {
                // The host plays again (or a new session replaced the old one between looks:
                // its guests' pictures ended with the old one, so they come back to the new).
                self.session = s;
                self.host_gone = None;
                self.ended = None;
                forget_end(&self.console);
                // Who ended the last session is settled: blamed again, they would hear it for
                // the host's next ordinary Stop too.
                for g in self.guests.iter_mut() {
                    g.took_host = false;
                }
                for g in self.guests.iter_mut().filter(|g| g.active()) {
                    if let Some(c) = g.conn.take() {
                        fx.push(Effect::Say(c.tx, Out::Bye("host_stopped")));
                    }
                    g.away_since = Some(now);
                }
                // A new session is the host's again: the stream's controller is not carried over
                // (their page attaches to it, #720).
                fx.extend(self.give_back_seat("a new session"));
                if gone.is_some() {
                    fx.push(Effect::Log(format!(
                        "join: the host plays {} again; guests may come back",
                        self.console
                    )));
                }
            }
            (None, None) => {
                // The host's session ended: every guest is told, asks are dropped. One who most
                // likely ended it (picked the host's user on the TV) hears that first, in a
                // status with `took_host` (a page from before it reads only the bye).
                self.host_gone = Some(now);
                self.ended = Some(self.why_ended(now));
                if let Some(e) = &self.ended {
                    fx.push(Effect::Log(format!(
                        "join: the host's stream on {} ended while the room was open ({}); not started again by itself: the host may restart it with the same settings",
                        self.console,
                        if e.host_pick {
                            format!(
                                "most likely a player picked the host's profile on the PS4{}",
                                e.player.map(|n| format!(": Player {n}")).unwrap_or_default()
                            )
                        } else if let Some(n) = e.ps_player {
                            format!("most likely Player {n} pressed PS and the PS4 switched to their user (Block PS & Create is off)")
                        } else {
                            "no player picked the host's profile".to_string()
                        }
                    )));
                }
                let told: Vec<(u64, serde_json::Value)> = self
                    .guests
                    .iter()
                    .filter(|g| g.active() && g.took_host)
                    .filter_map(|g| Some((g.id, self.guest_status(g.id)?)))
                    .collect();
                for g in self.guests.iter_mut().filter(|g| g.active()) {
                    if let Some(c) = g.conn.take() {
                        if let Some((_, s)) = told.iter().find(|(id, _)| *id == g.id) {
                            fx.push(Effect::Say(c.tx.clone(), Out::Text(s.clone())));
                        }
                        fx.push(Effect::Say(c.tx, Out::Bye("host_stopped")));
                    }
                    g.away_since = Some(now);
                    if g.slot_open {
                        fx.push(Effect::Link(link::Cmd::Neutral {
                            slot: g.player,
                            token: g.pad_token.clone(),
                        }));
                    }
                }
                for a in self.pending.drain(..) {
                    let _ = a.answer.send(Decision::HostStopped);
                }
                fx.push(Effect::Log(format!(
                    "join: the host stopped playing {}; Play Together waits {}s for them",
                    self.console,
                    HOST_RESTART_WINDOW.as_secs()
                )));
            }
            (None, Some(t)) => {
                let gone = now.duration_since(t);
                if gone >= HOST_RESTART_WINDOW {
                    // Kept: the host's card still offers the restart, and the room opened again
                    // on this console has the same code.
                    remember_end(
                        &self.console,
                        self.ended.clone(),
                        self.room_code.clone(),
                        now,
                    );
                    fx.extend(self.close(now));
                    fx.push(Effect::Log(format!(
                        "join: Play Together on {} closed (the host did not play again)",
                        self.console
                    )));
                    return (fx, false);
                }
                // Everyone else keeps their pad through the host's restart (scenario audit: no
                // re-picking a user for the whole room); only one who most likely took the
                // host's user gives it back, so the host's own user is free again.
                if gone >= HOST_GRACE {
                    for g in self
                        .guests
                        .iter_mut()
                        .filter(|g| g.active() && g.slot_open && g.took_host)
                    {
                        g.slot_open = false;
                        fx.push(Effect::Link(link::Cmd::Close {
                            slot: g.player,
                            token: g.pad_token.clone(),
                        }));
                    }
                }
                // Never started again by the engine itself (13.1.13): the host is shown why it
                // ended and "Restart with the same settings" ([`restart_host`]).
            }
        }
        // The link works while the room does: its end moves on while the host plays. A room opened
        // only for a friend's ask is not the host's to keep open, and its invite does lapse.
        let keeps = live.is_some() && self.host_gone.is_none() && !self.for_ask;
        if let Some(i) = &mut self.invite {
            if keeps && i.until < now + INVITE_TTL / 2 {
                i.until = now + INVITE_TTL;
            }
        }
        if self.invite.as_ref().is_some_and(|i| i.until <= now) {
            self.invite = None;
        }
        // Quick Play: one player picks at a time; a turn that ran out passes on.
        if self.host_gone.is_none() {
            fx.extend(self.tick_turns(now));
        }
        // The picture back on, a phone playing, or the host turned the seat off: it is theirs.
        // The host's own device on it ("It's me") keeps it until a host page drives it again.
        let owner_keeps =
            self.owner_seat_kept && self.guests.iter().any(|g| g.on_seat() && g.meta.me);
        // Passed by the host while watching (#1076): kept until the host takes it back, a phone
        // plays on it (`seat_needed`), or a new session starts; not by this look.
        let passed_keeps = self
            .guests
            .iter()
            .any(|g| g.on_seat() && g.passed_from.is_some());
        if live.is_some()
            && !owner_keeps
            && !passed_keeps
            && (!seat_kept || !self.settings.stream_seat)
        {
            fx.extend(self.give_back_seat(if seat_kept {
                "the host turned it off"
            } else {
                "the host's side uses it"
            }));
        }
        let mut gone = Vec::new();
        for g in self.guests.iter_mut().filter(|g| g.active()) {
            if self.host_gone.is_none()
                && g.away_since
                    .is_some_and(|t| now.duration_since(t) >= RESUME_WINDOW)
            {
                gone.push(g.id);
            }
            // Gone quiet on the stream's controller: nothing stays held (the helper does this
            // for its pads).
            if g.seat_input_at
                .is_some_and(|t| now.duration_since(t) >= vpad::NEUTRAL_AFTER)
            {
                g.seat_input_at = None;
                fx.push(if g.meta.owner {
                    Effect::OwnerPad(g.id, None)
                } else {
                    Effect::SeatPad(g.id, None)
                });
            }
        }
        // Held while a guest keeps it (also on a session that replaced the old one), and let go
        // when none does: a claim racing a give-back (the picture back on) heals here.
        if live.is_some() {
            fx.push(Effect::Seat(
                self.guests.iter().find(|g| g.on_seat()).map(|g| g.id),
            ));
            // "Play as me" the same way: a session that replaced the old one learns who it is.
            fx.push(Effect::Owner(self.owner_id()));
        }
        for id in gone {
            fx.extend(self.leave(id, "timeout", now));
        }
        if live.is_some() && self.host_gone.is_none() {
            fx.extend(self.tick_viewers(now));
        }
        self.guests.retain(|g| {
            g.left
                .is_none_or(|(t, _)| now.duration_since(t) < LEFT_SHOWN)
        });
        (fx, true)
    }

    /// What the host's page shows.
    fn snapshot(&self, now: Instant, invite: serde_json::Value) -> serde_json::Value {
        let row = |g: &Guest| {
            let mut v = serde_json::json!({
                "id": g.id,
                // "player", or "viewer" (then in `viewers`, never in `guests`).
                "role": g.role(),
                "player": g.player,
                "name": g.name,
                "state": g.state(),
                "connected": g.conn.is_some(),
                "reconnect_left_s": g.away_since.filter(|_| self.host_gone.is_none()).map(|t| RESUME_WINDOW.saturating_sub(now.duration_since(t)).as_secs()),
                "rtt_ms": g.stats.rtt_now(),
                "queue": g.stats.queue.load(Ordering::Relaxed),
                "skipped": g.stats.skipped.load(Ordering::Relaxed),
                "behind": g.stats.behind.load(Ordering::Relaxed),
                "since_s": now.duration_since(g.joined_at).as_secs(),
                "why": g.left.map(|(_, w)| w),
                // On the stream's own controller: plays as the host's PS5 user.
                "stream_seat": g.on_seat(),
                // Seated in the profile the host chose ({id, name}), or null (the TV asks).
                "plays_as": g.plays_as.as_ref().map(|(id, name)| serde_json::json!({"id": id, "name": name})),
                // A chosen profile not given to their pad: why (the TV asks them instead).
                "seat_note": g.seat_note,
                // "lan", or "internet" with the connection's path ("direct", "failed", …)
                // and ICE's own round trip.
                "via": if g.net.is_some() { "internet" } else { "lan" },
                // The way the guest plays over ("lan", "tailscale", "internet") and how good it is
                // ("excellent", "good", "playable", "poor"; `tier_from`: "guest" when its app measured
                // it, "engine" from the round trip), join_route.rs.
                "route": g.route_tier(now).0,
                "tier": g.route_tier(now).1,
                "tier_from": g.route_tier(now).2,
                "path": g.net.as_ref().map(|n| n.path()),
                "ice_rtt_ms": g.net.as_ref().and_then(|n| n.rtt_ms()),
                // An internet guest's connection now (round trip, rate, what waits to go).
                "link": g.link_json(),
                "key_asks": g.stats.key_asks.load(Ordering::Relaxed),
                // What the guest's page says about its picture, and in a word ("smooth",
                // "stutters", "poor"; null before its first report or from an older page).
                "page": g.stats.page_json(now),
                "quality": g.stats.quality(now),
                // Their app ("ps5" / "play" / its version), when it said; and a picture it
                // said it cannot show ("hevc", "main10").
                "client_kind": g.client.kind,
                "client_app": g.client.app,
                "client_v": g.client.v,
                "codec_warning": codec_warning_now(g, live_codec(&self.console)),
                // Play Rooms: how they came, their device tag, the host's mutes, a stranger
                // from the public list, their rooms protocol.
                "came": g.meta.via().word(),
                "tag": g.meta.tag,
                "from_rooms": g.meta.stranger(),
                // Proven by a friend pass in their hello ({since_unix, last_unix, game}), else
                // null; and the friend whose name theirs reads like, without that proof.
                "friend": g.meta.proof_json(&self.console),
                "like_friend": g.meta.like_friend,
                "proto": g.meta.proto,
                "caps": g.meta.caps,
                // The host may move this player to watching (`POST /api/join/seat {to: "watch"}`
                // is not refused `old_client` or `group` for them).
                "can_watch": self.may_watch(g),
                // Many controllers: the first player's id for everyone from one PS5.
                "group": self.group_of(g),
                "own": g.meta.own,
                // Said ready in the ready check now shown.
                "ready": self.room.is_ready(g.id, now),
            });
            // The host passed them the controller and keeps watching (#1076).
            v["passed"] = (g.on_seat() && g.passed_from.is_some()).into();
            // The host on another device of theirs ("Play as me"): Player 1 with them.
            v["owner"] = g.meta.owner.into();
            // The PS5 keeps refusing their controller: nothing they press reaches the TV.
            v["pad_refused"] = g.trace.input_refused().into();
            // A player with no pad waits for the host to give them a user (`POST
            // /api/join/assign`), and why (`wait_why`): "none" (no user given yet), "not_seated"
            // (given, not seated yet: the helper's companion may still be starting).
            v["wait_profile"] = g.awaits_seat.into();
            v["wait_why"] = g.awaits_seat.then(|| wait_why(g)).into();
            // The user they play as is signed out on the PS5 now: their input is stopped.
            v["user_gone"] = g.user_gone.into();
            // The user they played as last time here (a friend, or the same device), for the
            // host's list to start from: never given without the host's confirm.
            v["last_user"] = last_user(&self.console, g);
            // Quick Play (13.1.12): `pick` (picking, queued, playing, user, waiting_user,
            // host_pick, taken_user, timed_out, stopped, taken_back, stream_seat), `queue_pos`,
            // `host_picks`, `picked_user` {id, name|null: a Quick Play guest}, `leftover`.
            quickplay::merge(&mut v, self.pick_json(g, now));
            v
        };
        // Players only: a host view from before viewers lists everyone here as "Player N".
        let guests: Vec<_> = self
            .guests
            .iter()
            .filter(|g| !g.viewer())
            .map(row)
            .collect();
        // Viewers, oldest first: the same row, with what a viewer adds. `state`: "watching",
        // "paused" (`pause`: "players" = to keep the game smooth, "host"), "reconnecting", "left".
        let mut watching: Vec<&Guest> = self.guests.iter().filter(|g| g.viewer()).collect();
        watching.sort_by_key(|g| (g.watch_since.unwrap_or(g.joined_at), g.id));
        let viewers: Vec<_> = watching
            .into_iter()
            .map(|g| {
                let mut v = row(g);
                v["paused"] = g.pause.is_some().into();
                v["pause"] = g.pause.map(Pause::word).into();
                v["talk"] = g.may_talk.into();
                v["watching_s"] = now
                    .saturating_duration_since(g.watch_since.unwrap_or(g.joined_at))
                    .as_secs()
                    .into();
                // The host is giving them a seat and its controller is being made.
                v["seating"] = (g.seat_move == SeatMove::Seating).into();
                // What their socket sent as a player would (pad frames, keyframe asks): dropped.
                v["dropped"] = g.stats.viewer_dropped.load(Ordering::Relaxed).into();
                // The host can give them a seat without a reconnect only when their page or
                // app knows roles (`role` in what the engine tells it).
                v["can_play"] = g.meta.caps.iter().any(|c| c == "viewers").into();
                // They asked for a seat (`{"seat_ask": true}`) less than SEAT_ASK_SHOWN ago:
                // the host answers with the seat move, or leaves it.
                let asks = g.asks_seat(now);
                v["asks_seat"] = asks.is_some().into();
                v["asks_seat_s"] = asks.map(|d| d.as_secs()).into();
                v
            })
            .collect();
        serde_json::json!({
            "open": true,
            "console": self.console,
            "playing": self.host_gone.is_none(),
            "host_away_s": self.host_gone.map(|t| now.duration_since(t).as_secs()),
            "invite": invite,
            // "Play as me": the host's private link for their own device, and who is on it.
            "owner_link": self.owner_link_json(now),
            "players_in": self.guests_in(),
            "guests": guests,
            // Quick Play: `host_fix` ({user} after a player took the host's own user: at the PS5
            // or in Remote Play, press PS and pick it), `users_full` (4 users signed in, no free
            // guest for a player).
            "host_fix": self.room_pick_json(now)["host_fix"],
            "users_full": self.room_pick_json(now)["users_full"],
            "viewers": viewers,
            "viewers_in": self.viewers_in(),
            "viewers_max": self.viewers_max(),
            // A player's link shows trouble now: viewers are being paused, newest first.
            "players_trouble": self.players_in_trouble(now),
            "viewers_resume_wait_s": self.viewers.resume_wait.as_secs(),
            "pending": self.pending.iter().map(|a| serde_json::json!({
                "id": a.id,
                "name": a.name,
                "state": "asking",
                // "viewer": they ask to watch ("wants to watch"), not to play.
                "role": if a.meta.viewer { "viewer" } else { "player" },
                // They asked to play and may be let in to watch instead (`allow: "watch"`).
                "can_watch": a.meta.can_watch(),
                "client_kind": a.client.kind,
                "client_app": a.client.app,
                "client_v": a.client.v,
                "codec_warning": a.client.codec_warning(live_codec(&self.console)),
                "came": a.meta.via().word(),
                "tag": a.meta.tag,
                "password_ok": a.meta.password_ok,
                "rtt_hint": a.meta.rtt_hint,
                "from_rooms": a.meta.stranger(),
                // "Played with you before": only a valid friend pass in the hello makes it
                // ({since_unix, last_unix, game}); null for everyone else, whatever they say.
                "friend": a.meta.proof_json(&self.console),
                // No pass, and the name reads like a friend's: "Not the Sam you played with".
                "like_friend": a.meta.like_friend,
                // Another controller of a PS5 already in: its group, and everyone from that PS5
                // (the host's "Let all from that PS5 in" is `allow: "group"`).
                "group": a.meta.group,
                "players": self.ask_players(a),
                // The host's own device: "It's me" (`allow: "me"`) gives it Player 1.
                "own": a.meta.own,
            })).collect::<Vec<_>>(),
            "room": room_api::room_view(self, now),
            "settings": settings_view(&self.settings),
            "max_guests": vpad::guest_cap(&self.console),
            // The users the host gave the players (each player's own, by their number now), and
            // the helper's companion that seats them.
            "guest_profiles": self.seats(),
            "host_user": host_user(&self.console).map(|(id, name)| serde_json::json!({"id": id, "name": name})),
            "companion": self.companion,
            // Internet guests' connections, those not in yet (connecting, failed) too.
            "internet": self.internet.as_ref().map(|r| serde_json::json!({
                "room": r.id(),
                "peers": crate::join_net::peers_json(&r.id()),
            })),
        })
    }

    /// What a guest hears every second.
    fn guest_status(&self, id: u64) -> Option<serde_json::Value> {
        let g = self.guests.iter().find(|g| g.id == id && g.active())?;
        Some(serde_json::json!({"status": {
            "player": g.player,
            "state": g.state(),
            "rtt_ms": g.stats.rtt_now(),
            "host": self.host_name,
            "block_system": (self.settings.block_system_buttons || g.meta.stranger()) && g.playing,
            // The PS5 keeps refusing their controller: nothing they press reaches the TV.
            "pad_refused": g.trace.input_refused(),
            // On the stream's own controller: they play as the host's PS5 user, nothing to pick.
            "stream_seat": g.on_seat(),
            // The profile the host gave them (they play as it, nothing to pick), or null.
            "plays_as": g.plays_as.as_ref().map(|(_, name)| name),
            // The host chose a profile for them that could not be used: the TV asks who they are.
            "seat_note": g.seat_note,
            // A stranger waits for the host to choose a profile for them (13.1.10): no pad yet,
            // nothing to pick on the TV.
            // Waits for the host to give them a user, or their user signed out: the page says
            // the host is choosing (older pages read the same flag).
            "wait_profile": g.awaits_seat || g.user_gone,
            "user_gone": g.user_gone,
            // While they pick a user on the TV, ✕ waits for a move first (`move_first`), and the
            // name of the host's own user there (picking it ends the host's stream), or null.
            "move_first": g.cross_guard,
            "host_user": if g.cross_guard { self.front_user.as_deref() } else { None },
            // The host's stream ended while they picked a user: most likely they picked the host's.
            "took_host": g.took_host,
            // Quick Play (13.1.12): what they do now (`pick`), their place in line
            // (`queue_pos`, 1 = next), a pick of the host's user just undone (`host_pick`), a
            // Quick Play guest left free by an earlier player to choose (`free_guest`).
            "pick": self.pick_json(g, Instant::now())["pick"],
            "queue_pos": self.pick_json(g, Instant::now())["queue_pos"],
            "host_pick": self.pick_json(g, Instant::now())["pick"] == "host_pick",
            "free_guest": self.picks.free_guest_for(self, g),
            // The guarded picker (13.1.13): their PS5 picker may be up (`picker`: a slim note
            // at the top, nothing drawn over it), the cursor may be on the host's profile and a
            // ✕ was just held back (`pick_guard`), and a user given them with no picker
            // (`auto_given`, with `plays_as`).
            "picker": self.pick_json(g, Instant::now())["picker"],
            "needs_ps": self.pick_json(g, Instant::now())["needs_ps"],
            "pick_guard": self.pick_json(g, Instant::now())["pick_guard"],
            "auto_given": self.pick_json(g, Instant::now())["auto_given"],
            "queue": g.stats.queue.load(Ordering::Relaxed),
            "skipped": g.stats.skipped.load(Ordering::Relaxed),
            // The session's picture may not show on their app ("hevc", "main10").
            "codec_warning": codec_warning_now(g, live_codec(&self.console)),
            // "player" or "viewer"; for a viewer `player` is 0 and `viewer` says whether they are
            // paused (`why`: "players" to keep the game smooth, "host") and may talk.
            "role": g.role(),
            // `asked_seat`: their ask for a seat still shows to the host.
            "viewer": g.viewer().then(|| {
                let mut v = g.viewer_json();
                v["asked_seat"] = g.asks_seat(Instant::now()).is_some().into();
                v
            }),
        }, "room": room_api::guest_room(self, id, Instant::now())}))
    }

    /// What a bug report carries: counts, stages and health, never a name, invite key, code or
    /// token (the guests' names are the host's friends; a report is posted in public).
    fn diag(&self, now: Instant) -> serde_json::Value {
        let guests: Vec<_> = self
            .guests
            .iter()
            .map(|g| {
                let s = &g.stats;
                let n = s.rtt_n.load(Ordering::Relaxed);
                serde_json::json!({
                    "player": g.player,
                    "role": g.role(),
                    "pause": g.pause.map(Pause::word),
                    "viewer_dropped": s.viewer_dropped.load(Ordering::Relaxed),
                    "state": g.state(),
                    "why": g.left.map(|(_, w)| w),
                    // The host's stream ended while they picked a user on the TV.
                    "took_host": g.took_host,
                    "since_s": now.duration_since(g.joined_at).as_secs(),
                    "rtt_ms": s.rtt_now(),
                    "rtt_avg_ms": s.rtt_sum.load(Ordering::Relaxed).checked_div(n),
                    "rtt_max_ms": s.rtt_max.load(Ordering::Relaxed),
                    "queue": s.queue.load(Ordering::Relaxed),
                    "skipped_pictures": s.skipped.load(Ordering::Relaxed),
                    "pad_frames": s.pad_frames.load(Ordering::Relaxed),
                    "key_asks": s.key_asks.load(Ordering::Relaxed),
                    "via": if g.net.is_some() { "internet" } else { "lan" },
                    // The way the guest plays over ("lan", "tailscale", "internet") and how good it is
                    // ("excellent", "good", "playable", "poor"; `tier_from`: "guest" when its app measured
                    // it, "engine" from the round trip), join_route.rs.
                    "route": g.route_tier(now).0,
                    "tier": g.route_tier(now).1,
                    "tier_from": g.route_tier(now).2,
                    "link": g.link_json(),
                    "page": s.page_json(now),
                    "slot_open": g.slot_open,
                    "stream_seat": g.on_seat(),
                    "seat_move": format!("{:?}", g.seat_move),
                    // Seated in a chosen profile (never its name or id), or why not.
                    "seated": g.plays_as.is_some(),
                    "seat_note": g.seat_note,
                    // What of their input got here, and what the console did with it.
                    "pad": g.trace.json(),
                })
            })
            .collect();
        serde_json::json!({
            "open": true,
            "host_playing": self.host_gone.is_none(),
            "host_away_s": self.host_gone.map(|t| now.duration_since(t).as_secs()),
            "invite_open": self.current_invite(now).is_some(),
            "players_in": self.guests_in(),
            "asking": self.pending.len(),
            "guests": guests,
            "settings": self.settings,
            "reach_web_host": self.reach.web_base.is_some(),
            // How many players have a user given (never which), and the companion's state.
            "seat_profiles": self.seats().len(),
            "companion": self.companion,
            // The Play Room: states and counts, never its name, game, invites or blocked people.
            "room": {
                "locked": self.room.locked,
                "open_s": now.duration_since(self.room.opened_at).as_secs(),
                "listed": self.room.listed.json(),
                "game_set": self.room.game.is_some(),
                "blocked": self.room.blocked.len(),
                "ready_check": self.room.ready.as_ref().is_some_and(|r| r.live(now)),
            },
        })
    }
}

/// Play Together on every console, for a bug report (`/api/diag/features`): see [`Party::diag`].
pub(crate) fn diag_summary() -> serde_json::Value {
    let now = Instant::now();
    let parties: Vec<_> = with_parties(|m| m.values().map(|p| p.diag(now)).collect());
    let mut s = serde_json::to_value(settings()).unwrap_or_default();
    // A bug report holds no field named like a secret: the approval switch (never a password
    // itself) goes by another name here, and whether a password is set is said plainly.
    if let Some(a) = s
        .pointer_mut("/room/approval")
        .and_then(|a| a.as_object_mut())
    {
        if let Some(v) = a.remove("password") {
            a.insert("pw_lets_in".into(), v);
        }
    }
    if let Some(r) = s.get_mut("room").and_then(|r| r.as_object_mut()) {
        r.insert("pw_set".into(), crate::join_room::has_password().into());
    }
    serde_json::json!({
        "parties": parties,
        "settings": s,
        // Play Rooms chat and voice: counts only (join_comms.rs).
        "comms": crate::join_comms::diag(),
        // Recent players: the count only, never a name.
        "history": crate::join_history::diag(),
        // Blocked for every room: the count only; and whether wrong passwords locked anyone out.
        "blocked_always": crate::join_room::blocked_always_list().len(),
        "pw_lockout_warned": crate::join_room::many_wrong_passwords(),
    })
}

/// Play Together on `console` needs the Remote Play session: friends are in, or an invite is out
/// (for [`INVITE_TTL`] since the host last asked for it, so a session nobody comes to does not run
/// for ever).
pub(crate) fn needs_session(console: &str) -> bool {
    let now = Instant::now();
    with_party(&host_key(console), |p| {
        p.guests.iter().any(|g| g.active())
            || p.invite.as_ref().is_some_and(|i| i.holds_until > now)
    })
    .unwrap_or(false)
}

pub(crate) fn friends_playing(console: &str) -> Vec<String> {
    with_party(&host_key(console), |p| friend_names(p)).unwrap_or_default()
}

/// [`friends_playing`] on every console with a Play Together open: `(console, names)`, only the
/// consoles where someone is in.
pub(crate) fn friends_playing_any() -> Vec<(String, Vec<String>)> {
    with_parties(|m| {
        m.values()
            .map(|p| (p.console.clone(), friend_names(p)))
            .filter(|(_, names)| !names.is_empty())
            .collect()
    })
}

fn friend_names(p: &Party) -> Vec<String> {
    p.guests
        .iter()
        // The host's own device whose page closed only keeps its place: nobody is cut off.
        .filter(|g| g.active() && (g.conn.is_some() || !(g.meta.owner && g.meta.self_play)))
        .map(|g| match g.name.trim() {
            "" => "Friend".to_string(),
            n => n.to_string(),
        })
        .collect()
}

/// A party with one guest named `name` in (Player 2, playing), for other modules' tests.
#[cfg(test)]
pub(crate) fn test_party_with_guest(console: &str, name: &str) {
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let Some(id) = p
        .admit(name, vpad::FIRST_SLOT, Instant::now())
        .map(|g| g.id)
    else {
        return;
    };
    if let Some(g) = p.guest_mut(id) {
        g.playing = true;
    }
    with_parties(|m| m.insert(host_key(console), p));
}

/// A party with an invite out, for other modules' tests.
#[cfg(test)]
pub(crate) fn test_open_party(console: &str) {
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    p.invite(false, Instant::now());
    with_parties(|m| m.insert(host_key(console), p));
}

/// A party with one guest in (never connected), on the session's controller: its token.
#[cfg(test)]
pub(crate) fn test_party_guest_token(console: &str) -> String {
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let player = p.next_player(&[], true).unwrap();
    let token = p.admit("Jo", player, Instant::now()).unwrap().token.clone();
    with_parties(|m| m.insert(host_key(console), p));
    token
}

#[cfg(test)]
pub(crate) fn test_party_with_ask(
    console: &str,
    id: u64,
    name: &str,
) -> oneshot::Receiver<Decision> {
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    p.invite(false, Instant::now());
    let (tx, rx) = oneshot::channel();
    p.pending.push(Ask {
        id,
        name: name.into(),
        client: ClientInfo::default(),
        answer: tx,
        meta: Meta::default(),
    });
    with_parties(|m| m.insert(host_key(console), p));
    rx
}

#[cfg(test)]
pub(crate) fn test_close_party(console: &str) {
    with_parties(|m| m.remove(&host_key(console)));
}

/// Play Together, by console (`host_key`).
static PARTIES: Mutex<Option<HashMap<String, Party>>> = Mutex::new(None);

fn with_parties<R>(f: impl FnOnce(&mut HashMap<String, Party>) -> R) -> R {
    let mut g = PARTIES.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn with_party<R>(key: &str, f: impl FnOnce(&mut Party) -> R) -> Option<R> {
    with_parties(|m| m.get_mut(key).map(f))
}

/// [`with_party`] for a Play Room only: the host's own private session ("Play from another
/// device") counts as none, so nothing a guest or a room's control asks reaches it.
fn with_room<R>(key: &str, f: impl FnOnce(&mut Party) -> R) -> Option<R> {
    with_parties(|m| m.get_mut(key).filter(|p| !p.private).map(f))
}

/// [`with_party`] when it takes someone who comes in beside `group` ([`Party::admits`]).
fn with_admitting<R>(key: &str, group: Option<u64>, f: impl FnOnce(&mut Party) -> R) -> Option<R> {
    with_parties(|m| m.get_mut(key).filter(|p| p.admits(group)).map(f))
}

/// A Play Together is open on some console here (the checks socket and a home-network join's
/// signalling answer only then).
pub(crate) fn together_open() -> bool {
    with_parties(|m| m.values().any(|p| !p.private))
}

/// The seat `token` holds in a room of this engine, while it is still held (the guest in, or
/// within its resume window): whether it is a viewer's. None: no such seat. A knock that comes
/// back with it over the hub (13.1.10: the direct way failed, the app tries the bridge) is let
/// in again without asking the host twice, as a resume on the home network's socket is.
pub(crate) fn held_seat(token: &str) -> Option<bool> {
    with_parties(|m| {
        m.values().find_map(|p| {
            let id = p.by_token(token)?;
            p.guests.iter().find(|g| g.id == id).map(|g| g.viewer())
        })
    })
}

/// A guest let in by a knock over the hub who left the hub before ever connecting (13.1.10): its
/// seat is given back now instead of after the resume window, so it holds no place (a retry is
/// not told the room is full) and the host sees no one who never came. A guest who connected
/// once keeps the window to come back. Returns whether one was let go.
pub(crate) fn release_unconnected(token: &str) -> bool {
    let now = Instant::now();
    let done = with_parties(|m| {
        for p in m.values_mut() {
            let Some(id) = p.by_token(token) else {
                continue;
            };
            let never = p
                .guests
                .iter()
                .any(|g| g.id == id && g.conn.is_none() && !g.ever_attached);
            if !never {
                return None;
            }
            let fx = p.leave(id, "left", now);
            return Some((p.console.clone(), fx));
        }
        None
    });
    match done {
        Some((console, fx)) => {
            apply(&console, fx);
            crate::join_net::lobby::changed();
            true
        }
        None => false,
    }
}

/// The engine's runtime, kept when a room opens ([`open_party`]).
static RUNTIME: Mutex<Option<tokio::runtime::Handle>> = Mutex::new(None);

/// A room opened on this runtime: what the room decides on a thread of its own is started here.
pub(crate) fn keep_runtime() {
    if let Ok(h) = tokio::runtime::Handle::try_current() {
        *RUNTIME.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
    }
}

/// The runtime the room's own tasks start on: this thread's, else the one the room opened on.
/// What the helper says of a guest's controller (a user picked that is the host's or another
/// player's, [`on_link_event`]) arrives on the controllers' own thread, which has none: the
/// controller closed there to undo the pick was then never made again, its player stayed
/// "picking" with no controller and no end, and nobody behind them got a turn.
fn runtime() -> Option<tokio::runtime::Handle> {
    tokio::runtime::Handle::try_current().ok().or_else(|| {
        RUNTIME
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
    })
}

/// The session's controller is guest `id`'s, as the room said a moment ago. What the room says is
/// decided under its lock and done after it, so by now the guest may be out (removed, the room
/// closed): then the controller is let go again, unless a later guest already has it. Without
/// this, a claim that lost that race to the room closing stayed for the rest of the session, with
/// nothing left to undo it, and the host's own controller did nothing.
pub(crate) fn claim_seat(console: &str, id: u64) {
    crate::room_rp::guest_seat(console, Some(id));
    let theirs = with_party(&host_key(console), |p| {
        p.guests.iter().any(|g| g.id == id && g.on_seat())
    })
    .unwrap_or(false);
    if !theirs {
        crate::room_rp::drop_guest_seat(console, id);
    }
}

/// Nobody has the session's controller, as the room said a moment ago: let go, unless a guest
/// got it since (a friend let in between the room's look and this): then it is theirs, now, and
/// not only at the room's next look.
fn free_seat(console: &str) {
    crate::room_rp::guest_seat(console, None);
    let on = with_party(&host_key(console), |p| {
        p.guests.iter().find(|g| g.on_seat()).map(|g| g.id)
    })
    .flatten();
    if let Some(id) = on {
        claim_seat(console, id);
    }
}

fn apply(console: &str, fx: Vec<Effect>) {
    for e in fx {
        match e {
            Effect::Say(tx, out) => {
                let _ = tx.try_send(out);
            }
            Effect::Link(c) => link::send(console, c),
            Effect::Log(s) => crate::log_at!(Info, "together", "{s}"),
            Effect::SeatPad(id, state) => crate::room_rp::push_guest_pad(console, id, state),
            Effect::Seat(None) => free_seat(console),
            Effect::Seat(Some(id)) => claim_seat(console, id),
            Effect::OwnerPad(id, state) => to_owner_pad(console, id, state),
            Effect::Owner(guest) => crate::room_rp::owner_seat(console, guest),
            // (The quick play tests' rooms have no pad to make; a runtime another test keeps would
            // try, and let the player go.)
            Effect::Remake(id, seat) => {
                match runtime().filter(|_| !cfg!(test) || !console.starts_with("10.88.")) {
                    Some(h) => {
                        h.spawn(quickplay::remake_pad(console.to_string(), id, seat));
                    }
                    None => {
                        // Nothing can make it: not left "being made" (that keeps the picking turn
                        // theirs, with no end, and everyone behind them waiting).
                        with_party(&host_key(console), |p| {
                            if let Some(g) = p.guest_mut(id) {
                                g.qp.remaking = false;
                            }
                        });
                    }
                }
            }
            Effect::AutoPick(id) => {
                if let Some(h) = runtime() {
                    h.spawn(quickplay::run_script(console.to_string(), id));
                }
            }
            Effect::Role(id, viewer, talk, player) => {
                crate::join_comms::set_role(console, id, viewer, talk, player)
            }
            Effect::Played {
                name,
                tag,
                came,
                played_s,
                friend,
                game,
            } => {
                if let Some(f) = friend {
                    crate::join_friends::played(&f, game.as_deref());
                }
                let at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0)
                    .saturating_sub(played_s);
                crate::join_history::played(&name, tag.as_deref(), came, at, played_s);
            }
            Effect::MoveOff(id) => match runtime() {
                Some(h) => {
                    h.spawn(move_off_seat(console.to_string(), id));
                }
                None => {
                    // No runtime here: the guest waits for their next resume to be moved.
                    with_party(&host_key(console), |p| {
                        if let Some(g) = p.guest_mut(id) {
                            if g.seat_move == SeatMove::Running {
                                g.seat_move = SeatMove::Wanted;
                            }
                        }
                    });
                }
            },
        }
    }
}

/// Why the host's stream ended while a room was open (13.1.13): the host's card says it and
/// offers "Restart with the same settings" (`stream_end` in GET /api/join).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamEnd {
    pub(crate) at: Instant,
    /// A player's pad most likely took the host's profile just before (the PS5 stops Remote Play
    /// when that happens): blamed at the end, or a pick of it seen on a pad lately.
    pub(crate) host_pick: bool,
    pub(crate) player: Option<u8>,
    pub(crate) name: Option<String>,
    /// No pick of the host's profile, but this player's PS press reached the PS4 just before.
    pub(crate) ps_player: Option<u8>,
}

/// A pick of the host's profile seen on a pad this long before the end counts as its reason.
const END_PICK_RECENT: Duration = Duration::from_secs(15);
/// A room closed because its host's stream did not come back is remembered this long: its card
/// and its code (the room opened again on that console gets it back).
pub(crate) const END_KEPT: Duration = Duration::from_secs(30 * 60);

/// The last stream end of each console whose room closed waiting for its host (by
/// [`host_key`]): the end (None: not known), the room's code, when the room closed.
type LastEnd = (Option<StreamEnd>, Option<String>, Instant);
static LAST_END: Mutex<Option<HashMap<String, LastEnd>>> = Mutex::new(None);

fn remember_end(console: &str, end: Option<StreamEnd>, code: Option<String>, now: Instant) {
    LAST_END
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(host_key(console), (end, code, now));
}

/// The host played again, or closed the room: nothing to offer any more.
pub(crate) fn forget_end(console: &str) {
    if let Some(m) = LAST_END.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&host_key(console));
    }
}

/// The remembered end of `console`'s closed room, while [`END_KEPT`] lasts.
fn last_end(console: &str, now: Instant) -> Option<LastEnd> {
    let mut g = LAST_END.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.as_mut()?;
    let k = host_key(console);
    if m.get(&k)
        .is_some_and(|(_, _, at)| now.saturating_duration_since(*at) >= END_KEPT)
    {
        m.remove(&k);
    }
    m.get(&k).cloned()
}

/// The code of `console`'s room that closed waiting for its host (fresh): a room opened there
/// again gets it back, so players rejoin with the code they have. Taken once.
fn take_end_code(console: &str, now: Instant) -> Option<String> {
    let (end, code, at) = last_end(console, now)?;
    let code = code?;
    LAST_END
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(host_key(console), (end, None, at));
    Some(code)
}

/// Restarts of one console's stream the host may ask for ("Restart with the same settings"), at
/// most, per [`RESTARTS_WINDOW`].
const RESTARTS_MAX: usize = 6;
const RESTARTS_WINDOW: Duration = Duration::from_secs(10 * 60);
static RESTARTS: Mutex<Option<HashMap<String, VecDeque<Instant>>>> = Mutex::new(None);

/// The host's "Restart with the same settings" (13.1.13; the engine never restarts a stream by
/// itself any more): starts the stream on `console` again as the last session there was (size,
/// rate, codec, paired user: [`crate::room_rp::restart_for_friends`]), at most
/// [`RESTARTS_MAX`] times in [`RESTARTS_WINDOW`]. The room stays (or reopens with its code, see
/// [`StreamEnd`]). The new session's id, or why not (`too_many`, `running`, `no_start`,
/// `no_keys`). Logged either way.
pub(crate) fn restart_host(
    console: &str,
    bitrate_kbps: Option<u32>,
    now: Instant,
) -> Result<Option<u64>, &'static str> {
    let allowed = {
        let mut g = RESTARTS.lock().unwrap_or_else(|e| e.into_inner());
        let q = g
            .get_or_insert_with(HashMap::new)
            .entry(host_key(console))
            .or_default();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) >= RESTARTS_WINDOW)
        {
            q.pop_front();
        }
        let ok = q.len() < RESTARTS_MAX;
        if ok {
            q.push_back(now);
        }
        ok
    };
    if !allowed {
        crate::log_at!(
            Info,
            "together",
            "join: the host asked to restart the stream on {console}; not again ({RESTARTS_MAX} restarts in {} min already)",
            RESTARTS_WINDOW.as_secs() / 60
        );
        return Err("too_many");
    }
    let r = crate::room_rp::restart_for_friends(console, bitrate_kbps);
    match r {
        Ok(s) => crate::log_at!(
            Info,
            "together",
            "join: the host asked to restart the stream on {console} with the same settings: started{}",
            s.map_or(String::new(), |s| format!(" (session {s})"))
        ),
        Err(why) => crate::log_at!(
            Info,
            "together",
            "join: the host asked to restart the stream on {console}; it could not start ({why})"
        ),
    }
    r
}

/// `stream_end` for the host's views: why, which player, how long ago, the room's code, whether
/// the room is still open (it waits [`HOST_RESTART_WINDOW`] for the host).
fn end_json(e: &StreamEnd, code: Option<&str>, room_open: bool, now: Instant) -> serde_json::Value {
    serde_json::json!({
        "reason": if e.host_pick { "host_pick" } else { "ended" },
        "player": e.player,
        "name": e.name,
        "s": now.saturating_duration_since(e.at).as_secs(),
        "code": code,
        "room_open": room_open,
    })
}

/// `stream_end` of `console` (GET /api/join): the open room's while its host is away, else the
/// closed one's while it is kept and no stream runs there. Null otherwise.
pub(crate) fn stream_end_json(console: &str, now: Instant) -> serde_json::Value {
    let open = with_party(&host_key(console), |p| {
        p.host_gone.and(p.ended.clone()).map(|e| {
            let code = p.room_code.clone();
            end_json(&e, code.as_deref(), true, now)
        })
    });
    match open {
        Some(v) => v.unwrap_or(serde_json::Value::Null),
        None => {
            if session_of(console).is_some() {
                return serde_json::Value::Null;
            }
            match last_end(console, now) {
                Some((Some(e), code, _)) => end_json(&e, code.as_deref(), false, now),
                _ => serde_json::Value::Null,
            }
        }
    }
}

impl Party {
    /// Why the host's stream ended now: a player blamed for taking the host's user
    /// ([`Party::blame_pick`]), or a pick of it seen on a pad under [`END_PICK_RECENT`] ago.
    fn why_ended(&self, now: Instant) -> StreamEnd {
        let blamed = self.guests.iter().find(|g| g.active() && g.took_host);
        let seen = self
            .picks
            .host_fix_at
            .is_some_and(|t| now.saturating_duration_since(t) < END_PICK_RECENT);
        let who = blamed.or_else(|| {
            seen.then(|| {
                self.guests
                    .iter()
                    .filter(|g| g.active() && g.qp.last_wrong.is_some_and(|(_, h)| h))
                    .max_by_key(|g| g.qp.last_wrong.map(|(t, _)| t))
            })
            .flatten()
        });
        let host_pick = blamed.is_some() || seen;
        let ps_player = (!host_pick)
            .then(|| {
                self.guests
                    .iter()
                    .filter(|g| {
                        g.active()
                            && g.ps_sent_at
                                .is_some_and(|t| now.saturating_duration_since(t) < END_PICK_RECENT)
                    })
                    .max_by_key(|g| g.ps_sent_at)
                    .map(|g| g.player)
            })
            .flatten();
        StreamEnd {
            at: now,
            host_pick,
            player: who.map(|g| g.player),
            name: who.map(|g| g.name.clone()),
            ps_player,
        }
    }
}

/// The host's side needs the stream's controller now (their picture came back on): the guest on
/// it gives it back at once ([`Party::give_back_seat`]) instead of at the next look.
pub(crate) fn seat_needed(console: &str, why: &str) {
    let fx = with_party(&host_key(console), |p| p.give_back_seat(why)).unwrap_or_default();
    apply(console, fx);
}

/// What a move off the stream's controller tries next.
enum SeatStep {
    /// The guest is out (or no longer moving): nothing to do.
    Done,
    /// No helper pad is free for them.
    NoPad,
    /// Make Player `n`'s pad with this owner token.
    Try(u8, String),
}

/// A guest leaves the stream's controller for a helper pad of their own (the lowest free player,
/// skipping busy slots): the console asks them who they are, as for any guest. With none free,
/// or the helper unable, they are let go with `seat_taken` (unless their page or app knows viewers:
/// then they watch, the PS4's case with no pad to give). True when they have a pad, or watch, now.
async fn move_off_seat(console: String, id: u64) -> bool {
    let key = host_key(&console);
    let mut tried = Vec::new();
    loop {
        let step = with_party(&key, |p| {
            let free = p.free_player(&tried);
            let Some(g) = p.guest_mut(id).filter(|g| g.active()) else {
                return SeatStep::Done;
            };
            if g.seat_move != SeatMove::Running {
                return SeatStep::Done;
            }
            match free {
                // Taken now, so a guest let in meanwhile does not get the same one.
                Some(n) => {
                    g.player = n;
                    SeatStep::Try(n, g.pad_token.clone())
                }
                None => SeatStep::NoPad,
            }
        })
        .unwrap_or(SeatStep::Done);
        let (player, token) = match step {
            SeatStep::Done => return false,
            SeatStep::NoPad => break,
            SeatStep::Try(n, t) => (n, t),
        };
        // Their user if they have one, else nobody on the pad: they pick on the TV in turn.
        let seat = assigned_seat(&key, id, player);
        let r = open_slot(&console, player, &token, seat.as_ref()).await;
        if r == link::OpenResult::Busy {
            tried.push(player);
            continue;
        }
        if !r.is_ok() {
            break;
        }
        let ok = with_party(&key, |p| {
            p.guest_mut(id)
                .filter(|g| g.active() && g.seat_move == SeatMove::Running)
                .map(|g| {
                    g.slot_open = true;
                    g.pad_made(&r, Some(seat.clone()));
                    g.seat_move = SeatMove::No;
                })
        })
        .flatten()
        .is_some();
        if !ok {
            // Out while the pad was made: nobody will close it later.
            link::send(
                &console,
                link::Cmd::Close {
                    slot: player,
                    token,
                },
            );
            return false;
        }
        crate::log_at!(
            Info,
            "together",
            "join: the guest who had the stream's controller on {console} is Player {player} now"
        );
        return true;
    }
    let now = Instant::now();
    // No pad to give (always on a PS4, which has only the session's controller): one whose page
    // or app knows viewers watches, while the room has a viewer's place for them.
    let watching = with_party(&key, |p| {
        let room = p.viewers_in() < usize::from(p.viewers_max());
        let g = p.guest_mut(id).filter(|g| {
            g.active()
                && g.seat_move == SeatMove::Running
                && g.meta.caps.iter().any(|c| c == "viewers")
        })?;
        if !room {
            return None;
        }
        Some(watch_again(g, now))
    })
    .flatten();
    if let Some(fx) = watching {
        apply(&console, fx);
        crate::log_at!(
            Info,
            "together",
            "join: no pad for the guest who had the stream's controller on {console}: guest {id} watches"
        );
        return true;
    }
    let fx = with_party(&key, |p| {
        if let Some(g) = p.guest_mut(id).filter(|g| g.active()) {
            g.player = STREAM_SEAT; // the place they had, on the host's list
        }
        p.leave(id, "seat_taken", now)
    })
    .unwrap_or_default();
    apply(&console, fx);
    crate::log_at!(
        Info,
        "together",
        "join: no pad was free for the guest who had the stream's controller on {console}: let go"
    );
    false
}

/// A guest off the stream's controller (already let go of) watches, no pad made: their role,
/// their socket told.
fn watch_again(g: &mut Guest, now: Instant) -> Vec<Effect> {
    let mut fx = Vec::new();
    g.player = 0;
    g.playing = true;
    g.cross_guard = false;
    g.seat_move = SeatMove::No;
    g.pause = None;
    g.watch_since = Some(now);
    g.stats.watch.paused.store(false, Ordering::Relaxed);
    g.stats.watch.on.store(true, Ordering::Relaxed);
    if let Some(c) = &g.conn {
        fx.push(Effect::Say(
            c.tx.clone(),
            Out::Text(serde_json::json!({
                "role": {"role": "viewer", "player": 0, "was": STREAM_SEAT},
                "viewer": g.viewer_json(),
            })),
        ));
    }
    fx.push(Effect::Role(g.id, true, g.may_talk, None));
    fx
}

// ── Seams: the host's session and the helper ─────────────────────────────────────────────────────

#[cfg(test)]
static FAKE_LIVE: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// The host's running session on `console`.
fn session_of(console: &str) -> Option<u64> {
    #[cfg(test)]
    {
        let g = FAKE_LIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = g.as_ref() {
            if let Some(v) = m.get(&host_key(console)) {
                return Some(*v).filter(|&s| s != 0);
            }
        }
    }
    crate::room_rp::live_session(console)
}

#[cfg(test)]
static FAKE_SEAT_TAKEN: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

/// The stream's controller on `console` is still free on the host's side (a guest may keep it).
fn seat_kept(console: &str) -> bool {
    #[cfg(test)]
    {
        let g = FAKE_SEAT_TAKEN.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|s| s.contains(&host_key(console))) {
            return false;
        }
        // A faked session number with no stand-in session behind it: nobody on the host's side.
        // With room_rp's stand-in, its page and phones decide, as a real session's do.
        if FAKE_LIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|m| m.contains_key(&host_key(console)))
            && !crate::room_rp::test_live::running_for(console)
        {
            return true;
        }
    }
    crate::room_rp::stream_seat_kept(console)
}

/// What the stream's controller rumbles goes to the guest who has it.
pub(crate) fn stream_rumble(console: &str, left: u8, right: u8) {
    let key = host_key(console);
    let fx = with_party(&key, |p| {
        p.guests
            .iter()
            .find(|g| g.active() && g.player == STREAM_SEAT)
            .and_then(|g| g.conn.as_ref())
            .map(|c| {
                vec![Effect::Say(
                    c.tx.clone(),
                    Out::Text(serde_json::json!({"rumble": [left, right]})),
                )]
            })
            .unwrap_or_default()
    });
    apply(console, fx.unwrap_or_default());
}

/// Whether the console's helper has Play Together: `Ok(false)` for an older helper.
pub(crate) fn helper_has_vpad(console: &str) -> anyhow::Result<bool> {
    Ok(link::port_for(console).status(console)?.is_some())
}

/// Asks `console`'s helper whether it has guest controllers (`vpad.status`), unless it was asked
/// in the last [`vpad::PADS_KNOWN_FOR`]; the answer is kept for [`vpad::has_pads`]. A helper that
/// cannot be reached changes nothing: one that never answered counts as having none (the
/// one-controller rules hold), one that had them has them still.
pub(crate) async fn ask_pads(console: &str) {
    // A test asks its fake helper every time, and has none without one.
    #[cfg(test)]
    if !link::has_test_port(console) {
        vpad::remember_pads(console, false);
        return;
    }
    #[cfg(not(test))]
    if !vpad::pads_due(console) {
        return;
    }
    let c = console.to_string();
    let known = vpad::has_pads(console);
    let yes = match tokio::task::spawn_blocking(move || link::port_for(&c).status(&c)).await {
        Ok(Ok(v)) => v.is_some(),
        Ok(Err(e)) => {
            crate::log_at!(
                Debug,
                "together",
                "join: the helper on {console} did not say whether it has guest controllers: {e}"
            );
            known
        }
        Err(_) => known,
    };
    if yes != known {
        crate::log_at!(
            Info,
            "together",
            "join: the helper on {console} {} guest controllers",
            if yes { "has" } else { "has no" }
        );
    }
    vpad::remember_pads(console, yes);
    // With pads of their own, a player can be given a user of the PS4: who they are.
    #[cfg(not(test))]
    if yes {
        let c = console.to_string();
        if let Ok(Ok(users)) =
            tokio::task::spawn_blocking(move || link::port_for(&c).users(&c)).await
        {
            users_seen(console, &users);
        }
    }
}

// ── Link events (from the helper link) ───────────────────────────────────────────────────────────

fn on_link_event(console: &str, ev: link::Event) {
    let key = host_key(console);
    let now = Instant::now();
    let fx = with_party(&key, |p| match ev {
        link::Event::Output { slot, out } => p
            .guests
            .iter()
            .find(|g| g.active() && g.player == slot)
            .and_then(|g| g.conn.as_ref())
            .map(|c| {
                vec![Effect::Say(
                    c.tx.clone(),
                    Out::Text(serde_json::json!({"rumble": out.motors, "light": out.color})),
                )]
            })
            .unwrap_or_default(),
        link::Event::Reopened { slot, seat } => {
            p.reopened(slot, &seat);
            match seat {
                link::OpenResult::Unseated(note) => vec![Effect::Log(format!(
                    "join: Player {slot}'s pad was made again without the chosen profile ({note}): the console asks who they are"
                ))],
                link::OpenResult::Seated(_) => Vec::new(),
                _ => vec![Effect::Log(format!(
                    "join: Player {slot}'s pad was made again: the console asks who they are, PS works until they pick"
                ))],
            }
        }
        link::Event::Seen {
            slot,
            user,
            made_for,
            seen_ms,
        } => p.seen_on_pad(slot, user, made_for, seen_ms, now),
        link::Event::Owner { slot, user } => {
            // The console says someone picked a user on this pad: they are playing (PS & Create
            // go to the block rule, ✕ needs no move first). Seen only for a user other than the
            // one the pad was made for; a pick of a user in use was undone first (Seen).
            match p.guests.iter_mut().find(|g| g.active() && g.player == slot) {
                Some(g) if !g.playing => {
                    g.playing = true;
                    g.picked_at = Some(now);
                    g.cross_guard = false;
                    vec![Effect::Log(format!(
                        "join: Player {slot} picked a user on the TV (the helper read user {})",
                        user.map(|u| format!("{u:#010x}")).unwrap_or_else(|| "?".into())
                    ))]
                }
                _ => Vec::new(),
            }
        }
        link::Event::Io {
            slot,
            taken,
            refused,
            err,
        } => {
            let Some(g) = p
                .guests
                .iter_mut()
                .find(|g| g.active() && g.player == slot)
            else {
                return Vec::new();
            };
            let first_refusal = refused > 0 && g.trace.refused == 0;
            let first_taken = taken > 0 && g.trace.taken == 0 && refused == 0;
            let was_refused = g.trace.input_refused();
            g.trace.counts(taken, refused);
            let now_refused = g.trace.input_refused();
            if err.is_some() {
                g.trace.err = err;
            }
            let errno = err.map(|e| format!(" (errno {e})")).unwrap_or_default();
            if now_refused && !was_refused {
                vec![Effect::Log(format!(
                    "join: the PS4 keeps refusing Player {slot}'s controller{errno}: told to them and the host ({taken} states taken, {refused} refused)"
                ))]
            } else if was_refused && !now_refused {
                vec![Effect::Log(format!(
                    "join: the PS4 takes Player {slot}'s controller input again ({taken} states taken, {refused} refused)"
                ))]
            } else if first_refusal {
                vec![Effect::Log(format!(
                    "join: the PS4 refused Player {slot}'s controller input{errno}: their presses do nothing on the TV ({taken} states taken, {refused} refused)"
                ))]
            } else if first_taken {
                vec![Effect::Log(format!(
                    "join: the PS4 took Player {slot}'s first controller input"
                ))]
            } else if refused > 0 {
                vec![Effect::Log(format!(
                    "join: Player {slot}'s controller input: {taken} states taken, {refused} refused by the PS4{errno}"
                ))]
            } else {
                Vec::new()
            }
        }
        link::Event::Lost { slot } => {
            let id = p
                .guests
                .iter()
                .find(|g| g.active() && g.player == slot)
                .map(|g| g.id);
            match id {
                Some(id) => {
                    if let Some(g) = p.guest_mut(id) {
                        g.slot_open = false; // the helper no longer has it for us
                    }
                    p.leave(id, "lost", now)
                }
                None => Vec::new(),
            }
        }
    })
    .unwrap_or_default();
    apply(console, fx);
}

// ── Watching each open Play Together ─────────────────────────────────────────────────────────────

fn spawn_watch(key: String) {
    tokio::spawn(async move {
        let mut t = tokio::time::interval(WATCH_EVERY);
        t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            t.tick().await;
            let console = match with_party(&key, |p| p.console.clone()) {
                Some(c) => c,
                None => return,
            };
            let live = session_of(&console);
            let seat_kept = seat_kept(&console);
            let owner_kept = crate::room_rp::stream_seat_kept_for_owner(&console);
            let now = Instant::now();
            let r = with_parties(|m| {
                let p = m.get_mut(&key)?;
                p.owner_seat_kept = owner_kept;
                let (mut fx, mut keep) = p.tick_seat(now, live, seat_kept);
                // "Play from another device" with no Play Room: gone with the device, and so are
                // the other controllers beside it.
                if keep && p.private && !p.self_device_in() {
                    fx.extend(p.close(now));
                    keep = false;
                }
                if !keep {
                    m.remove(&key);
                }
                Some((fx, keep))
            });
            let Some((fx, keep)) = r else { return };
            apply(&console, fx);
            if !keep {
                crate::join_comms::room_closed(&console);
                return;
            }
            keep_companion(&key, &console, now);
            keep_front_user(&key, &console, now);
        }
    });
}

/// While a guest picks a user on the TV (connected, on a pad of their own, nothing chosen for
/// them), the console's user in front is looked up every [`FRONT_USER_EVERY`]: the user the
/// host's stream plays as, which "Who's using this controller?" lists too. Its name goes in that
/// guest's status (`host_user`) so their page can say not to pick it.
fn keep_front_user(key: &str, console: &str, now: Instant) {
    // PS4Upload Play's host screens offer ending and loosening actions only to the stream's user
    // (`session.user`): kept known while the TV app is paired, too.
    let app = crate::play_app::is_paired(console);
    let due = with_party(key, |p| {
        let picking = p
            .guests
            .iter()
            .any(|g| g.active() && !g.playing && g.conn.is_some() && g.player != STREAM_SEAT);
        let due = (picking || app)
            && p.host_gone.is_none()
            && p.front_at
                .is_none_or(|t| now.duration_since(t) >= FRONT_USER_EVERY);
        if due {
            p.front_at = Some(now);
        }
        due
    })
    .unwrap_or(false);
    if !due {
        return;
    }
    let (k, c) = (key.to_string(), console.to_string());
    tokio::spawn(async move {
        let c2 = c.clone();
        let r = tokio::task::spawn_blocking(move || link::port_for(&c2).users(&c2)).await;
        // Not asked again before FRONT_USER_EVERY either way; an unanswered look keeps the last name.
        let Ok(Ok(users)) = r else { return };
        let front = users
            .iter()
            .find(|u| u.foreground)
            .map(|u| u.name.clone())
            .filter(|n| !n.is_empty());
        let front_id = users.iter().find(|u| u.foreground).map(|u| u.id);
        // Quick Play: the signed-in users tell a Quick Play guest from a profile, and a free one
        // left by an earlier player; the one in front is the host's when the host chose none.
        users_seen(&c, &users);
        with_party(&k, |p| {
            p.front_user = front;
            if front_id.is_some() {
                p.picks.front_id = front_id;
            }
        });
    });
}

/// How often an open Play Together with a profile chosen keeps the helper's companion up (each
/// ask lasts the helper a minute).
const COMPANION_EVERY: Duration = Duration::from_secs(20);

/// While Play Together is open on `console` and the host chose a profile for a guest's player,
/// the helper's companion is kept up, so a guest's pad is seated the moment it is made instead of
/// after the companion's cold start (~0.7 s, too late: the console asks within milliseconds).
/// Started when Play Together opens (or a profile is chosen), then every [`COMPANION_EVERY`].
fn keep_companion(key: &str, console: &str, now: Instant) {
    // Every player plays in a user the host gives them: the companion is kept up from the start.
    let due = with_party(key, |p| {
        let due = p
            .companion_at
            .is_none_or(|t| now.duration_since(t) >= COMPANION_EVERY);
        if due {
            p.companion_at = Some(now);
        }
        due
    })
    .unwrap_or(false);
    if !due {
        return;
    }
    let (k, c) = (key.to_string(), console.to_string());
    tokio::spawn(async move {
        let c2 = c.clone();
        let r = tokio::task::spawn_blocking(move || link::port_for(&c2).companion(&c2)).await;
        let state = match r {
            Ok(Ok(Some(a))) if a.ok => a.companion,
            // A helper without the heartbeat (older) or without Play Together.
            Ok(Ok(_)) => "old_helper".to_string(),
            _ => "unreachable".to_string(),
        };
        companion_seen(&k, &c, state).await;
    });
}

/// The helper's companion on `console` is `state` now. Strangers waiting for a profile are seated
/// when it comes up ("running"): a profile chosen while it was still starting could not be given
/// then (the bind needs it), and nothing else asks again.
async fn companion_seen(key: &str, console: &str, state: String) {
    let changed = with_party(key, |p| {
        let changed = p.companion.as_deref() != Some(state.as_str());
        p.companion = Some(state.clone());
        changed
    })
    .unwrap_or(false);
    if !changed {
        return;
    }
    crate::log_at!(
        Info,
        "together",
        "join: the helper's pad-binding companion on {console}: {state}"
    );
    if state == "running" {
        seat_waiting(console).await;
    }
}

// ── Guest socket ─────────────────────────────────────────────────────────────────────────────────

/// Sockets per address per minute: what a socket costs before it has said who it is.
pub(crate) struct ConnectLimit(Mutex<Option<HashMap<IpAddr, VecDeque<Instant>>>>);

impl ConnectLimit {
    pub(crate) const fn new() -> Self {
        ConnectLimit(Mutex::new(None))
    }

    /// One more socket from `ip`, unless it has had `limit` this minute.
    pub(crate) fn allow(&self, ip: IpAddr, limit: usize, now: Instant) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        let minute = Duration::from_secs(60);
        m.retain(|_, q| {
            while q.front().is_some_and(|t| now.duration_since(*t) >= minute) {
                q.pop_front();
            }
            !q.is_empty()
        });
        let q = m.entry(limit_key(ip)).or_default();
        if q.len() >= limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// What one sender is for the limit: an IPv4 address, or an IPv6 /64 (one home or phone gets a
/// whole /64 and may pick any address in it, so counting addresses would count nothing). An
/// IPv4-mapped IPv6 address is its IPv4 one.
pub(crate) fn limit_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(a) if a.is_loopback() => ip,
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let s = a.segments();
                IpAddr::V6(std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
            }
        },
        IpAddr::V4(_) => ip,
    }
}

/// This address's limit: this computer has the host API anyway.
pub(crate) fn connects_per_min(ip: IpAddr) -> usize {
    if ip.is_loopback() {
        LOOPBACK_CONNECTS_PER_MIN
    } else {
        CONNECTS_PER_MIN
    }
}

static CONNECTS: ConnectLimit = ConnectLimit::new();

/// A guest on a flaky link reconnects every 4 s or so, and each try counted against the limit
/// would lock them out of the place the engine is keeping for them.
fn holds_a_place(ip: IpAddr) -> bool {
    with_parties(|m| {
        m.values().any(|p| {
            p.guests
                .iter()
                .any(|g| g.active() && g.ip.map(limit_key) == Some(limit_key(ip)))
        })
    })
}

/// At most [`CONNECTS_PER_MIN`] guest sockets per address per minute (this computer itself, or an
/// address with a guest in the game, [`LOOPBACK_CONNECTS_PER_MIN`]).
pub(crate) fn connect_allowed(ip: IpAddr, now: Instant) -> bool {
    // The tests' guest sockets all come from 127.0.0.1 into this one table, from tests running
    // side by side in one process: there it would count every test's sockets against each
    // other's minute. The tests of the limit itself use tables of their own.
    if cfg!(test) && ip.is_loopback() {
        return true;
    }
    connect_allowed_in(&CONNECTS, ip, now)
}

fn connect_allowed_in(table: &ConnectLimit, ip: IpAddr, now: Instant) -> bool {
    let limit = if holds_a_place(ip) {
        LOOPBACK_CONNECTS_PER_MIN
    } else {
        connects_per_min(ip)
    };
    table.allow(ip, limit, now)
}

/// `GET /api/join/ws`: a guest's socket (reached from the LAN; the socket checks the invite or
/// the resume token itself).
pub async fn ws(
    upgrade: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
) -> Response {
    // Upgrades per client on a gentle bucket first (crate::public_limit), then the per-minute
    // tries.
    if let Some(r) = crate::public_limit::GUEST_WS.gate(peer.ip()) {
        return r;
    }
    if !connect_allowed(peer.ip(), Instant::now()) {
        // Slow down, with Retry-After (our pages and apps wait it out silently).
        return crate::public_limit::slow_down(20);
    }
    let ip = peer.ip();
    upgrade
        .max_message_size(GUEST_MSG_MAX)
        .max_frame_size(GUEST_MSG_MAX)
        .on_upgrade(move |s| guest_session(s, ip))
}

/// Signalling sockets (`/api/join/signal`) per address per minute: an app guest opens one for
/// each way it tries (the home network, Tailscale) on every connect, kept apart from the guest
/// sockets' own limit.
static SIGNALS: ConnectLimit = ConnectLimit::new();
const SIGNALS_PER_MIN: usize = 30;

/// `room` is the internet room of an open Play Together here that still wants it.
pub(crate) fn internet_room_open(room: &str) -> bool {
    let keys: Vec<String> = with_parties(|m| {
        m.iter()
            .filter(|(_, p)| p.internet.as_ref().is_some_and(|r| r.id() == room))
            .map(|(k, _)| k.clone())
            .collect()
    });
    keys.iter().any(|k| internet_wanted(k))
}

/// `GET /api/join/signal`: an internet invite's signalling straight to this engine, for a guest
/// that reaches it on the home network or over Tailscale (join_net/local_signal.rs), and a share's
/// for a friend whose app can't reach the hub. The hub's guest protocol, for this engine's own
/// rooms only; the connection it sets up is the same one,
/// checked by the guest against the link's fingerprint.
pub async fn signal(
    upgrade: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
) -> Response {
    let ip = peer.ip();
    let limit = if ip.is_loopback() {
        LOOPBACK_CONNECTS_PER_MIN
    } else {
        SIGNALS_PER_MIN
    };
    if !SIGNALS.allow(ip, limit, Instant::now()) {
        // Slow down, with Retry-After (our pages and apps wait it out silently).
        return crate::public_limit::slow_down(20);
    }
    upgrade
        .max_message_size(crate::join_net::local_signal::FRAME_MAX)
        .max_frame_size(crate::join_net::local_signal::FRAME_MAX)
        .on_upgrade(move |s| {
            crate::join_net::local_signal::session(
                s,
                ip,
                internet_room_open,
                together_open,
                crate::share::signals,
            )
        })
}

#[derive(serde::Deserialize)]
pub struct RelayQuery {
    url: String,
}

/// What `/api/join/relay` may pass a socket to, and the largest message the guest's side sends
/// through: another engine's guest socket, or its signalling socket (an offer is several KiB).
pub(crate) fn relay_target(url: &str) -> Option<(String, usize)> {
    crate::pad_link::lan_ws_target(url, "api/join/ws")
        .map(|t| (t, GUEST_MSG_MAX))
        .or_else(|| {
            crate::pad_link::lan_ws_target(url, "api/join/signal")
                .map(|t| (t, crate::join_net::local_signal::FRAME_MAX))
        })
}

/// `GET /api/join/relay?url=ws://<host engine>:<port>/api/join/ws` (this computer only): an app
/// joining a friend's Play Together talks to its own engine (an app page may not open a plain
/// `ws://` to another machine), which passes the socket through unchanged. Only another engine's
/// `/api/join/ws`, or its `/api/join/signal` (an internet invite signalled without the hub), on a
/// private address.
pub async fn relay(
    upgrade: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<RelayQuery>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    // Said on the socket: a page's WebSocket cannot read the body of a refused upgrade.
    let Some((target, max)) = relay_target(&q.url) else {
        return upgrade.on_upgrade(|mut s| async move {
            let _ = s.send(refused("address")).await;
        });
    };
    // What the guest sends is held to a guest socket's limit (a signalling one's: the hub's); the
    // host's pictures coming back are read by the relay's own client socket, which keeps its
    // large one.
    upgrade
        .max_message_size(max)
        .max_frame_size(max)
        .on_upgrade(move |s| async move { crate::pad_link::relay_to(s, &target).await })
}

/// `GET /api/join/bridge`: PS4Upload Play on a console (a native app, no WebRTC) joins a friend's
/// Play Together over the internet through this engine: it sends the invite link's room and
/// fingerprint, this engine joins the room on the hub as a WebRTC guest, checks the host engine's
/// certificate against the fingerprint, and then passes the guest socket's messages through
/// unchanged (join_net/bridge.rs). Reached from the home network: the console is another
/// machine. It reaches only the hub in the Play Together settings and the engine that answers
/// there, and at most two bridges per address run at once.
pub async fn bridge(
    upgrade: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
) -> Response {
    if let Some(r) = crate::public_limit::APP.gate(peer.ip()) {
        return r;
    }
    crate::join_net::bridge::upgrade(upgrade, peer.ip())
}

/// The guest page (client/vite.join.config.ts), also served by the built-in hub.
pub(crate) const PAGE_HTML: &str = include_str!("join_page.html");

/// `GET /join`: the guest page.
pub async fn page() -> impl IntoResponse {
    Html(PAGE_HTML)
}

fn say(v: serde_json::Value) -> Message {
    Message::Text(v.to_string().into())
}

fn refused(why: &str) -> Message {
    say(serde_json::json!({"stage": "refused", "why": why}))
}

/// What a guest session runs over: the LAN WebSocket (`/api/join/ws`), or an internet guest's
/// WebRTC data channel ([`crate::join_net`]), which carries the same messages. The session sees
/// WebSocket messages either way: text, binary, ping and pong, close.
pub(crate) trait GuestSocket: Send + 'static {
    /// Err when the guest is gone.
    fn send(&mut self, m: Message) -> impl std::future::Future<Output = Result<(), ()>> + Send;
    /// None (or an Err) when the guest is gone.
    fn recv(&mut self) -> impl std::future::Future<Output = Option<Result<Message, ()>>> + Send;
    /// An internet guest's connection, for the host's panel (None on the LAN).
    fn net(&self) -> Option<Arc<crate::join_net::PeerInfo>> {
        None
    }
    /// The session's pictures (`hevc`, at `stream_kbps`) go on an internet guest's RTP video
    /// track, which their page offered ([`Self::send_video`]); false: on this socket with the rest.
    fn video_track(&mut self, _hevc: bool, _stream_kbps: u32) -> bool {
        false
    }
    /// The sound on an Opus audio track beside the video track ([`Self::send_audio`]); false: on
    /// this socket.
    fn audio_track(&mut self) -> bool {
        false
    }
    /// A sound message (`[3][header]`, `[4][index][Opus]`) for the audio track.
    fn send_audio(
        &mut self,
        m: Message,
    ) -> impl std::future::Future<Output = Result<(), ()>> + Send {
        self.send(m)
    }
    /// A picture or the codec header for the video track.
    fn send_video(
        &mut self,
        m: Message,
    ) -> impl std::future::Future<Output = Result<(), ()>> + Send {
        self.send(m)
    }
    /// A knock on the room's lobby (join_net/lobby.rs): the session decides and seats, then ends
    /// with `{"stage": "knocked", "token"}`; the guest plays on its data channel with that token.
    fn knock_only(&self) -> bool {
        false
    }
    /// A knock on the lobby: the console of the room the lobby stood for when the knock came.
    fn lobby_console(&self) -> Option<String> {
        None
    }
    /// The guest's client id in the room's lobby on the hub (limits and blocks key on it).
    fn hub_cid(&self) -> Option<String> {
        self.net()
            .and_then(|n| crate::join_net::lobby::cid_of(&n.room, &n.gid))
    }
    /// A Play Rooms voice bundle (join_voice.rs): on an internet guest's unreliable `voice`
    /// channel when their page opened one, else with the rest (dropped, never waited for, when
    /// that channel is backed up).
    fn send_voice(
        &mut self,
        m: Message,
    ) -> impl std::future::Future<Output = Result<(), ()>> + Send {
        self.send(m)
    }
}

impl GuestSocket for WebSocket {
    /// A socket nothing drains (the phone lost its Wi-Fi) is a guest who is gone.
    async fn send(&mut self, m: Message) -> Result<(), ()> {
        let sent = WebSocket::send(self, m);
        match tokio::time::timeout(crate::room_rp::PEER_SEND_STALL, sent).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(()),
        }
    }
    async fn recv(&mut self) -> Option<Result<Message, ()>> {
        WebSocket::recv(self).await.map(|r| r.map_err(|_| ()))
    }
}

/// What a guest's app says about itself in its hello (`client`): `kind` ("ps5", "ps4" from
/// PS5Upload Play's PS4 build, which shows H.264 only and says `caps.hevc` false, …), `app`
/// ("play"), `v` (its version) and what it can do (`caps`). Everything optional and checked:
/// short words only, unknown keys ignored, anything else as if not said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClientInfo {
    kind: Option<String>,
    app: Option<String>,
    v: Option<String>,
    /// Decodes HEVC / HEVC Main10 (None: not said).
    hevc: Option<bool>,
    main10: Option<bool>,
    /// Pad frames carry libScePad's button bits ([`parse_pad`]).
    raw_pad: bool,
    /// Takes timed video (kind 7, `[7][u64 BE engine µs][AU]`), and its pongs carry `engine_us`.
    timing: bool,
}

/// A word an app may say about itself: 1-24 of `[A-Za-z0-9._-]`.
fn client_word(v: Option<&serde_json::Value>) -> Option<String> {
    let w = v?.as_str()?;
    (!w.is_empty()
        && w.len() <= 24
        && w.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    .then(|| w.to_string())
}

impl ClientInfo {
    /// The hello's `client` (anything that is not an object says nothing).
    fn from_hello(v: Option<&serde_json::Value>) -> ClientInfo {
        let Some(o) = v.and_then(|v| v.as_object()) else {
            return ClientInfo::default();
        };
        let caps = o.get("caps").and_then(|c| c.as_object());
        let cap = |k: &str| caps.and_then(|c| c.get(k)).and_then(|x| x.as_bool());
        ClientInfo {
            kind: client_word(o.get("kind")),
            app: client_word(o.get("app")),
            v: client_word(o.get("v")),
            hevc: cap("hevc"),
            main10: cap("main10"),
            raw_pad: cap("raw_pad").unwrap_or(false),
            timing: cap("timing").unwrap_or(false),
        }
    }

    /// Why this guest may not show the session's picture (`codec`: "h264", "h265" or
    /// "h265_hdr"): "hevc" (it said it cannot decode HEVC), "main10" (not HEVC Main10, the HDR
    /// stream's), or None. Said to the guest and the host; nobody is refused for it.
    fn codec_warning(&self, codec: Option<&str>) -> Option<&'static str> {
        match codec {
            Some("h265") | Some("h265_hdr") if self.hevc == Some(false) => Some("hevc"),
            Some("h265_hdr") if self.main10 == Some(false) => Some("main10"),
            _ => None,
        }
    }
}

/// The session's codec on `console` ("h264", "h265", "h265_hdr"), or None.
fn live_codec(console: &str) -> Option<&'static str> {
    crate::room_rp::live_video(console).map(|(c, _)| c)
}

/// The stream's codec on `console` as a room's card and preview say it: "h264" or "hevc" (HDR
/// too); None without a session. PS5Upload Play on a PS4 decodes H.264 only.
pub(crate) fn codec_word(console: &str) -> Option<&'static str> {
    live_codec(console).map(|c| if c == "h264" { "h264" } else { "hevc" })
}

/// A guest's codec warning now: from the session's codec while there is one (the host may have
/// switched it to H.264 since they came), else the one they were told when they came.
fn codec_warning_now(g: &Guest, codec: Option<&'static str>) -> Option<&'static str> {
    match codec {
        Some(_) => g.client.codec_warning(codec),
        None => g.codec_warning,
    }
}

/// Why a stranger waits for a profile on `console`'s `player` (the host guest view's `wait_why`).
fn wait_why(g: &Guest) -> &'static str {
    if g.assigned.is_some() {
        "not_seated"
    } else {
        "none"
    }
}

#[derive(serde::Deserialize, Default)]
struct Hello {
    #[serde(default)]
    invite: Option<String>,
    #[serde(default)]
    resume: Option<String>,
    /// The invite's short code, typed or from a nearby app's presence (always asks the host).
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    name: Option<String>,
    /// The guest's app ([`ClientInfo`]); read leniently, never a reason to refuse the hello.
    #[serde(default)]
    client: Option<serde_json::Value>,
    /// Asks for a friend pass once let in (join_friends.rs): "joined" then carries `friend`.
    #[serde(default)]
    remember: bool,
    /// A friend pass: asks to play again (join_friends.rs), also with Play Together closed.
    #[serde(default)]
    again: Option<String>,
    /// A friend pass shown only to say who this is (13.0.2): beside an invite, a code or a
    /// nearby ask. Never a way in and never a reason to refuse; the host's ask then says
    /// "Played with you before".
    #[serde(default)]
    pass: Option<String>,
    /// The guest app's waiting room on the hub, `{"room", "hub"}` (join_friends.rs).
    #[serde(default)]
    inbox: Option<serde_json::Value>,
    /// Play Rooms: the guest device's random id (its tag, "Sam · 4F2A"; blocks key on its hash).
    #[serde(default)]
    device: Option<serde_json::Value>,
    /// Play Rooms: the guest's rooms protocol (absent: 1, a 12.6 page or app) and capabilities.
    #[serde(default)]
    proto: Option<serde_json::Value>,
    #[serde(default)]
    caps: Option<serde_json::Value>,
    /// Play Rooms: a knock from the home network or Tailscale, `{"via": "rooms" | "friends" |
    /// "nearby" | "again", "password"?}` (the password in the clear: this socket never leaves the
    /// home network or the tailnet; over the hub it is sealed, join_net/lobby.rs).
    #[serde(default)]
    knock: Option<serde_json::Value>,
    /// Many controllers on one PS5: false when this socket carries no picture or sound (the first
    /// player's socket of that PS5 does); pads, status, rumble and light still flow.
    #[serde(default)]
    media: Option<bool>,
    /// Many controllers on one PS5: the resume token of a player already in from the same PS5. It
    /// proves the device, so no invite or code is needed; the host is asked unless they let that
    /// PS5's players in (`decide` `allow: "group"`).
    #[serde(default)]
    group: Option<String>,
    /// `"viewer"`: asks to watch, not to play (13.0.8). The same door as a player's (the invite,
    /// the password, the friends rule, the host's answer), a viewer's place. Anything else, or
    /// none (every older page and app): a player. Read only from a new guest's hello: a resume
    /// keeps the role the room gave, and no later message changes it.
    #[serde(default)]
    role: Option<String>,
    /// "Play from another device" (0.0.21, [`self_play::seat`]): `{"k"}` (a code's one-time
    /// key) or `{"d", "p"}` (a remembered device and its proof).
    #[serde(default, rename = "self")]
    self_play: Option<serde_json::Value>,
}

impl Hello {
    /// The rooms protocol it says (None: protocol 1).
    fn proto(&self) -> Option<u32> {
        self.proto
            .as_ref()
            .and_then(|v| v.as_u64())
            .filter(|p| (1..=999).contains(p))
            .map(|p| p as u32)
    }

    fn caps(&self) -> Vec<String> {
        self.caps
            .as_ref()
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str())
                    .filter(|c| {
                        c.len() <= 16
                            && c.bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    })
                    .take(32)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn knock_field(&self, k: &str) -> Option<String> {
        self.knock
            .as_ref()?
            .get(k)?
            .as_str()
            .map(|s| s.chars().take(80).collect())
    }
}

#[derive(serde::Deserialize)]
struct HelloMsg {
    hello: Hello,
}

/// A guest's name as they gave it: printable, short. Empty when they gave none: the host's own
/// app says "Friend" in its language.
fn clean_name(n: Option<&str>) -> String {
    let n: String = n
        .unwrap_or("")
        .chars()
        // No hidden direction marks either: a name must read as it is typed (not as the host's).
        .filter(|c| !c.is_control() && !crate::join_chat::invisible(*c))
        .take(32)
        .collect();
    n.trim().to_string()
}

async fn read_hello<S: GuestSocket>(socket: &mut S) -> Option<Hello> {
    let deadline = tokio::time::sleep(HELLO_WAIT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return None,
            m = socket.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    return serde_json::from_str::<HelloMsg>(t.as_str()).ok().map(|h| h.hello);
                }
                // nothing binary comes before the hello (pad frames start once in)
                Some(Ok(Message::Binary(_))) => return None,
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return None,
                _ => {}
            },
        }
    }
}

/// The guest's `{"knock": "sealed", "blob"}` after a challenge (None: anything else, or nothing in
/// time).
async fn read_sealed<S: GuestSocket>(socket: &mut S) -> Option<String> {
    let deadline = tokio::time::sleep(HELLO_WAIT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return None,
            m = socket.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    let v: serde_json::Value = serde_json::from_str(t.as_str()).ok()?;
                    if v.get("knock").and_then(|k| k.as_str()) != Some("sealed") {
                        return None;
                    }
                    return v
                        .get("blob")
                        .and_then(|b| b.as_str())
                        .filter(|b| b.len() <= crate::room_seal::BLOB_MAX * 2)
                        .map(str::to_string);
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return None,
                _ => {}
            },
        }
    }
}

/// Waits for the socket to close (or anything that ends it), for selects that only need that.
async fn closed<S: GuestSocket>(socket: &mut S) {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
            _ => {}
        }
    }
}

/// How a new guest came: the link's key, the short code, or nothing (they saw Play Together in
/// the mesh presence). Every one of them asks the host.
enum Entry {
    Key(String),
    Code(String),
    Nearby,
    /// A friend pass (join_friends.rs): the console it was for.
    Again(String),
    /// Many controllers: another player of a PS5 already in (its console and that player's id).
    Group(String, u64),
    /// A knock from a room's card (the lobby on the hub, or Rooms / Friends on this network): the
    /// console of the room the engine's one lobby stands for (`room_api::lobby_console`).
    Lobby(String),
}

/// A knock from a room's card: on the hub's lobby, or a hello that says it came from Rooms or
/// Friends. Not the mesh presence's Nearby join.
fn lobby_knock<S: GuestSocket>(socket: &S, hello: &Hello) -> bool {
    use crate::join_room::Via;
    socket.knock_only()
        || matches!(
            hello.knock_field("via").as_deref().and_then(Via::from_word),
            Some(Via::Rooms | Via::Friends)
        )
}

/// A knock's room code (13.1.10: the room was found on the hub by it) against the code of
/// `console`'s room (kept while it is open, [`Party::invite_code`]). A wrong or old one (or none, from a knock that said it had one) is
/// refused `code` with the tries left; too many wrong ones (with wrong passwords) `locked_out`.
fn lobby_code(
    console: &str,
    given: &str,
    who: &crate::join_room::Who,
    now: Instant,
) -> Result<(), Admit> {
    use crate::join_room::PwCheck;
    let current = with_party(&host_key(console), |p| p.invite_code()).flatten();
    match crate::join_room::check_code(given, current.as_deref(), who, now) {
        PwCheck::Ok | PwCheck::NotNeeded => Ok(()),
        PwCheck::LockedOut(s) => Err(Admit::RefusedWith(
            crate::join_room::Refusal::LockedOut(s).json(),
        )),
        PwCheck::Wrong(left) => Err(Admit::RefusedWith(
            serde_json::json!({"stage": "refused", "why": "code", "tries_left": left}),
        )),
        PwCheck::Missing => Err(Admit::Refused("code")),
    }
}

/// The ways a guest let in through the lobby can reach this engine directly (13.1.10), best
/// first, as the invite links name them: `lan`, its address on the home network toward
/// `console` (`ip:port`, the address the room's LAN socket and links use), and `ts`, its
/// Tailscale address when it has one. Empty when the port guests use is not known yet.
pub(crate) fn lobby_ways(console: &str) -> serde_json::Value {
    let port = with_party(&host_key(console), |p| p.reach.port).unwrap_or(0);
    let mut v = serde_json::json!({});
    if port == 0 {
        return v;
    }
    let (ips, ts) = crate::pad_link::reach_ips(Some(console));
    if let Some(ip) = ips.iter().find(|ip| Some(**ip) != ts) {
        v["lan"] = std::net::SocketAddr::new(*ip, port).to_string().into();
    }
    if let Some(ip) = ts.filter(|t| ips.contains(t)) {
        v["ts"] = std::net::SocketAddr::new(ip, port).to_string().into();
    }
    v
}

static WRONG_CODES: Mutex<Option<HashMap<IpAddr, VecDeque<Instant>>>> = Mutex::new(None);

fn recent(q: &mut VecDeque<Instant>, now: Instant) {
    while q
        .front()
        .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
    {
        q.pop_front();
    }
}

/// The address may try a short code (fewer than [`WRONG_CODES_PER_MIN`] wrong ones this minute).
fn code_tries_left(ip: IpAddr, now: Instant) -> bool {
    if ip.is_loopback() {
        return true; // this computer has the host API anyway
    }
    let mut g = WRONG_CODES.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    m.retain(|_, q| {
        recent(q, now);
        !q.is_empty()
    });
    // One home's IPv6 addresses count as one, as for the sockets' own limit.
    m.get(&limit_key(ip))
        .is_none_or(|q| q.len() < WRONG_CODES_PER_MIN)
}

fn code_wrong(ip: IpAddr, now: Instant) {
    let mut g = WRONG_CODES.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashMap::new)
        .entry(limit_key(ip))
        .or_default()
        .push_back(now);
}

/// Where a guest token or invite leads.
pub(crate) enum Admit {
    /// A guest coming back: their console and id.
    Resume(String, u64),
    Refused(&'static str),
    /// A refusal with more than its word (Play Rooms: `full` with `allowed`/`in`, `password`
    /// with `tries_left`, `name_taken` with `suggest`, …).
    RefusedWith(serde_json::Value),
    /// A new guest allowed in: console and id.
    New(String, u64),
}

/// Guest sockets so far: how the log tells one from another before it is a guest (never by its
/// address or the name it gave: a bug report is posted in public).
static GUEST_SOCKETS: AtomicU64 = AtomicU64::new(1);

/// Whether a `{"leave": …}` is among the messages a closing socket had already delivered. Reads
/// at most 64 of them and waits at most 100 ms in all.
async fn said_leave<S: GuestSocket>(socket: &mut S) -> bool {
    let until = tokio::time::Instant::now() + Duration::from_millis(100);
    for _ in 0..64 {
        match tokio::time::timeout_at(until, socket.recv()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let leaves = serde_json::from_str::<serde_json::Value>(t.as_str())
                    .ok()
                    .is_some_and(|v| v.get("leave").is_some_and(|l| !l.is_null()));
                if leaves {
                    return true;
                }
            }
            Ok(Some(Ok(_))) => {}
            _ => return false,
        }
    }
    false
}

pub(crate) async fn guest_session<S: GuestSocket>(mut socket: S, ip: IpAddr) {
    let Some(hello) = read_hello(&mut socket).await else {
        let _ = socket.send(refused("hello")).await;
        return;
    };
    let name = crate::join_room::guest_name(&clean_name(hello.name.as_deref()));
    let client = ClientInfo::from_hello(hello.client.as_ref());
    let tag = crate::join_room::device_tag(hello.device.as_ref().and_then(|d| d.as_str()));
    let mut meta = Meta {
        via: None,
        tag: tag.as_ref().map(|t| t.0.clone()),
        proto: hello.proto(),
        caps: hello.caps(),
        password_ok: None,
        rtt_hint: None,
        who: crate::join_room::Who {
            tag_sha256: tag.map(|t| t.1),
            addr: Some(ip),
            cid: socket.hub_cid(),
        },
        group: None,
        group_stranger: false,
        own: socket.net().is_none() && own_device(&client, ip),
        me: false,
        friend: None,
        proof: None,
        like_friend: None,
        opened_for_ask: false,
        // (Another controller of a PS5 already in is a player: `group` is about controllers.)
        viewer: hello.role.as_deref() == Some("viewer")
            && hello.group.as_deref().is_none_or(str::is_empty),
        code: false,
        // Only seat_owner makes this, from the host's own link.
        owner: false,
        // Only self_play::seat makes these, from a code or a remembered device.
        self_play: false,
        self_device: None,
    };
    // Many controllers: this socket carries no picture or sound (the first player's does).
    let media = hello.media != Some(false);
    let mut knock_password = hello.knock_field("password");
    // A knock that needs the room password and didn't say it: the password sealed to the room
    // key (PS5Upload Play, the secure page), `{"knock": "challenge", "c", "pk"}` → `{"knock":
    // "sealed", "blob"}` (room_seal.rs; no hub id on this socket).
    let knock_via = hello
        .knock_field("via")
        .and_then(|v| crate::join_room::Via::from_word(&v));
    if knock_password.is_none()
        && !socket.knock_only()
        && knock_via.is_some_and(|v| v.needs_password())
        && crate::join_room::has_password()
    {
        let Some(c) = crate::room_seal::challenge() else {
            let _ = socket.send(refused("closed")).await;
            return;
        };
        let pk = crate::join_room::with_secrets(|s| s.key.public()).unwrap_or_default();
        if socket
            .send(say(
                serde_json::json!({"knock": "challenge", "c": c, "pk": pk}),
            ))
            .await
            .is_err()
        {
            return;
        }
        match read_sealed(&mut socket).await {
            Some(blob) => {
                knock_password = crate::join_room::with_secrets(|s| s.key.open(&blob, "", &c))
                    .flatten()
                    .map(|x| x.secret)
                    // A blob that doesn't open counts as a wrong password.
                    .or_else(|| Some("\u{0}".to_string()));
            }
            None => return,
        }
    }
    let t0 = Instant::now();
    let sock = GUEST_SOCKETS.fetch_add(1, Ordering::Relaxed);
    // What the guest came with, never the credential itself.
    crate::log_at!(
        Debug,
        "together",
        "join: guest socket {sock} ({}) says hello: resume={} invite={} code={} app={}/{} caps={:?}",
        if socket.net().is_some() {
            "internet"
        } else {
            "LAN"
        },
        hello.resume.as_deref().is_some_and(|t| !t.is_empty()),
        hello.invite.as_deref().is_some_and(|k| !k.is_empty()),
        hello.code.as_deref().is_some_and(|c| !c.trim().is_empty()),
        client.kind.as_deref().unwrap_or("-"),
        client.app.as_deref().unwrap_or("-"),
        (client.hevc, client.main10, client.raw_pad, client.timing),
    );
    let mut admit = None;
    if let Some(tok) = hello.resume.as_deref().filter(|t| !t.is_empty()) {
        admit = resume(&mut socket, tok).await;
        if admit.is_none() {
            return; // the socket closed while waiting
        }
        if matches!(admit, Some(Admit::Refused("expired")))
            && (hello.invite.is_some() || hello.code.is_some())
        {
            admit = None; // their spot is gone, but the invite may still let them in again
        }
    }
    // "Play from another device" (0.0.21): a code's one-time key or a remembered device's
    // proof, checked by the engine; nothing else makes it. This engine's lasting room on the hub
    // takes nothing else (but a guest coming back with its token).
    if admit.is_none() && !socket.knock_only() {
        if let Some(ask) = hello.self_play.as_ref() {
            match self_play::seat(&mut socket, ip, ask, &name, meta.clone()).await {
                Some(a) => admit = Some(a),
                None => return,
            }
        } else if socket
            .net()
            .is_some_and(|n| self_play::is_self_room(&n.room))
        {
            let _ = socket.send(refused("key")).await;
            return;
        }
    }
    // "Play as me": the host's own private link. Only its key makes that role: never an invite,
    // a code, a knock, a pass or a word in the hello.
    if admit.is_none() && !socket.knock_only() && hello.group.as_deref().is_none_or(str::is_empty) {
        if let Some(k) = hello.invite.as_deref().filter(|k| !k.is_empty()) {
            if let Some((pkey, console)) = owner_room(k) {
                match seat_owner(&mut socket, &pkey, &console, k, &name, meta.clone()).await {
                    Some(a) => admit = Some(a),
                    None => return,
                }
            }
        }
    }
    // Nothing to show is enough only on the home network (the LAN socket, or the engine's own
    // signalling): a guest in an internet invite's room got there with a link, and the link's key
    // is what a New link or a lapsed invite takes back. Without this an old link still reached
    // the host's "wants to play" prompt, under whatever name its holder chose.
    let near = socket
        .net()
        .is_none_or(|n| crate::join_net::local_signal::is_home_room(&n.room));
    // A friend pass (join_friends.rs) and the app's waiting room: only from a guest on the home
    // network or Tailscale (the LAN socket), never an internet room's.
    let inbox = if socket.net().is_none() {
        crate::join_friends::inbox_from_hello(hello.inbox.as_ref())
    } else {
        None
    };
    let again = hello
        .again
        .as_deref()
        .filter(|p| !p.is_empty() && admit.is_none());
    // A pass shown to say who this is (`pass`, or `again` beside an invite or a code, which is
    // then the way in): the host is asked as for anyone coming that way, and the ask says they
    // played here before. Not counted as an ask, never a refusal, and no second pass is made.
    let with_invite = hello.invite.as_deref().is_some_and(|k| !k.is_empty())
        || hello.code.as_deref().is_some_and(|c| !c.trim().is_empty());
    let shown = hello
        .pass
        .as_deref()
        .or(again.filter(|_| with_invite))
        .filter(|p| !p.is_empty() && admit.is_none() && hello.group.is_none());
    if let Some(k) = shown.and_then(crate::join_friends::identify) {
        meta.friend = Some(k.id);
        meta.proof = Some(k.proof);
    }
    let mut name = name;
    let mut again_refused = None;
    // Many controllers: another player of a PS5 already in, proven by that player's token.
    let group = hello
        .group
        .as_deref()
        .filter(|t| !t.is_empty() && admit.is_none());
    let entry = match (hello.invite.as_deref(), hello.code.as_deref(), again) {
        _ if group.is_some() => match group.and_then(group_leader) {
            Some((console, leader)) => Some(Entry::Group(console, leader)),
            None => {
                // That player is gone (left, or their place ran out): nothing to play beside.
                again_refused = Some("expired");
                None
            }
        },
        (Some(k), ..) if !k.is_empty() => Some(Entry::Key(k.to_string())),
        (_, Some(c), _) if !c.trim().is_empty() => Some(Entry::Code(normalize_code(c))),
        (_, _, Some(pass)) => match crate::join_friends::again(pass, inbox.clone(), Instant::now())
        {
            Ok(k) => {
                if name.is_empty() {
                    name = k.name;
                }
                meta.friend = Some(k.id);
                meta.proof = Some(k.proof);
                Some(Entry::Again(k.console))
            }
            Err(crate::join_friends::AgainErr::SlowDown) => {
                again_refused = Some("slow_down");
                None
            }
            Err(crate::join_friends::AgainErr::Unknown) => {
                again_refused = Some("friend");
                None
            }
        },
        // A knock from a room's card (the hub's lobby, or Rooms / Friends on this network): the
        // lobby's room, whichever other console hosts on this engine too.
        _ if hello.resume.is_none() && near && lobby_knock(&socket, &hello) => {
            match socket.lobby_console().or_else(room_api::lobby_console) {
                Some(c) => Some(Entry::Lobby(c)),
                None => {
                    again_refused = Some("closed");
                    None
                }
            }
        }
        // a "Playing nearby" join (the mesh presence): no credential, the host decides
        _ if hello.resume.is_none() && near => Some(Entry::Nearby),
        _ => None,
    };
    let by_again = matches!(entry, Some(Entry::Again(_)));
    let admit = match admit {
        Some(a) => a,
        None => match entry {
            Some(Entry::Again(console)) => {
                // Play Together closed while the console is being played: opened for this ask,
                // and closed again unless the host lets them in.
                let opened = with_room(&host_key(&console), |_| ()).is_none()
                    && session_of(&console).is_some()
                    && open_party_for(&console, true).await.is_ok();
                if opened {
                    crate::log_at!(
                        Info,
                        "together",
                        "join: Play Together opened on {console} for a friend who asks again"
                    );
                }
                meta.via = Some(crate::join_room::Via::Again);
                meta.opened_for_ask = opened;
                let r = ask(
                    &mut socket,
                    Entry::Again(console.clone()),
                    &name,
                    &client,
                    ip,
                    meta.clone(),
                    knock_password.clone(),
                )
                .await;
                // (By the last of the asks, whichever of them opened it; not once the host opened
                // the room themselves.)
                if !matches!(r, Some(Admit::New(..)))
                    && with_party(&host_key(&console), |p| {
                        p.for_ask && p.guests_in() + p.viewers_in() == 0 && p.pending.is_empty()
                    })
                    .unwrap_or(false)
                {
                    close_party(&console);
                }
                match r {
                    Some(a) => a,
                    None => return,
                }
            }
            Some(e) => {
                let over_hub = socket.knock_only();
                meta.via = Some(match &e {
                    Entry::Nearby | Entry::Lobby(_) => {
                        knock_way(hello.knock_field("via").as_deref(), over_hub)
                    }
                    Entry::Again(_) => crate::join_room::Via::Again,
                    Entry::Group(..) => crate::join_room::Via::Group,
                    Entry::Key(_) | Entry::Code(_) => crate::join_room::Via::Invite,
                });
                // "Friends" said over the hub proves nothing (anyone who ever played here, strangers
                // from Rooms included, holds the lobby id): treated as a stranger for the host's
                // identity (never Player 1 or the host's profile, PS & Create blocked). Play again
                // (a friend pass) is the proven way.
                if over_hub && meta.via == Some(crate::join_room::Via::Friends) {
                    meta.group_stranger = true;
                }
                // A knock on a room found by its code (13.1.10): the code first, then everything
                // else as for any knock. Without one, as before.
                let code = match (&e, hello.knock_field("code")) {
                    (Entry::Lobby(console), Some(c)) => {
                        Some(lobby_code(console, &c, &meta.who, Instant::now()))
                    }
                    _ => None,
                };
                let refused = match code {
                    Some(Err(a)) => Some(a),
                    Some(Ok(())) => {
                        meta.code = true;
                        None
                    }
                    None => None,
                };
                match refused {
                    Some(a) => a,
                    None => match ask(
                        &mut socket,
                        e,
                        &name,
                        &client,
                        ip,
                        meta.clone(),
                        knock_password.clone(),
                    )
                    .await
                    {
                        Some(a) => a,
                        None => return,
                    },
                }
            }
            None => Admit::Refused(again_refused.unwrap_or("key")),
        },
    };
    let ms = t0.elapsed().as_millis();
    let (console, id) = match admit {
        Admit::RefusedWith(mut v) => {
            crate::log_at!(
                Debug,
                "together",
                "join: guest socket {sock} refused: {} after {ms} ms",
                v["why"].as_str().unwrap_or("?")
            );
            // Asked to watch: the refusal says so (`full` then counts the viewers' places).
            if meta.viewer {
                v["role"] = "viewer".into();
            }
            let _ = socket.send(say(v)).await;
            return;
        }
        Admit::Refused(why) => {
            crate::log_at!(
                Debug,
                "together",
                "join: guest socket {sock} refused: {why} after {ms} ms"
            );
            let m = if meta.viewer {
                say(serde_json::json!({"stage": "refused", "why": why, "role": "viewer"}))
            } else {
                refused(why)
            };
            let _ = socket.send(m).await;
            return;
        }
        Admit::Resume(c, id) => {
            crate::log_at!(
                Debug,
                "together",
                "join: guest socket {sock} resumed as guest {id} on {c} after {ms} ms"
            );
            (c, id)
        }
        Admit::New(c, id) => {
            crate::log_at!(
                Debug,
                "together",
                "join: guest socket {sock} let in as guest {id} on {c} after {ms} ms"
            );
            (c, id)
        }
    };
    // A guest let in who asked for a pass (and did not come with one) gets one for next time:
    // never a stranger from the public Rooms list (or one playing beside one), whom the host let
    // in for this game only. The pass's id stays on the guest: a remove or block takes it back.
    let key = host_key(&console);
    // (stranger, already holds a pass for this console's room: the one they showed, a viewer)
    let (stranger, holds, viewer) = with_party(&key, |p| {
        p.guests
            .iter()
            .find(|g| g.id == id)
            .map_or((true, false, false), |g| {
                // (The host on their own device is nobody's friend: no pass.)
                (
                    g.meta.stranger(),
                    g.meta.friend.is_some(),
                    g.viewer() || g.meta.owner,
                )
            })
    })
    .unwrap_or((true, false, false));
    // Never for someone let in to watch: a pass says "played here before" and, with "People
    // you've played with get in without asking", would seat them as a player next time.
    let friend =
        (hello.remember && !by_again && !holds && hello.resume.is_none() && !stranger && !viewer)
            .then(|| crate::join_friends::issue(&console, &name, inbox))
            .flatten()
            .map(|(fid, pass)| {
                with_party(&key, |p| {
                    if let Some(g) = p.guest_mut(id) {
                        g.meta.friend = Some(fid);
                    }
                });
                pass
            });
    if friend.is_some() {
        crate::join_net::lobby::changed();
    }
    // A knock on the lobby: seated and waiting for its data channel (the resume window), which
    // says hello with this token.
    if socket.knock_only() {
        let token = with_party(&host_key(&console), |p| {
            p.guests
                .iter()
                .find(|g| g.id == id && g.active())
                .map(|g| (g.token.clone(), g.viewer()))
        })
        .flatten();
        let v = match token {
            Some((t, viewer)) => {
                let mut v = serde_json::json!({"stage": "knocked", "token": t, "friend": friend});
                // Let in to watch (only then: older apps read a knock's answer without it).
                if viewer {
                    v["role"] = "viewer".into();
                }
                v
            }
            None => serde_json::json!({"stage": "refused", "why": "closed"}),
        };
        let _ = socket.send(say(v)).await;
        return;
    }
    play(socket, console, id, ip, client, friend, media).await;
}

/// The host's own device: this computer itself, or a console whose PS4Upload Play is paired with this
/// engine (the same owner's). Its ask may be answered "It's me" (Player 1).
pub(crate) fn own_device(client: &ClientInfo, ip: IpAddr) -> bool {
    // Behind a container's address rewriting (Docker Desktop: every guest arrives as loopback or
    // 192.168.65.x) loopback says nothing about who asks, so nobody is offered "It's me" by it.
    (ip.is_loopback() && !crate::play_app::container_nat_peer(ip))
        || (matches!(client.kind.as_deref(), Some("ps4" | "ps5"))
            && crate::play_app::is_paired(&crate::play_app::console_of(ip)))
}

/// How a knock without an invite came: the word it says when it is one a knock may say, else
/// Nearby (this home network). A knock over the hub is never from this home network, so it is
/// never Nearby there (that would open a Private room's Nearby path to anyone with the lobby id).
fn knock_way(word: Option<&str>, over_hub: bool) -> crate::join_room::Via {
    use crate::join_room::Via;
    match word.and_then(Via::from_word) {
        Some(v @ (Via::Rooms | Via::Friends)) => v,
        Some(Via::Nearby) | None if !over_hub => Via::Nearby,
        _ if over_hub => Via::Rooms,
        _ => Via::Nearby,
    }
}

/// The group of the player (still in) whose resume token this is: their console and the group's
/// first player's id. Another controller of that PS5 may come along with any player's token from
/// it, so one who joins after the first player left (`release`) still finds the group.
fn group_leader(token: &str) -> Option<(String, u64)> {
    with_parties(|m| m.values().find_map(|p| p.group_by_token(token)))
}

/// A guest coming back with `token`: None when the socket closed while waiting for the host.
async fn resume<S: GuestSocket>(socket: &mut S, token: &str) -> Option<Admit> {
    let found = with_parties(|m| {
        m.iter().find_map(|(k, p)| {
            p.by_token(token)
                .map(|id| (k.clone(), p.console.clone(), id))
        })
    });
    let Some((key, console, id)) = found else {
        crate::log_at!(
            Debug,
            "together",
            "join: a resume matched no guest (expired or never issued)"
        );
        return Some(Admit::Refused("expired"));
    };
    // While the host restarts Play, the guest waits here.
    if with_party(&key, |p| p.host_gone.is_some()).unwrap_or(false) {
        crate::log_at!(
            Debug,
            "together",
            "join: guest {id} resumes on {console}; waiting for the host to play again"
        );
        if socket
            .send(say(
                serde_json::json!({"stage": "waiting", "why": "host_stopped"}),
            ))
            .await
            .is_err()
        {
            return None;
        }
        loop {
            let st = with_party(&key, |p| {
                p.guests.iter().any(|g| g.id == id && g.active()) && p.host_gone.is_some()
            });
            match st {
                None => return Some(Admit::Refused("closed")),
                Some(false) => break,
                Some(true) => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(WATCH_EVERY) => {}
                _ = closed(socket) => return None,
            }
        }
    }
    // Coming back to the stream's controller: only while it is still free on the host's side
    // and the host still allows it (#720); else to a helper pad of their own.
    let kept = seat_kept(&console);
    let mv = with_party(&key, |p| {
        let allowed = p.settings.stream_seat;
        let g = p
            .guests
            .iter_mut()
            .find(|g| g.id == id && g.active() && g.player == STREAM_SEAT)?;
        let start =
            g.seat_move == SeatMove::Wanted || (g.seat_move == SeatMove::No && !(kept && allowed));
        if !start {
            return None;
        }
        let fx = if g.seat_move == SeatMove::No {
            g.seat_input_at = None;
            g.playing = false;
            vec![Effect::SeatPad(id, None), Effect::Seat(None)]
        } else {
            Vec::new()
        };
        g.seat_move = SeatMove::Running;
        Some(fx)
    })
    .flatten();
    if let Some(fx) = mv {
        apply(&console, fx);
        crate::log_at!(
            Debug,
            "together",
            "join: guest {id} resumes on {console}: the stream's controller is the host's, making a pad"
        );
        if !move_off_seat(console.clone(), id).await {
            return Some(Admit::Refused("seat_taken"));
        }
    } else {
        // A move started elsewhere (the tick, the picture coming on) still making their pad: wait
        // for it, so "joined" names the player they end up on, not Player 1.
        for _ in 0..150 {
            let running = with_party(&key, |p| {
                p.guests
                    .iter()
                    .any(|g| g.id == id && g.active() && g.seat_move == SeatMove::Running)
            })
            .unwrap_or(false);
            if !running {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    // "Play as me" has no pad to make again: back on the stream's controller as it was.
    if with_party(&key, |p| {
        p.guests
            .iter()
            .any(|g| g.id == id && g.active() && g.meta.owner)
    })
    .unwrap_or(false)
    {
        return Some(Admit::Resume(console, id));
    }
    let Some((player, token, open, kept, had)) = with_party(&key, |p| {
        p.guests
            .iter()
            .find(|g| g.id == id && g.active())
            // A move off the stream's controller still running makes their pad itself.
            .map(|g| {
                (
                    g.player,
                    g.pad_token.clone(),
                    // (A viewer has no pad to make again: they come back as they were.)
                    g.slot_open || g.seat_move != SeatMove::No || g.viewer(),
                    g.slot_open && g.seat_move == SeatMove::No,
                    g.seat.clone(),
                )
            })
    })
    .flatten() else {
        return Some(Admit::Refused("expired"));
    };
    // Quick Play (13.1.12): their pad is seated in the user they have (the host's choice, or the
    // one they picked), else it has nobody on it and they pick on the TV in turn. Taken back, or
    // stopped after wrong picks: no pad (one they had goes) until the host gives it back.
    let want = assigned_seat(&key, id, player);
    let assigned_only = player != STREAM_SEAT && quickplay::host_given(&key, id);
    let no_pad = player != STREAM_SEAT && quickplay::no_pad(&key, id);
    if no_pad && (!open || kept) {
        if kept {
            link::send(
                &console,
                link::Cmd::Close {
                    slot: player,
                    token: token.clone(),
                },
            );
        }
        with_party(&key, |p| {
            if let Some(g) = p.guest_mut(id).filter(|g| g.active()) {
                g.slot_open = false;
            }
        });
        return Some(Admit::Resume(console, id));
    }
    let rebind = kept && player != STREAM_SEAT && seat_changed(had.as_ref(), want.as_ref());
    if kept && !rebind {
        // The same profile: only its name may be new (it is the one shown).
        with_party(&key, |p| {
            if let Some(g) = p.guest_mut(id).filter(|g| g.active()) {
                g.seat_renamed(want.clone());
            }
        });
    }
    if (!open || rebind) && player != STREAM_SEAT {
        // The pad was removed while the host was away: make it again (the console asks who
        // they are again, unless the host chose a profile). Or seat it in the host's new choice.
        crate::log_at!(
            Debug,
            "together",
            "join: guest {id} resumes on {console}: {} Player {player}'s pad",
            if rebind {
                "seating again"
            } else {
                "making again"
            }
        );
        match open_slot(&console, player, &token, want.as_ref()).await {
            r if r.is_ok() && assigned_only && !matches!(r, link::OpenResult::Seated(_)) => {
                // Not seated (the console would ask them): the pad goes, and they wait.
                link::send(
                    &console,
                    link::Cmd::Close {
                        slot: player,
                        token: token.clone(),
                    },
                );
                with_party(&key, |p| {
                    if let Some(g) = p.guest_mut(id).filter(|g| g.active()) {
                        g.slot_open = false;
                        g.awaits_seat = true;
                    }
                });
            }
            r if r.is_ok() => {
                // Still in? A kick or a loss while the pad was made means nobody will close
                // it later, so it goes now.
                let ok = with_party(&key, |p| {
                    p.guest_mut(id).filter(|g| g.active()).map(|g| {
                        g.slot_open = true;
                        g.awaits_seat = false;
                        g.pad_made(&r, Some(want.clone()));
                    })
                })
                .flatten()
                .is_some();
                if !ok {
                    link::send(
                        &console,
                        link::Cmd::Close {
                            slot: player,
                            token,
                        },
                    );
                    return Some(Admit::Refused("expired"));
                }
            }
            r => {
                let now = Instant::now();
                let fx = with_party(&key, |p| p.leave(id, "lost", now)).unwrap_or_default();
                apply(&console, fx);
                return Some(Admit::Refused(r.why()));
            }
        }
    }
    Some(Admit::Resume(console, id))
}

/// Players waiting for a user on `console` get their pads now that the host gave some: each
/// seated in their own, or still waiting.
///
/// While the helper's companion is known to be anything but running (starting, most often: it
/// comes up some seconds after the first choice) nothing is tried: a pad made now could not be
/// seated and would only go again. [`companion_seen`] calls this again once it runs.
pub(crate) async fn seat_waiting(console: &str) {
    let key = host_key(console);
    let waiting: Vec<(u64, u8, String)> = with_party(&key, |p| {
        if p.companion.as_deref().is_some_and(|c| c != "running") {
            crate::log_at!(
                Info,
                "together",
                "join: guests waiting for a profile on {console} are seated once the helper's companion runs ({})",
                p.companion.as_deref().unwrap_or("-")
            );
            return Vec::new();
        }
        p.guests
            .iter()
            .filter(|g| g.active() && g.awaits_seat)
            .map(|g| (g.id, g.player, g.pad_token.clone()))
            .collect()
    })
    .unwrap_or_default();
    for (id, player, token) in waiting {
        let Some(seat) = assigned_seat(&key, id, player) else {
            continue;
        };
        let r = open_slot(console, player, &token, Some(&seat)).await;
        if !matches!(r, link::OpenResult::Seated(_)) {
            if r.is_ok() {
                link::send(
                    console,
                    link::Cmd::Close {
                        slot: player,
                        token,
                    },
                );
            }
            continue;
        }
        let ok = with_party(&key, |p| {
            p.guest_mut(id).filter(|g| g.active()).map(|g| {
                g.slot_open = true;
                g.awaits_seat = false;
                g.pad_made(&r, Some(Some(seat.clone())));
            })
        })
        .flatten()
        .is_some();
        if !ok {
            link::send(
                console,
                link::Cmd::Close {
                    slot: player,
                    token,
                },
            );
            continue;
        }
        crate::log_at!(
            Info,
            "together",
            "join: Player {player} on {console} plays as the user the host gave them"
        );
    }
}

/// Makes Player `slot`'s pad for `token`, seated in the profile the host chose for that player
/// (if any: [`seat_bind`]). Only the host's choice is ever asked for, and the owner's profile only
/// as the host confirmed it; a seat the helper cannot give leaves the pad to the console's
/// question ([`link::OpenResult::Unseated`]).
async fn open_slot(
    console: &str,
    slot: u8,
    token: &str,
    seat: Option<&SeatProfile>,
) -> link::OpenResult {
    // Only a player's number has a pad (a viewer's 0 and the stream's own controller have none):
    // whatever asked, nothing is made on the console for any other.
    if !(vpad::FIRST_SLOT..=vpad::LAST_SLOT).contains(&slot) {
        return link::OpenResult::Failed("slot".into());
    }
    let (tx, rx) = oneshot::channel();
    let bind = seat.map(seat_bind_of);
    link::send(
        console,
        link::Cmd::Open {
            slot,
            token: token.to_string(),
            bind,
            reply: tx,
        },
    );
    let t0 = Instant::now();
    let r = match tokio::time::timeout(OPEN_WAIT, rx).await {
        Ok(Ok(r)) => r,
        _ => link::OpenResult::Failed("timeout".into()),
    };
    crate::log_at!(
        Debug,
        "together",
        "join: helper pad for Player {slot} on {console}: {r:?} in {} ms",
        t0.elapsed().as_millis()
    );
    match &r {
        link::OpenResult::Seated(_) => crate::log_at!(
            Info,
            "together",
            "join: Player {slot} on {console} plays as the profile the host chose"
        ),
        link::OpenResult::Unseated(note) => crate::log_at!(
            Info,
            "together",
            "join: Player {slot} on {console} could not get the profile the host chose ({note}): the TV asks who they are"
        ),
        _ => {}
    }
    if !r.is_ok() && r != link::OpenResult::Busy {
        // Not ours to play: a pad the link still makes (a slow helper) or has goes again, so it
        // is not kept alive by heartbeats with nobody on it. Only while `token` owns the slot (a
        // busy slot is another owner's).
        link::send(
            console,
            link::Cmd::Close {
                slot,
                token: token.to_string(),
            },
        );
    }
    r
}

// ── The TV notice for an ask ────────────────────────────────────────────────────────────────────

/// Notices on one console's screen per minute at most, however many friends ask.
const NOTICES_PER_MIN: usize = 6;
/// One address's asks are noticed this far apart at most (a friend asking again and again).
const NOTICE_GAP_PER_ADDRESS: Duration = Duration::from_secs(30);

/// When notices went out: per console (the last minute's), and per console and asking address.
#[derive(Default)]
struct NoticeLimit {
    consoles: HashMap<String, VecDeque<Instant>>,
    addresses: HashMap<(String, IpAddr), Instant>,
}

impl NoticeLimit {
    /// One more notice on `console` for an ask from `ip`, unless that is too many.
    fn allow(&mut self, console: &str, ip: IpAddr, now: Instant) -> bool {
        self.addresses
            .retain(|_, t| now.saturating_duration_since(*t) < NOTICE_GAP_PER_ADDRESS);
        if self.addresses.contains_key(&(console.to_string(), ip)) {
            return false;
        }
        self.consoles.retain(|_, q| {
            recent(q, now);
            !q.is_empty()
        });
        let q = self.consoles.entry(console.to_string()).or_default();
        if q.len() >= NOTICES_PER_MIN {
            return false;
        }
        q.push_back(now);
        self.addresses.insert((console.to_string(), ip), now);
        true
    }
}

static NOTICES: Mutex<Option<NoticeLimit>> = Mutex::new(None);

/// The notice's words: who asks, and where to answer. A guest who gave no name is "A friend".
fn ask_notice_text(name: &str, viewer: bool) -> (String, String) {
    let who = if name.is_empty() { "A friend" } else { name };
    (
        if viewer {
            format!("{who} wants to watch Play Together")
        } else {
            format!("{who} wants to join Play Together")
        },
        "Answer in PS4Upload".to_string(),
    )
}

/// A guest asks to play on `console`: a notification on the console's screen too (the host may
/// be in a game, with PS5Upload out of sight). Once per ask, after [`NOTICE_AFTER`] without an answer,
/// within [`NoticeLimit`]; best effort:
/// it never holds up or fails the ask.
fn notice_ask(console: &str, name: &str, ip: IpAddr, viewer: bool) {
    let (title, body) = ask_notice_text(name, viewer);
    send_notice(&NOTICES, console, ip, title, body);
}

/// Viewers' asks for a seat, noticed within limits of their own (an ask to get in a moment
/// before does not hold back the ask for a seat that follows it).
static SEAT_NOTICES: Mutex<Option<NoticeLimit>> = Mutex::new(None);

/// The words for a viewer's ask for a seat on the TV.
fn seat_notice_text(name: &str) -> (String, String) {
    let who = if name.is_empty() { "A friend" } else { name };
    (
        format!("{who} is watching and asks for a seat"),
        "Answer in PS4Upload".to_string(),
    )
}

/// A viewer asks the host for a seat ([`Party::seat_ask`] said yes): a notification on the
/// console's screen too, as for an ask to get in ([`notice_ask`]): the host may be in the game.
/// Once per ask, within the same kind of limits; best effort.
fn notice_seat_ask(console: &str, name: &str, ip: IpAddr) {
    let (title, body) = seat_notice_text(name);
    send_notice(&SEAT_NOTICES, console, ip, title, body);
}

/// One notice on `console`'s screen through its helper (`toast.send`), unless `limits` say too
/// many. Never holds anything up.
fn send_notice(
    limits: &Mutex<Option<NoticeLimit>>,
    console: &str,
    ip: IpAddr,
    title: String,
    body: String,
) {
    let now = Instant::now();
    let ok = limits
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(NoticeLimit::default)
        .allow(&host_key(console), limit_key(ip), now);
    if !ok {
        crate::log_at!(
            Debug,
            "together",
            "join: an ask on {console} is not shown on the TV (too many notices)"
        );
        return;
    }
    let c = console.to_string();
    let Ok(h) = tokio::runtime::Handle::try_current() else {
        return;
    };
    h.spawn_blocking(move || {
        if let Err(e) = link::port_for(&c).toast(&c, &title, &body) {
            crate::log_at!(
                Debug,
                "together",
                "join: the TV notice for an ask on {c} did not go: {e:#}"
            );
        }
    });
}

/// The names a new guest's name must not repeat in the room (design 3.5): the host's, everyone
/// in (the resume window too), everyone asking or on their way in. `me`: the asking device's
/// tag hash (not another controller of a PS5 in): its own place in the resume window (a reload
/// without the token) does not hold its name against it ([`returning_from`]).
fn taken_names(p: &Party, me: Option<&String>) -> Vec<String> {
    let mut v = vec![p.host_name.clone()];
    v.extend(p.front_user.clone());
    v.extend(
        p.guests
            .iter()
            .filter(|g| g.active() && !returning_from(g, me))
            .map(|g| g.name.clone()),
    );
    v.extend(p.pending.iter().map(|a| a.name.clone()));
    v.extend(p.claims.iter().map(|(_, n)| n.clone()));
    v
}

/// `g` is the same device's place, away (its socket gone, the resume window running): the device
/// came back without its token (a reload) and may have its name again.
fn returning_from(g: &Guest, me: Option<&String>) -> bool {
    me.is_some()
        && g.conn.is_none()
        && g.meta.group.is_none()
        && g.meta.who.tag_sha256.as_ref() == me
}

/// A name held by an ask on its way in, from the check until the ask ends (seated, refused or
/// gone): dropped with it.
struct NameClaim {
    key: String,
    id: u64,
}

impl Drop for NameClaim {
    fn drop(&mut self) {
        let id = self.id;
        with_party(&self.key, |p| p.claims.retain(|(c, _)| *c != id));
    }
}

/// The host's device is away: no host page is attached to the console's Remote Play session (the
/// phone slept, the desktop closed), so nobody can answer an ask now. A host who only moved to
/// another screen for a while still gets asks: away counts from [`HOST_AWAY_AFTER`].
fn host_device_away(console: &str) -> bool {
    crate::room_rp::host_away(console).is_some_and(|d| d >= HOST_AWAY_AFTER)
}

/// No host page for this long: the host's device is away (asks answer `host_away`, the room's
/// card is withdrawn).
const HOST_AWAY_AFTER: Duration = Duration::from_secs(5 * 60);

/// A console this computer knows (its own household: its PS4Upload Play is paired here):
/// "trusted household consoles" may get in without asking when the host opted in.
fn household_ps5(client: &ClientInfo, ip: IpAddr) -> bool {
    matches!(client.kind.as_deref(), Some("ps4" | "ps5")) && crate::room_env::is_known_console(ip)
}

/// Asks waiting from one address at most (pending asks don't count against the room size; one
/// per device or pass). Several PS5s and phones of one home share an address: asks that name
/// their device each count as that device's one ask, up to [`PENDING_PER_ADDRESS_DEVICES`] from
/// the address (one place of [`crate::join_room::MAX_PENDING`] stays for another home); asks
/// without a device id (older pages) up to [`PENDING_PER_ADDRESS`].
const PENDING_PER_ADDRESS: usize = 2;
const PENDING_PER_ADDRESS_DEVICES: usize = crate::join_room::MAX_PENDING - 1;

/// Whether one more ask (`meta`, from `ip`) may wait beside `pending`: one per device (another
/// controller of a PS5 already in may ask from that same device), and a few per address, more
/// when each names its device (brothers and sisters on one home connection).
fn may_wait(pending: &[Ask], meta: &Meta, ip: IpAddr) -> bool {
    let tag = meta.who.tag_sha256.as_ref();
    let same_device = meta.group.is_none()
        && tag.is_some()
        && pending
            .iter()
            .any(|a| a.meta.who.tag_sha256.as_ref() == tag);
    if same_device {
        return false;
    }
    if ip.is_loopback() {
        return true;
    }
    let from_address = pending
        .iter()
        .filter(|a| a.meta.who.addr.map(limit_key) == Some(limit_key(ip)))
        .count();
    let cap = if tag.is_some() {
        PENDING_PER_ADDRESS_DEVICES
    } else {
        PENDING_PER_ADDRESS
    };
    from_address < cap
}

/// What an ask came to before the guest is seated.
enum Asked {
    /// Let in (by the host, or an approval): seat them. The host's answer (Allow, AllowGroup, Me).
    In(Decision),
    /// A refusal as the guest gets it.
    Refused(serde_json::Value),
    /// The socket closed while waiting.
    Gone,
}

/// A new guest: checks, the room's rules ([`crate::join_room::gate`]), asks the host when it
/// needs to, then makes their pad. None when the socket closed while asking.
#[allow(clippy::too_many_arguments)]
async fn ask<S: GuestSocket>(
    socket: &mut S,
    entry: Entry,
    name: &str,
    client: &ClientInfo,
    ip: IpAddr,
    mut meta: Meta,
    password: Option<String>,
) -> Option<Admit> {
    let now = Instant::now();
    let rooms_aware = meta.proto.is_some();
    if matches!(entry, Entry::Code(_)) && !code_tries_left(ip, now) {
        return Some(Admit::Refused("slow_down"));
    }
    // Gets in without the host's answer only with a valid pass (Entry::Again is made from nothing
    // else) for a room that was already open: one opened for this ask always asks.
    let friend = matches!(entry, Entry::Again(_)) && !meta.opened_for_ask;
    let found = with_parties(|m| {
        // The host's own private session is no room: nobody asks their way into it, but for
        // another controller of the host's device that plays there.
        let beside = match &entry {
            Entry::Group(_, lead) => Some(*lead),
            _ => None,
        };
        let m: HashMap<&String, &Party> = m.iter().filter(|(_, p)| p.admits(beside)).collect();
        if let Entry::Group(console, _) = &entry {
            return m
                .get(&host_key(console))
                .map(|p| (host_key(console), p.console.clone()))
                .ok_or("expired");
        }
        if let Entry::Again(console) = &entry {
            // Not open (and not opened for it: the console isn't being played).
            return m
                .get(&host_key(console))
                .map(|p| (host_key(console), p.console.clone()))
                .ok_or("not_playing");
        }
        if let Entry::Lobby(console) = &entry {
            // The lobby's room closed since the knock came.
            return m
                .get(&host_key(console))
                .map(|p| (host_key(console), p.console.clone()))
                .ok_or("closed");
        }
        if m.is_empty() {
            return Err("closed");
        }
        if matches!(entry, Entry::Nearby) {
            // only when there is no doubt which: one Play Together open on this engine
            return match m.len() {
                1 => m
                    .iter()
                    .next()
                    .map(|(k, p)| (k.to_string(), p.console.clone()))
                    .ok_or("closed"),
                _ => Err("key"),
            };
        }
        let hit = m
            .iter()
            .find(|(_, p)| match &entry {
                Entry::Key(k) => p.key_ok(k, now),
                Entry::Code(c) => p.code_ok(c, now),
                Entry::Nearby | Entry::Again(_) | Entry::Group(..) | Entry::Lobby(_) => false,
            })
            .map(|(k, p)| (k.to_string(), p.console.clone()));
        if let Some(h) = hit {
            return Ok(h);
        }
        // A link or code this room gave out before (lapsed, or replaced by New link): "expired"
        // (the guest needs a new invite); a code that never was: "code" (typed wrong).
        let (k, c) = match &entry {
            Entry::Key(k) => (Some(k.as_str()), None),
            Entry::Code(c) => (None, Some(c.as_str())),
            _ => (None, None),
        };
        if m.values().any(|p| p.room.was_invite(k, c, now)) {
            return Err("expired");
        }
        Err(if c.is_some() && rooms_aware {
            "code"
        } else {
            "key"
        })
    });
    if matches!(found, Err("code" | "key")) && matches!(entry, Entry::Code(_)) {
        code_wrong(ip, now);
    }
    let (key, console) = match found {
        Ok(v) => v,
        Err(why) => return Some(Admit::Refused(why)),
    };
    let playing = with_party(&key, |p| p.host_gone.is_none()).unwrap_or(false);
    if !playing || session_of(&console).is_none() {
        return Some(Admit::Refused("not_playing"));
    }
    // "Just watch": whoever asked to play comes in to watch (their "joined" says so, as after "Let
    // them watch"). A page or app from before viewers could only play: no seat for it here.
    if !meta.viewer
        && !matches!(entry, Entry::Group(..))
        && with_party(&key, |p| p.watch_only()).unwrap_or(false)
    {
        if !meta.can_watch() {
            return Some(Admit::RefusedWith(
                crate::join_room::Refusal::Full { allowed: 0, in_: 0 }.json(),
            ));
        }
        meta.viewer = true;
    }
    // A player may get a controller of their own when the helper has them (asked at most once
    // a minute); a viewer needs none. Without them they play on the session's controller.
    if !meta.viewer {
        ask_pads(&console).await;
    }
    // Many controllers: beside a player still in; the host may have let that PS5's players in.
    let mut group_ok = false;
    if let Entry::Group(_, leader) = &entry {
        meta.viewer = false;
        // The first player, or (after they left with `release`) whoever of that PS5 still plays.
        let found = with_party(&key, |p| p.group_answer(*leader)).flatten();
        let Some((ok, stranger)) = found else {
            return Some(Admit::Refused("expired"));
        };
        group_ok = ok;
        meta.group = Some(*leader);
        meta.group_stranger = stranger;
    }
    // A name nobody else in the room has (design 3.5). An older page or app can't pick another:
    // it plays as the suggestion.
    let mut name = name.to_string();
    // The same device already asking (a second tab, a retry): told so, not "name taken". Another
    // controller of a PS5 already in asks from that same device, and may.
    let asking = meta.group.is_none()
        && meta.who.tag_sha256.is_some()
        && with_party(&key, |p| {
            p.pending
                .iter()
                .any(|a| a.meta.who.tag_sha256 == meta.who.tag_sha256)
        })
        .unwrap_or(false);
    if asking {
        return Some(Admit::RefusedWith(
            serde_json::json!({"stage": "refused", "why": "already_asking"}),
        ));
    }
    // A device back without its token (a reload) may have its own name again.
    let me = meta.who.tag_sha256.clone().filter(|_| meta.group.is_none());
    let suggestion = with_party(&key, |p| {
        crate::join_names::suggest(
            &name,
            taken_names(p, me.as_ref()).iter().map(String::as_str),
        )
    })
    .flatten();
    if let Some(s) = suggestion {
        if rooms_aware {
            return Some(Admit::RefusedWith(serde_json::json!({
                "stage": "refused", "why": "name_taken", "suggest": s,
                "name_taken": {"suggest": s},
            })));
        }
        name = s;
    }
    // The password, when this way in needs one (off the lock: PBKDF2 takes a moment). On a
    // blocking thread: PBKDF2 and the per-address wait inside would hold a runtime worker, and a
    // few guests knocking at once would stall the WebRTC driver for everyone seated.
    let via = meta.via();
    let pw = {
        let (needed, who) = (via.needs_password(), meta.who.clone());
        let has = needed && crate::join_room::has_password();
        tokio::task::spawn_blocking(move || {
            crate::join_room::check_password(needed, password.as_deref(), &who, now)
        })
        .await
        // A check that never finished never lets anyone past a password.
        .unwrap_or(if has {
            crate::join_room::PwCheck::Missing
        } else {
            crate::join_room::PwCheck::NotNeeded
        })
    };
    meta.password_ok = match pw {
        crate::join_room::PwCheck::Ok => Some(true),
        crate::join_room::PwCheck::Wrong(_) | crate::join_room::PwCheck::LockedOut(_) => {
            Some(false)
        }
        _ => None,
    };
    let household = household_ps5(client, ip);
    let away = host_device_away(&console);
    // A pass is for one console's room: no proof in another's, and it is not this guest's pass
    // here (a remove takes back only a pass of this room; a new one may be given).
    if meta.proof.as_ref().is_some_and(|p| p.console != key) {
        meta.proof = None;
        meta.friend = None;
    }
    // No proof, and a name that reads like a friend's, from a way in where anyone can type a
    // name (Rooms, Friends, Nearby): the host is told. Not for an invite (the host handed it to
    // someone), the host's own device, or another controller of a PS5 already in.
    if meta.proof.is_none()
        && !meta.own
        && matches!(
            via,
            crate::join_room::Via::Rooms
                | crate::join_room::Via::Friends
                | crate::join_room::Via::Nearby
        )
    {
        meta.like_friend = crate::join_friends::named_like(&console, &name);
    }
    let id = next_id();
    let (tx, rx) = oneshot::channel();
    let queued = with_admitting(&key, meta.group, |p| {
        // The name again, under the lock that seats or queues the ask (the check above ran before
        // the password's): two asks at once can't both take one name. The name is then held
        // (`claims`) until this ask ends.
        if let Some(s) = crate::join_names::suggest(
            &name,
            taken_names(p, me.as_ref()).iter().map(String::as_str),
        ) {
            if rooms_aware {
                return Err(serde_json::json!({
                    "stage": "refused", "why": "name_taken", "suggest": s,
                    "name_taken": {"suggest": s},
                }));
            }
            name = s;
        }
        // The same device back without its token (a reload) is replaced by this ask once seated
        // (`seat_guest`): its old place does not make the room full for it. On a PS4 the one
        // player's own reload hit "full" every time.
        let device = meta.who.tag_sha256.clone().filter(|_| meta.group.is_none());
        let coming_back = p
            .guests
            .iter()
            .filter(|g| g.active() && returning_from(g, device.as_ref()))
            .filter(|g| {
                if meta.viewer {
                    g.watching()
                } else {
                    !g.viewer()
                }
            })
            .count();
        let cfg = &p.settings.room;
        let now_room = crate::join_room::RoomNow {
            visibility: cfg.visibility,
            nearby: cfg.nearby,
            locked: p.room.locked,
            approval: if p.for_ask {
                crate::join_room::Approval {
                    friends: false,
                    password: false,
                    household: false,
                }
            } else {
                cfg.approval
            },
            password_set: crate::join_room::has_password(),
            // Someone who asks to watch is counted against the viewers' places, a player against
            // the seats: a room full of players still takes viewers, and the other way round.
            allowed: if meta.viewer {
                p.viewers_max()
            } else {
                p.player_cap()
            },
            guests_in: if meta.viewer {
                p.viewers_in().saturating_sub(coming_back) as u8
            } else {
                p.guests_in().saturating_sub(coming_back) as u8
            },
            pending: p.pending.len(),
            host_away: away,
        };
        let asker = crate::join_room::Asker {
            via,
            blocked: p.room.blocked(&meta.who),
            password: pw,
            // Play again's pass, or one shown beside a link or a code (`meta.proof`, already
            // only for this console's room): a friend on every way in. Never for a room opened
            // for this very ask (the host answers that).
            friend: friend || (meta.proof.is_some() && !meta.opened_for_ask),
            household,
            proto: meta.proto,
            viewer: meta.viewer,
            code: meta.code,
        };
        let r = match crate::join_room::gate(&now_room, &asker) {
            // The host let every player from that PS5 in: nobody has to answer, so neither the
            // host being away nor a queue of other asks stops another controller of it (a full
            // room still does).
            crate::join_room::Gate::Refuse(crate::join_room::Refusal::HostAway) if group_ok => {
                Ok(false)
            }
            crate::join_room::Gate::Refuse(crate::join_room::Refusal::Full { allowed, in_ })
                if group_ok && in_ < allowed =>
            {
                Ok(false)
            }
            crate::join_room::Gate::Refuse(r) => Err(r.json()),
            crate::join_room::Gate::LetIn => Ok(false),
            // The host let every player from that PS5 in (`allow: "group"`).
            crate::join_room::Gate::Ask if group_ok => Ok(false),
            crate::join_room::Gate::Ask => {
                if !may_wait(&p.pending, &meta, ip) {
                    return Err(serde_json::json!({"stage": "refused", "why": "already_asking"}));
                }
                p.pending.push(Ask {
                    id,
                    name: name.clone(),
                    client: client.clone(),
                    answer: tx,
                    meta: meta.clone(),
                });
                Ok(true)
            }
        };
        if r.is_ok() {
            p.claims.push((id, name.clone()));
        }
        r
    })
    .unwrap_or_else(|| Err(serde_json::json!({"stage": "refused", "why": "closed"})));
    // The name stays held until this ask ends (seated, refused, or the guest gone).
    let _claim = queued.is_ok().then(|| NameClaim {
        key: key.clone(),
        id,
    });
    let asks = match queued {
        Err(v) => {
            crate::log_at!(
                Debug,
                "together",
                "join: a guest's ask on {console} ({}) refused: {}",
                via.word(),
                v["why"].as_str().unwrap_or("?")
            );
            return Some(Admit::RefusedWith(v));
        }
        Ok(asks) => asks,
    };
    let asked = if asks {
        // By number in the log: a bug report is posted in public, and names are the host's friends.
        crate::log_at!(
            Info,
            "together",
            "join: ask {id}: a guest asks to {} on {console} ({})",
            if meta.viewer { "watch" } else { "play" },
            via.word()
        );
        // The host may be on the couch with no app in sight: their phone says so, if they want.
        if let Some(st) = crate::room_rp::state() {
            st.alerts
                .tell(crate::alerts::What::FriendAsks, &console, &name, "");
        }
        wait_for_host(socket, &key, &console, id, &name, ip, rx, now, meta.viewer).await
    } else {
        crate::log_at!(
            Info,
            "together",
            "join: a guest on {console} gets in{} without asking ({}{})",
            if meta.viewer { " to watch" } else { "" },
            via.word(),
            if meta.password_ok == Some(true) {
                ", password"
            } else {
                ""
            }
        );
        Asked::In(Decision::Allow)
    };
    match asked {
        Asked::Gone => None,
        Asked::Refused(v) => Some(Admit::RefusedWith(v)),
        // Let in to watch: a viewer's place, whatever the answer's flavour ("It's me" and "all
        // from that PS5" are about seats and controllers).
        Asked::In(_) if meta.viewer => Some(seat_viewer(&key, &console, &name, meta).await),
        // "Let them watch": they asked to play and the host gave them a viewer's place. Their
        // "joined" says `role: "viewer"` (the room's role, never the hello's), so their page
        // shows no controller; `decide_on` checked that it knows viewers.
        // Without guest controllers in the helper, the only controller is the session's (the
        // host's own user), never one for someone from the public Rooms list: a stranger let in
        // to play, whose page knows viewers, watches instead (before, the host's yes ended as
        // "full"). With them, they get one of their own (`seat_guest`).
        Asked::In(d)
            if d == Decision::Watch
                || (meta.stranger()
                    && meta.caps.iter().any(|c| c == "viewers")
                    && !vpad::has_pads(&console)) =>
        {
            meta.viewer = true;
            crate::log_at!(
                Info,
                "together",
                "join: ask {id} on {console}: asked to play, let in to watch"
            );
            Some(match seat_viewer(&key, &console, &name, meta).await {
                // No place left after all (two answers at once): told as a viewer's refusal.
                Admit::RefusedWith(mut v) => {
                    v["role"] = "viewer".into();
                    Admit::RefusedWith(v)
                }
                a => a,
            })
        }
        Asked::In(d) => {
            let me = d == Decision::Me && meta.own;
            let leader = meta.group;
            let a = seat_guest(&key, &console, &name, meta, me).await;
            // "Let all from that PS5 in": the first player's group (or this one's, if first).
            if let (Decision::AllowGroup, Admit::New(_, gid)) = (d, &a) {
                let lead = leader.unwrap_or(*gid);
                with_party(&key, |p| p.allow_group(lead));
                crate::log_at!(
                    Info,
                    "together",
                    "join: the host lets every player from guest {lead}'s PS4 in on {console}"
                );
            } else if let (true, Some(lead)) = (group_ok, leader) {
                // In without asking as one of a PS5 the host let in: kept on them too.
                with_party(&key, |p| p.allow_group(lead));
            }
            Some(a)
        }
    }
}

/// Tells the guest they are asking, shows the host (and the TV), and waits for the answer.
#[allow(clippy::too_many_arguments)]
async fn wait_for_host<S: GuestSocket>(
    socket: &mut S,
    key: &str,
    console: &str,
    id: u64,
    name: &str,
    ip: IpAddr,
    rx: oneshot::Receiver<Decision>,
    now: Instant,
    viewer: bool,
) -> Asked {
    if socket
        .send(say(serde_json::json!({"stage": "asking"})))
        .await
        .is_err()
    {
        with_party(key, |p| p.pending.retain(|a| a.id != id));
        return Asked::Gone;
    }
    let mut gave_up = false;
    let d = {
        let answer = async {
            let (tv, end) = (
                tokio::time::sleep(NOTICE_AFTER),
                tokio::time::sleep(ASK_WAIT),
            );
            tokio::pin!(rx, tv, end);
            let mut on_tv = false;
            loop {
                tokio::select! {
                    // Err: Play Together closed and the asks were dropped with it
                    a = &mut rx => return a.ok(),
                    _ = &mut end => return Some(Decision::NoAnswer),
                    _ = &mut tv, if !on_tv => {
                        on_tv = true;
                        notice_ask(console, name, ip, viewer);
                    }
                }
            }
        };
        tokio::select! {
            a = answer => a,
            _ = closed(socket) => { gave_up = true; Some(Decision::Deny) }
        }
    };
    with_party(key, |p| p.pending.retain(|a| a.id != id));
    crate::log_at!(
        Debug,
        "together",
        "join: ask {id} on {console}: {} after {} ms",
        if gave_up {
            "the guest gave up".to_string()
        } else {
            format!("{d:?}")
        },
        now.elapsed().as_millis()
    );
    if gave_up {
        return Asked::Gone;
    }
    let why = match d {
        None => "closed",
        Some(Decision::Deny) => "denied",
        Some(Decision::NoAnswer) => "no_answer",
        Some(Decision::HostStopped) => "not_playing",
        Some(Decision::Closed) => "closed",
        Some(d @ (Decision::Allow | Decision::AllowGroup | Decision::Me | Decision::Watch)) => {
            return Asked::In(d)
        }
    };
    Asked::Refused(serde_json::json!({"stage": "refused", "why": why}))
}

/// Someone let in to watch gets a viewer's place: no player number, no pad, nothing asked of
/// the helper. The room's limit is checked again here, under the lock that seats them (two asks
/// answered at once cannot both take the last place).
async fn seat_viewer(key: &str, console: &str, name: &str, meta: Meta) -> Admit {
    let now = Instant::now();
    // The same device's place still in its resume window: this new place replaces it.
    let device = meta.who.tag_sha256.clone();
    let mut old_fx = Vec::new();
    let r = with_admitting(key, meta.group, |p| {
        let old: Vec<u64> = p
            .guests
            .iter()
            .filter(|g| g.active() && returning_from(g, device.as_ref()))
            .map(|g| g.id)
            .collect();
        for o in old {
            old_fx.extend(p.leave(o, "left", now));
        }
        let (max, n) = (p.viewers_max(), p.viewers_in() as u8);
        if max == 0 {
            return Err(crate::join_room::Refusal::NoViewers.json());
        }
        if n >= max {
            return Err(crate::join_room::Refusal::Full {
                allowed: max,
                in_: n,
            }
            .json());
        }
        let g = p
            .admit_viewer(name, now)
            .ok_or_else(|| serde_json::json!({"stage": "refused", "why": "closed"}))?;
        g.meta = meta;
        Ok(g.id)
    })
    .unwrap_or_else(|| Err(serde_json::json!({"stage": "refused", "why": "closed"})));
    apply(console, old_fx);
    match r {
        Ok(gid) => {
            crate::log_at!(
                Info,
                "together",
                "join: guest {gid} watches on {console} (a viewer: no seat, no controller)"
            );
            Admit::New(console.to_string(), gid)
        }
        Err(v) => Admit::RefusedWith(v),
    }
}

/// A guest let in gets a player number and the helper's pad for it (a slot another engine holds
/// is skipped). People from the public Rooms list never get the stream's controller (Player 1,
/// the host's PS5 user) nor a profile the host marked as their own.
async fn seat_guest(key: &str, console: &str, name: &str, meta: Meta, me: bool) -> Admit {
    let console = console.to_string();
    let stranger = meta.stranger();
    let mut tried = Vec::new();
    // The same device's place still in its resume window (it came back without its token, a
    // reload): this new place replaces it, so its name is theirs alone again.
    let device = meta.who.tag_sha256.clone().filter(|_| meta.group.is_none());
    loop {
        let now = Instant::now();
        let mut seat_free = !stranger && crate::room_rp::stream_seat_free(&console);
        // Nobody on the host's side drives the controller (it may be a guest's).
        let host_side_off = !stranger && crate::room_rp::stream_seat_kept_for_owner(&console);
        // "It's me": the host on another device of theirs takes Player 1 whenever nobody on the
        // host's side drives it, whatever "A friend on the stream's controller" says.
        let me_seat = me && !stranger && crate::room_rp::stream_seat_free_for_owner(&console);
        let mut old_fx = Vec::new();
        let g = with_admitting(key, meta.group, |p| {
            let old: Vec<u64> = p
                .guests
                .iter()
                .filter(|g| g.active() && returning_from(g, device.as_ref()))
                .map(|g| g.id)
                .collect();
            // The controller was this device's own (a reload of the one playing): theirs again.
            if host_side_off
                && p.guests
                    .iter()
                    .any(|g| old.contains(&g.id) && g.player == STREAM_SEAT)
            {
                seat_free = true;
            }
            // Back within the return window: the user the host gave them stays theirs.
            let kept_user = old.iter().find_map(|o| {
                p.guests
                    .iter()
                    .find(|g| g.id == *o)
                    .and_then(|g| g.assigned.clone())
            });
            for o in old {
                old_fx.extend(p.leave(o, "left", now));
            }
            let player = if me_seat
                && !p
                    .guests
                    .iter()
                    .any(|g| g.active() && g.player == STREAM_SEAT)
                && p.guests_in() < usize::from(p.player_cap())
            {
                STREAM_SEAT
            } else {
                p.next_player(&tried, seat_free)?
            };
            let g = p.admit(name, player, now)?;
            let gid = g.id;
            let pad_token = g.pad_token.clone();
            if let Some(g) = p.guest_mut(gid) {
                g.meta = meta.clone();
                if player != STREAM_SEAT {
                    g.assigned = kept_user;
                    #[cfg(test)]
                    if g.assigned.is_none() {
                        g.assigned = test_auto_user(&console, player);
                    }
                }
            }
            Some((gid, player, pad_token))
        })
        .flatten();
        if !old_fx.is_empty() {
            crate::log_at!(
                Info,
                "together",
                "join: a device came back without its token on {console}: its old place goes"
            );
            apply(&console, old_fx);
        }
        let Some((gid, player, pad_token)) = g else {
            return Admit::Refused("full");
        };
        if player == STREAM_SEAT {
            // Nothing to make, nobody to pick: the stream's user is already signed in.
            let ok = with_party(key, |p| {
                p.guest_mut(gid).filter(|g| g.active()).map(|g| {
                    g.playing = true;
                    g.joined_at = now;
                    g.meta.me = me_seat;
                })
            })
            .flatten()
            .is_some();
            if !ok {
                return Admit::Refused("closed");
            }
            claim_seat(&console, gid);
            crate::log_at!(
                Info,
                "together",
                "join: guest {gid} has the stream's controller on {console}"
            );
            return Admit::New(console, gid);
        }
        // Quick Play (13.1.12): a player with a user (the host's choice, the one they had within
        // the return window) is seated in it; else a Quick Play guest an earlier player left
        // free; else their pad has nobody on it and they pick on the TV, in turn. Only a user
        // the host gave them waits when it can't be seated.
        let seat = assigned_seat(key, gid, player)
            .or_else(|| quickplay::give_leftover(key, &console, gid, player));
        let host_given = quickplay::host_given(key, gid);
        let mut r = open_slot(&console, player, &pad_token, seat.as_ref()).await;
        if host_given && r.is_ok() && !matches!(r, link::OpenResult::Seated(_)) {
            // Not seated (the console would ask them): the pad goes, and they wait.
            link::send(
                &console,
                link::Cmd::Close {
                    slot: player,
                    token: pad_token.clone(),
                },
            );
            r = link::OpenResult::Failed("unseated".into());
            let ok = with_party(key, |p| {
                p.guest_mut(gid).filter(|g| g.active()).map(|g| {
                    g.awaits_seat = true;
                    g.joined_at = Instant::now();
                })
            })
            .flatten()
            .is_some();
            if ok {
                crate::log_at!(
                    Info,
                    "together",
                    "join: guest {gid} on {console} could not be seated in the user the host gave them: waiting"
                );
                return Admit::New(console, gid);
            }
        }
        let now = Instant::now();
        if r.is_ok() {
            let ok = with_party(key, |p| {
                // Still in: a kick while the pad was made leaves nobody to close it.
                p.guest_mut(gid).filter(|g| g.active()).map(|g| {
                    g.slot_open = true;
                    // Seated in the host's choice: playing from the first frame.
                    g.pad_made(&r, Some(seat.clone()));
                    g.joined_at = now;
                })
            })
            .flatten()
            .is_some();
            if !ok {
                link::send(
                    &console,
                    link::Cmd::Close {
                        slot: player,
                        token: pad_token,
                    },
                );
                return Admit::Refused("closed");
            }
            crate::log_at!(
                Info,
                "together",
                "join: guest {gid} is Player {player} on {console}"
            );
            return Admit::New(console, gid);
        }
        // Not made: this guest record goes (quietly: they never played).
        with_party(key, |p| p.guests.retain(|g| g.id != gid));
        match r {
            link::OpenResult::Busy => {
                crate::log_at!(
                    Debug,
                    "together",
                    "join: Player {player} on {console} is held elsewhere; trying the next"
                );
                tried.push(player)
            }
            r => return Admit::Refused(r.why()),
        }
    }
}

/// Holds a guest's pad frames to [`PAD_RATE`] (bursts of [`PAD_BURST`]): one over it waits as the
/// latest (a newer one replaces it), so a flooding guest costs the link what a normal one does.
/// A linked phone's input has its own (pad_link.rs).
pub(crate) struct PadPacer<T> {
    tokens: f64,
    at: Instant,
    held: Option<T>,
    rate: f64,
    burst: f64,
}

impl<T> PadPacer<T> {
    fn new(now: Instant) -> Self {
        Self::with_rate(PAD_RATE, PAD_BURST, now)
    }

    /// `rate` a second on average, bursts of `burst`.
    pub(crate) fn with_rate(rate: f64, burst: f64, now: Instant) -> Self {
        PadPacer {
            tokens: burst,
            at: now,
            held: None,
            rate,
            burst,
        }
    }

    fn refill(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + dt * self.rate).min(self.burst);
        self.at = now;
    }

    /// A frame: back to send now, or None (it is held as the latest).
    pub(crate) fn offer(&mut self, now: Instant, v: T) -> Option<T> {
        self.refill(now);
        if self.held.is_none() && self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Some(v);
        }
        self.held = Some(v);
        None
    }

    /// When the held frame may go.
    pub(crate) fn due(&self) -> Option<Instant> {
        self.held.as_ref()?;
        let wait = ((1.0 - self.tokens).max(0.0) / self.rate).min(1.0);
        Some(self.at + Duration::from_secs_f64(wait))
    }

    /// The held frame, once it may go.
    pub(crate) fn take(&mut self, now: Instant) -> Option<T> {
        self.refill(now);
        if self.held.is_some() && self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return self.held.take();
        }
        None
    }
}

/// A guest's pad state as the stream's controller takes it.
fn controller_state(st: &PadState) -> ControllerState {
    use ps4upload_rp::button as rp;
    use ps4upload_rp::rp_stream::feedback::TOUCHPAD_H;
    const MAP: [(u32, u32); 16] = [
        (vpad::button::CROSS, rp::CROSS),
        (vpad::button::CIRCLE, rp::CIRCLE),
        (vpad::button::SQUARE, rp::SQUARE),
        (vpad::button::TRIANGLE, rp::TRIANGLE),
        (vpad::button::LEFT, rp::DPAD_LEFT),
        (vpad::button::RIGHT, rp::DPAD_RIGHT),
        (vpad::button::UP, rp::DPAD_UP),
        (vpad::button::DOWN, rp::DPAD_DOWN),
        (vpad::button::L1, rp::L1),
        (vpad::button::R1, rp::R1),
        (vpad::button::L3, rp::L3),
        (vpad::button::R3, rp::R3),
        (vpad::button::OPTIONS, rp::OPTIONS),
        (vpad::button::CREATE, rp::SHARE),
        (vpad::button::TOUCHPAD, rp::TOUCHPAD),
        (vpad::button::PS, rp::PS),
    ];
    let axis = |v: u8| ((i32::from(v) - 128) * 32767 / 127).clamp(-32768, 32767) as i16;
    ControllerState {
        buttons: MAP
            .iter()
            .filter(|(pad, _)| st.buttons & pad != 0)
            .fold(0, |acc, (_, b)| acc | b),
        l2: st.l2,
        r2: st.r2,
        lx: axis(st.lx),
        ly: axis(st.ly),
        rx: axis(st.rx),
        ry: axis(st.ry),
        // The guest's touch is in 1920 x 1080, the stream's touchpad is shorter.
        touch: st
            .touch
            .first()
            .map(|t| [t.x, (u32::from(t.y) * u32::from(TOUCHPAD_H) / 1080) as u16]),
        turbo: 0,
        // The guest's motion is not passed on: none, which the PS4 reads as held still.
        motion: None,
    }
}

/// The guest's buttons with the left stick pushed far as the d-pad: what moves the console's
/// focus on its menus ([`Party::saw_input`]). Only for looking at: the pad gets the stick as it is.
fn stick_as_dpad(st: &PadState) -> u32 {
    let c = vpad::STICK_CENTER;
    let mut b = st.buttons;
    if st.lx <= c - STICK_NAV {
        b |= vpad::button::LEFT;
    }
    if st.lx >= c + STICK_NAV {
        b |= vpad::button::RIGHT;
    }
    if st.ly <= c - STICK_NAV {
        b |= vpad::button::UP;
    }
    if st.ly >= c + STICK_NAV {
        b |= vpad::button::DOWN;
    }
    b
}

/// A guest's pad state to their pad (PS and Create taken while they play, ✕ held back while
/// the TV may offer the host's user: [`Party::saw_input`]).
fn forward_pad(key: &str, console: &str, id: u64, gen: u64, mut st: PadState) {
    let now = Instant::now();
    // "Play as me": the host's own other device. Straight to the stream's controller, merged
    // with the host's page: no picking rules (it is the signed-in user's own controller, so the
    // PS4 never asks "Who's using this controller?" for it), nothing taken (PS reaches the PS4),
    // and never a helper pad.
    if with_party(key, |p| p.owner_input(id, gen, now)).unwrap_or(false) {
        to_owner_pad(console, id, Some(controller_state(&st)));
        return;
    }
    let mut said = None;
    let mut auto = false;
    let mask = with_party(key, |p| {
        if p.is_current(id, gen) {
            // The guarded picker: the stick goes as d-pad steps, so the PS5 sees exactly the
            // moves the engine counts (quickplay::Cursor).
            let up = p.guests.iter().any(|g| g.id == id && p.picker_up(g, now));
            if up {
                if let Some(g) = p.guest_mut(id) {
                    g.qp.cursor.stick_to_dpad(&mut st);
                }
            }
            said = p.saw_input(id, stick_as_dpad(&st), now);
            auto = p
                .guest_mut(id)
                .is_some_and(|g| std::mem::take(&mut g.qp.script_due));
        }
        let m = p
            .is_current(id, gen)
            .then(|| p.input_to(id))
            .flatten()
            .map(|(slot, strip, token)| (slot, strip, token.to_string()));
        if let Some((STREAM_SEAT, ..)) = m {
            if let Some(g) = p.guest_mut(id) {
                g.seat_input_at = Some(now);
            }
        }
        m
    });
    if let Some(line) = said {
        for l in line.lines() {
            crate::log_at!(Info, "together", "{l}");
        }
    }
    if auto {
        apply(console, vec![Effect::AutoPick(id)]);
    }
    if let Some((slot, strip, token)) = mask.flatten() {
        st.buttons &= !strip;
        if slot == STREAM_SEAT {
            crate::room_rp::push_guest_pad(console, id, Some(controller_state(&st)));
        } else {
            link::send(
                console,
                link::Cmd::State {
                    slot,
                    token,
                    state: st,
                },
            );
        }
    }
}

/// The owner's state to the stream's controller ([`crate::room_rp::push_owner_pad`]).
fn to_owner_pad(console: &str, id: u64, state: Option<ControllerState>) {
    #[cfg(test)]
    TEST_OWNER_PADS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((host_key(console), id, state.map(|s| s.buttons)));
    crate::room_rp::push_owner_pad(console, id, state);
}

/// What reached the stream's controller from "Play as me" (the tests' record): console, guest,
/// buttons (None: let go).
#[cfg(test)]
pub(crate) static TEST_OWNER_PADS: Mutex<Vec<(String, u64, Option<u32>)>> = Mutex::new(Vec::new());

/// A skipped picture says a guest is behind for this many status ticks (the host's panel).
const BEHIND_FOR_TICKS: u32 = 5;

/// The least time between a guest's keyframe requests that reach the console.
const KEY_ASK_GAP: Duration = Duration::from_millis(1000);

/// A guest's keyframe requests, at most one per KEY_ASK_GAP.
#[derive(Default)]
struct KeyAsk {
    last: Option<Instant>,
}

impl KeyAsk {
    /// True when a request now may go to the console.
    fn take(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < KEY_ASK_GAP)
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

fn now_ms() -> u64 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// A guest who is in: picture and sound out, pad states in, until they leave or are let go.
async fn play<S: GuestSocket>(
    mut socket: S,
    console: String,
    id: u64,
    ip: IpAddr,
    client: ClientInfo,
    friend: Option<String>,
    media: bool,
) {
    static GEN: AtomicU64 = AtomicU64::new(1);
    let gen = GEN.fetch_add(1, Ordering::Relaxed);
    let key = host_key(&console);
    let (tx, mut rx) = mpsc::channel::<Out>(64);
    let net = socket.net();
    let internet = net.is_some();
    let warning = client.codec_warning(live_codec(&console));
    let Some((fx, player, token, stats, name, may_talk, viewer_now, owner_of)) =
        with_party(&key, |p| {
            let fx = p.attach(id, gen, tx);
            let host_name = p.host_name.clone();
            let g = p.guest_mut(id).filter(|g| g.active())?;
            g.ip = Some(ip);
            g.net = net;
            g.client = client.clone();
            g.codec_warning = warning;
            Some((
                fx,
                g.player,
                g.token.clone(),
                g.stats.clone(),
                g.name.clone(),
                g.may_talk,
                g.viewer().then(|| g.viewer_json()),
                // "Play as me": who they play as.
                g.meta.owner.then_some(host_name),
            ))
        })
        .flatten()
    else {
        let _ = socket.send(refused("closed")).await;
        return;
    };
    apply(&console, fx);
    let spect = SPECTATOR_BASE | gen;
    // Their role: the room's (never the hello's). The stream and this socket read it as it is
    // now, so the host's seat moves take effect without a reconnect.
    let watch = stats.watch.clone();
    if let Some(info) = socket.net() {
        // An internet guest's datagrams: a viewer's go after the players' (join_net/rtc.rs).
        info.set_role(watch.clone());
    }
    let viewer = watch.viewer();
    let who = if viewer {
        "A viewer".to_string()
    } else if owner_of.is_some() {
        "The host on their own device (Play as me)".to_string()
    } else {
        format!("Player {player}")
    };
    // Many controllers: only the first player's socket of a PS5 carries the picture and sound.
    // (A viewer's always does: it is what they came for.)
    let media = media || viewer;
    // One feed for both roles (rp_stream_api `add_player`): each guest's pictures wait in a queue
    // of their own that only the stream's `try_send` fills, and this task alone empties it. A
    // viewer whose connection stalls fills its own queue and is skipped to a later keyframe;
    // nothing a player's pictures or the console's link pass through ever waits for it.
    let feed = if media {
        crate::room_rp::add_player(
            spect,
            &console,
            // A player's depth; while they only watch the same queue takes a viewer's
            // (rp_stream_api `VIEWER_QUEUE`), whichever they are when a picture comes.
            PLAYER_QUEUE,
            stats.skipped.clone(),
            internet,
            client.timing,
            watch.clone(),
        )
    } else {
        None
    };
    let hevc = feed.as_ref().map(|f| f.hevc).unwrap_or(false);
    // An internet guest whose page offered a video track gets the pictures there (join_net::rtc).
    let track = match &feed {
        Some(f) => socket.video_track(f.hevc, f.kbps),
        None => false,
    };
    // …and its sound beside them on an Opus audio track, when the page offered one too (#720).
    let audio = track && socket.audio_track();
    // Info: which way a guest's picture and sound go decides how a bad link shows (a track drops
    // pictures, the channel stalls behind every lost packet), and reports need it (#720).
    crate::log_at!(
        Info,
        "together",
        "join: {who} on {console} connected (socket {gen}): picture {}, hevc {hevc}",
        match (&feed, track) {
            (None, _) if !media => "none (another controller of a PS4 already in)",
            (None, _) => "none (no session)",
            (Some(_), true) if audio => "on the video track, sound on the audio track",
            (Some(_), true) => "on the video track",
            (Some(_), false) => "on",
        }
    );
    let (mut video, mut other) = match feed {
        Some(f) => (Some(f.video), Some(f.other)),
        None => (None, None),
    };
    let mut joined = serde_json::json!({
        "stage": "joined", "player": player, "token": token, "hevc": hevc,
        // The pictures come on the video track (an internet page that offered one), not here.
        "track": track,
        // …and the sound on the audio track.
        "audio": audio,
        // Their app said it cannot show this session's picture ("hevc", "main10"): it may
        // stay dark. Nobody is refused for it.
        "codec_warning": warning,
        // "player" or "viewer" (13.0.8). A viewer has no seat (`player` 0): their page shows no
        // controller, and anything it sent as one would be dropped here.
        "role": if viewer { "viewer" } else if owner_of.is_some() { "owner" } else { "player" },
    });
    // "Play as me": the host's name, for "Playing as <host>".
    if let Some(h) = &owner_of {
        joined["host"] = h.clone().into();
    }
    // A viewer: whether they are paused now (and why), and whether the host lets them talk.
    if let Some(v) = viewer_now {
        joined["viewer"] = v;
    }
    // The friend pass the hello asked for ("remember"): their app's "Play again" next time.
    if let Some(f) = friend {
        joined["friend"] = serde_json::Value::String(f);
    }
    // The room's lobby on the hub (Friends lookups, Play again over the internet), and what this
    // engine's rooms can do.
    joined["lobby"] = crate::join_net::lobby::lobby_id().into();
    joined["proto"] = crate::join_room::PROTO.into();
    joined["caps"] = crate::join_room::caps().into();
    let ended = socket.send(say(joined)).await.is_err();
    // Play Rooms chat and voice (join_comms.rs): after the joined message, on this socket.
    let mut comms =
        crate::join_comms::attach(&console, id, &name, (!viewer).then_some(player), false);
    // What the host muted on this device before stays muted (they left and were let in again).
    let device = with_party(&key, |p| {
        let g = p.guests.iter().find(|g| g.id == id)?;
        g.meta.who.tag_sha256.clone()
    })
    .flatten();
    if let Some(d) = device {
        crate::join_comms::on_device(&console, id, &d);
    }
    // A viewer listens and may chat; their voice goes only when the host lets them talk.
    crate::join_comms::set_role(&console, id, viewer, may_talk, (!viewer).then_some(player));
    let mut tick = tokio::time::interval(STATUS_EVERY);
    let mut left = false;
    let mut pacer = PadPacer::new(Instant::now());
    let mut key_ask = KeyAsk::default();
    let mut skipped_seen = stats.skipped.load(Ordering::Relaxed);
    let mut behind_for = 0u32;
    // Many controllers: the first player left (`{"release": 1}`) while others from their PS5 play
    // on; this socket keeps the picture and sound for them until the last one leaves.
    let mut released = false;
    // Pings in a row with nothing back at all: a LAN guest who vanished without closing keeps no
    // seat until the system gives the connection up (an internet guest's is watched in rtc.rs).
    let mut quiet = 0u32;
    loop {
        if ended {
            break; // the joined message could not go: the socket is gone
        }
        // Pictures waiting: room voice goes in 40 ms bundles (join_comms.rs).
        let pictures_waiting = video.as_ref().is_some_and(|r| !r.is_empty());
        tokio::select! {
            biased;
            out = rx.recv(), if !released => match out {
                Some(Out::Text(v)) => if socket.send(say(v)).await.is_err() { break },
                Some(Out::Bye(why)) => {
                    let _ = socket.send(say(serde_json::json!({"bye": why}))).await;
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                None => break,
            },
            _ = async {
                match pacer.due() {
                    Some(t) => tokio::time::sleep_until(t.into()).await,
                    None => std::future::pending().await,
                }
            } => {
                if let Some(st) = pacer.take(Instant::now()) {
                    if !released {
                        forward_pad(&key, &console, id, gen, st);
                    }
                }
            },
            inc = socket.recv() => { quiet = 0; match inc {
                Some(Ok(Message::Binary(b))) => {
                    if comms.on_binary(&b) {
                        // a voice frame (join_voice.rs)
                    } else if watch.viewer() {
                        // A viewer's socket: no controller. Whatever it sends as one is dropped
                        // here, unparsed (the page not showing a pad is not what stops it).
                        stats.viewer_dropped.fetch_add(1, Ordering::Relaxed);
                    } else if let Some((_seq, st)) = parse_pad(&b, client.raw_pad) {
                        stats.pad_frames.fetch_add(1, Ordering::Relaxed);
                        if let Some(st) = pacer.offer(Instant::now(), st) {
                            if !released {
                                forward_pad(&key, &console, id, gen, st);
                            }
                        }
                    }
                }
                Some(Ok(Message::Text(t))) => {
                    comms.on_text(t.as_str());
                    #[derive(serde::Deserialize)]
                    struct In {
                        #[serde(default)] ping: Option<serde_json::Value>,
                        #[serde(default)] leave: Option<serde_json::Value>,
                        #[serde(default)] keyframe: bool,
                        /// The page's picture report (every 2 s at most), for the host's panel.
                        #[serde(default)] stats: Option<serde_json::Value>,
                        /// Many controllers: the first player leaves, the others play on.
                        #[serde(default)] release: Option<serde_json::Value>,
                        /// The room's ready check: "Ready?" answered.
                        #[serde(default)] ready: Option<bool>,
                        /// A viewer asks the host for a seat ([`Party::seat_ask`]).
                        #[serde(default)] seat_ask: Option<bool>,
                        /// "Play from another device": remember this device (`{"secret",
                        /// "name"}`, [`self_play::remember`]).
                        #[serde(default)] self_remember: Option<serde_json::Value>,
                    }
                    if let Ok(m) = serde_json::from_str::<In>(t.as_str()) {
                        if m.leave.is_some() {
                            left = true;
                            break;
                        }
                        if m.release.is_some() && !released && !watch.viewer() {
                            let now = Instant::now();
                            match with_party(&key, |p| p.release(id, now)).flatten() {
                                Some(fx) => {
                                    released = true;
                                    apply(&console, fx);
                                    crate::log_at!(Info, "together",
                                        "join: Player {player} on {console} left; their PS4's other players play on (socket {gen} keeps the picture)");
                                    // The PS5's talk goes on through this socket: it speaks as a
                                    // player still in, whom the host's controls reach.
                                    if let Some((hid, hname, hplayer)) = with_party(&key, |p| p.group_heir(id)).flatten() {
                                        comms.rebind(hid, &hname, Some(hplayer));
                                    }
                                }
                                // Nobody else from that PS5: the same as leaving.
                                None => {
                                    left = true;
                                    break;
                                }
                            }
                        }
                        if m.ready == Some(true) && !released && !watch.viewer() {
                            with_party(&key, |p| p.room.ready_answer(id, Instant::now()));
                        }
                        if let Some(r) = m.self_remember.as_ref() {
                            if let Some(a) = self_play::remember(id, r) {
                                if socket.send(say(a)).await.is_err() {
                                    break;
                                }
                            }
                        }
                        if m.seat_ask == Some(true) {
                            if let Some((a, who)) = with_party(&key, |p| {
                                let a = p.seat_ask(id, Instant::now());
                                (a, p.guest_mut(id).map(|g| g.name.clone()).unwrap_or_default())
                            }) {
                                // The host may be in the game: their PS5 shows the ask too.
                                if a["ok"] == true {
                                    notice_seat_ask(&console, &who, ip);
                                }
                                if socket.send(say(serde_json::json!({"seat_ask": a}))).await.is_err() {
                                    break;
                                }
                            }
                        }
                        // The guest's picture waits for a keyframe (#648): ask the console, at
                        // most once a KEY_ASK_GAP so a guest can't flood the host's stream.
                        if let Some(s) = &m.stats {
                            if let Some((was, now_on)) = stats.page_report(s, Instant::now()) {
                                // Only a tier word this engine knows goes in the log: what the
                                // guest typed there is theirs (new lines, text made to look like
                                // the engine's own), and the log goes in bug reports.
                                let tier = s
                                    .get("tier")
                                    .and_then(|t| t.as_str())
                                    .and_then(crate::join_route::Tier::from_word)
                                    .map_or("?", crate::join_route::Tier::word);
                                match was {
                                    Some(was) => crate::log_at!(Info, "together",
                                        "join: Player {player} on {console} changed way: {was} -> {now_on} ({tier}, {} change(s) so far)",
                                        s.get("route_switches").and_then(|x| x.as_u64()).unwrap_or(0)
                                    ),
                                    None => crate::log_at!(Info, "together",
                                        "join: Player {player} on {console} plays over {now_on} ({tier}, {} backup(s))",
                                        s.get("backups").and_then(|x| x.as_u64()).unwrap_or(0)
                                    ),
                                }
                            }
                        }
                        if m.keyframe && watch.viewer() {
                            // A viewer never asks the console for a keyframe: they wait for
                            // the next one (rp_stream_api `viewer_wait`).
                            stats.viewer_dropped.fetch_add(1, Ordering::Relaxed);
                        } else if m.keyframe {
                            if key_ask.take(Instant::now()) {
                                stats.key_asks.fetch_add(1, Ordering::Relaxed);
                                crate::log_at!(Debug, "together",
                                    "join: Player {player} on {console} asks for a keyframe ({} pictures skipped so far)",
                                    stats.skipped.load(Ordering::Relaxed)
                                );
                                crate::room_rp::request_keyframe(&console, spect);
                            } else {
                                crate::log_at!(Debug, "together", "join: Player {player} on {console}: keyframe ask held back (one a second)");
                            }
                        }
                        if let Some(p) = m.ping {
                            // An app that takes timed video lines its clock up with the engine's.
                            let pong = if client.timing {
                                serde_json::json!({"pong": p, "engine_us": crate::room_rp::engine_us()})
                            } else {
                                serde_json::json!({"pong": p})
                            };
                            if socket.send(say(pong)).await.is_err() {
                                break;
                            }
                        }
                    }
                }
                Some(Ok(Message::Pong(p))) if p.len() == 8 => {
                    let mut b = [0u8; 8];
                    b.copy_from_slice(&p);
                    let rtt = now_ms().saturating_sub(u64::from_le_bytes(b));
                    if rtt < 60_000 {
                        stats.rtt(rtt as u32);
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            } },
            // Sound before pictures, as the host's page gets
            // them (rp_stream_api's ctl queue goes first): on a link the pictures fill, a picture
            // first left the sound waiting behind every one of them, late and then dropped.
            f = async {
                match other.as_mut() {
                    Some(r) => r.recv().await,
                    None => std::future::pending().await,
                }
            } => match f {
                Some(m) => {
                    let sound = audio && matches!(&m, Message::Binary(b) if matches!(b.first(), Some(3 | 4)));
                    let sent = if sound { socket.send_audio(m).await } else { socket.send(m).await };
                    if sent.is_err() { break }
                }
                None => other = None,
            },
            f = async {
                match video.as_mut() {
                    Some(r) => r.recv().await,
                    None => std::future::pending().await,
                }
            } => match f {
                Some(m) => {
                    if let Some(r) = video.as_ref() {
                        stats.queue.store(r.len(), Ordering::Relaxed);
                    }
                    let sent = if track { socket.send_video(m).await } else { socket.send(m).await };
                    if sent.is_err() { break }
                }
                None => video = None,
            },
            // Room voice, then chat: only when no picture is ready (join_comms.rs).
            m = comms.next(pictures_waiting) => {
                let sent = match m {
                    Message::Binary(_) => socket.send_voice(m).await,
                    m => socket.send(m).await,
                };
                if sent.is_err() { break }
            },
            _ = tick.tick() => {
                quiet += 1;
                if !internet && quiet > crate::room_rp::PEER_QUIET_PINGS {
                    crate::log_at!(
                        Info,
                        "together",
                        "join: {who} on {console}: nothing came back for {quiet} s, taken as disconnected"
                    );
                    break;
                }
                if released {
                    // The others from this PS5 still play: keep the picture; the last one gone
                    // ends it.
                    let Some((hid, hname, hplayer)) = with_party(&key, |p| p.group_heir(id)).flatten() else {
                        let _ = socket.send(say(serde_json::json!({"bye": "left"}))).await;
                        let _ = socket.send(Message::Close(None)).await;
                        break;
                    };
                    // That player left too while others play on: the talk speaks as the next.
                    if comms.pid() != hid {
                        comms.rebind(hid, &hname, Some(hplayer));
                    }
                    let _ = socket.send(Message::Ping(now_ms().to_le_bytes().to_vec().into())).await;
                    continue;
                }
                let skipped = stats.skipped.load(Ordering::Relaxed);
                behind_for = if skipped != skipped_seen { BEHIND_FOR_TICKS } else { behind_for.saturating_sub(1) };
                skipped_seen = skipped;
                stats.behind.store(behind_for > 0, Ordering::Relaxed);
                let _ = socket.send(Message::Ping(now_ms().to_le_bytes().to_vec().into())).await;
                let status = with_party(&key, |p| {
                    p.is_current(id, gen).then(|| p.guest_status(id)).flatten()
                });
                let now = Instant::now();
                if let Some((n, tier)) = with_party(&key, |p| {
                    p.guests.iter().find(|g| g.id == id).map(|g| ((!g.viewer()).then_some(g.player), g.route_tier(now).1))
                }).flatten() {
                    comms.tick(tier, n);
                    // A player's link that falls behind: the PS4 sends a lighter picture for a
                    // while (room_rp::link_behind) rather than this picture jumping. Not a
                    // viewer's: one watcher's weak link does not lower the game for the players.
                    if behind_for > 0 && n.is_some() {
                        crate::room_rp::link_behind(&console);
                    }
                }
                match status.flatten() {
                    Some(v) => if socket.send(say(v)).await.is_err() { break },
                    None => {
                        // Let go (kicked, closed, replaced): the notice saying why is sent
                        // just after, outside the lock, so give it a moment to arrive.
                        let until = tokio::time::Instant::now() + Duration::from_secs(1);
                        while let Ok(Some(out)) = tokio::time::timeout_at(until, rx.recv()).await {
                            if let Out::Bye(why) = out {
                                let _ = socket.send(say(serde_json::json!({"bye": why}))).await;
                                let _ = socket.send(Message::Close(None)).await;
                                break;
                            }
                        }
                        break;
                    }
                }
            },
        }
    }
    // A page says "leave" and closes at once. A send of ours that fails on the closed socket can
    // end the loop before that message is read: look at what had already arrived, so a guest who
    // left is not kept as "reconnecting" in their seat for a minute.
    if !left {
        left = said_leave(&mut socket).await;
    }
    crate::room_rp::remove_spectator(spect);
    crate::log_at!(Debug, "together", 
        "join: {who} on {console} socket {gen} closed ({}): rtt now {:?} ms, {} pictures skipped, {} pad frames",
        if left { "left" } else { "disconnected" },
        stats.rtt_now(),
        stats.skipped.load(Ordering::Relaxed),
        stats.pad_frames.load(Ordering::Relaxed),
    );
    let now = Instant::now();
    let fx = with_party(&key, |p| {
        if left {
            p.leave(id, "left", now)
        } else {
            p.detach(id, gen, now)
        }
    })
    .unwrap_or_default();
    apply(&console, fx);
}

#[path = "join_quickplay.rs"]
pub(crate) mod quickplay;
#[path = "join_room_api.rs"]
pub(crate) mod room_api;
#[path = "join_self.rs"]
pub(crate) mod self_play;
pub use room_api::{
    assign, close, consoles_find_proxy, host_user_set, kick, preview, ready, room, rooms_art_proxy,
    rooms_find_proxy, rooms_preview_proxy, rooms_proxy, rooms_status_proxy, seat, unblock,
    viewer_set,
};
#[cfg(test)]
use room_api::{CloseBody, KickBody};

// ── Host API ─────────────────────────────────────────────────────────────────────────────────────

/// The host API answers this computer (a loopback peer, which must also address it by a
/// loopback name: a re-pointed name, DNS rebinding, carries its own) and the peers
/// `PS4UPLOAD_ALLOW_IP` admits (the web UI of an engine on a NAS or in Docker, reached from a
/// browser on the LAN: loopback_guard in lib.rs let only those through, as for every other API).
fn host_allowed(peer: IpAddr) -> bool {
    crate::room_env::host_admitted(peer)
}

/// The host API's check, for PS5Upload Play's host routes (play_app.rs): this computer by a
/// loopback name, or a peer `PS4UPLOAD_ALLOW_IP` admits; else the refusal.
pub(crate) fn host_only(peer: &std::net::SocketAddr, headers: &HeaderMap) -> Option<Response> {
    guard(peer, headers)
}

pub(crate) fn guard(peer: &std::net::SocketAddr, headers: &HeaderMap) -> Option<Response> {
    let _ = headers;
    (!host_allowed(peer.ip())).then(crate::room_env::not_admitted)
}

/// What the host's request says about how guests reach this engine.
fn reach_from(headers: &HeaderMap) -> (u16, Option<String>) {
    (
        crate::pad_link::lan_port(headers),
        crate::pad_link::web_base(headers),
    )
}

/// This computer's addresses guests can use: home network, then a VPN's (WireGuard…), then
/// Tailscale's (pad_link::reach_ips).
fn ip_bases(console: &str, reach: &Reach) -> Vec<String> {
    crate::pad_link::reach_ips(Some(console))
        .0
        .into_iter()
        .map(|ip| crate::pad_link::ip_base(ip, reach.port))
        .collect()
}

/// The engine's addresses guests can use, best first: what the host's browser used (a web
/// UI), then this computer's LAN addresses toward the console.
fn bases(console: &str, reach: &Reach) -> Vec<String> {
    let mut out: Vec<String> = reach.web_base.iter().cloned().collect();
    for b in ip_bases(console, reach) {
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

fn bad(code: StatusCode, err: &str) -> Response {
    (code, Json(serde_json::json!({"error": err}))).into_response()
}

/// The invite as the host's page shows it: `key` (in the link), `code` / `code_display` (the
/// short code to read out), `url` (best first in `urls`), `expires_in_s`.
fn invite_json(
    console: &str,
    reach: &Reach,
    inv: Option<InviteInfo>,
    internet: Option<serde_json::Value>,
    now: Instant,
) -> serde_json::Value {
    let Some(inv) = inv else {
        return serde_json::Value::Null;
    };
    let prefix = crate::room_env::base_path();
    // With this engine's DTLS fingerprint (`fp`): the page there joins over WebRTC signalled on
    // this engine's own socket (join_net/local_signal.rs) and checks the answer's certificate
    // against it, as an internet link's page does.
    let fp = crate::join_net::fingerprint()
        .map(|f| format!("&fp={f}"))
        .unwrap_or_default();
    let urls: Vec<String> = bases(console, reach)
        .iter()
        .map(|b| format!("{b}{prefix}/join#i={}{fp}", inv.key))
        .collect();
    serde_json::json!({
        "key": inv.key,
        "code": inv.code,
        "code_display": code_display(&inv.code),
        "url": urls.first(),
        "urls": urls,
        // This computer's Tailscale address (one of `urls`), for the page to label.
        "tailscale": crate::pad_link::tailscale_ip().map(|ip| ip.to_string()),
        "expires_in_s": inv.until.saturating_duration_since(now).as_secs(),
        // The one link to share (QR code and Copy): `share.url`, and where it works (`works`).
        "share": share_json(urls.first().map(String::as_str), internet.as_ref(), settings().internet_invites),
        // The internet invite, when the host made one: `url` (the link to share), `room`, `hub`,
        // `fp` (this engine's DTLS fingerprint), `state` on the hub, `offline` (the hub can't be
        // reached), `router` (the port the router mapped), `peers` (each internet guest's
        // connection).
        "internet": internet,
    })
}

/// The one link the host shares ("one invite"): the internet link, which works anywhere (on the
/// same Wi-Fi too: ICE keeps that connection on the home network, and the link names the home
/// network's page for a guest who cannot reach the hub), or the home network's own link when
/// there is no internet link: `works` "anywhere" or "wifi", and `why` it is the Wi-Fi's: "setting"
/// (Invites work: Only on my Wi-Fi), "offline" (the hub can't be reached: no internet here, or the
/// hub is down), "local" (none was asked for).
pub(crate) fn share_json(
    lan: Option<&str>,
    internet: Option<&serde_json::Value>,
    anywhere: bool,
) -> serde_json::Value {
    let net_url = internet
        .filter(|n| n["offline"] != true)
        .and_then(|n| n["url"].as_str());
    match net_url {
        Some(u) => serde_json::json!({"url": u, "works": "anywhere", "why": null}),
        None => serde_json::json!({
            "url": lan,
            "works": "wifi",
            "why": if !anywhere {
                "setting"
            } else if internet.is_some() {
                "offline"
            } else {
                "local"
            },
        }),
    }
}

/// GET /api/join's answer, with `stream_end` (13.1.13): why the host's stream ended while the
/// room was open, for the host's "Restart with the same settings" card; null otherwise.
/// What more this engine and the PS4's helper can do for a room, as words; the page hides the
/// control for one that is not named. `restart`: the host's stream started again
/// (`/api/join/restart`). `take_back`: a player's own controller taken and given back. With
/// `console_users`: the PS4's signed-in users, one for a player and which is the host's.
fn host_caps(console: &str) -> Vec<&'static str> {
    let mut v = vec!["restart"];
    if vpad::has_pads(console) {
        v.push("take_back");
        if vpad::lists_users(console) {
            v.push("console_users");
        }
    }
    v
}

fn state_json(console: &str) -> serde_json::Value {
    let mut v = state_json_base(console);
    v["host_caps"] = host_caps(console).into();
    v["stream_end"] = stream_end_json(console, Instant::now());
    v
}

fn state_json_base(console: &str) -> serde_json::Value {
    let key = host_key(console);
    let now = Instant::now();
    // A private room ("Play from another device") is no Play Room: shown as closed.
    let snap = with_party(&key, |p| {
        if p.private {
            return None;
        }
        let inv = p.current_invite(now);
        let net = p.internet_json(inv.as_ref());
        Some((
            p.console.clone(),
            p.reach.clone(),
            inv,
            net,
            p.snapshot(now, serde_json::Value::Null),
        ))
    })
    .flatten();
    match snap {
        Some((c, reach, inv, net, mut v)) => {
            v["invite"] = invite_json(&c, &reach, inv, net, now);
            // The next friend allowed in gets the stream's controller (Player 1, as the host's
            // PS5 user): the Allow prompt says so.
            let seat_next =
                v["settings"]["stream_seat"] == true && crate::room_rp::stream_seat_free(&c);
            v["seat_next"] = seat_next.into();
            // Otherwise they get the next free pad, with no user until the host gives them one
            // (nothing is set ahead per player number any more).
            v["next_profile"] = serde_json::Value::Null;
            // the LAN socket guests connect to (nearby apps get it from the mesh presence): an
            // address when there is one, which an app's relay can use as it is
            let prefix = crate::room_env::base_path();
            v["ws"] = ip_bases(&c, &reach)
                .first()
                .cloned()
                .or_else(|| reach.web_base.clone())
                .map(|b| format!("{}{prefix}/api/join/ws", b.replacen("http", "ws", 1)))
                .into();
            // Play Rooms chat and voice under `room` (join_comms.rs); last, it adds to what is there.
            crate::join_comms::extend_state(&c, &mut v);
            v["room_saved"] = room_api::saved_view(&settings(), vpad::guest_cap(&c));
            v
        }
        None => serde_json::json!({
            "open": false,
            "console": console,
            "playing": session_of(console).is_some(),
            "invite": null,
            "players_in": 0,
            "guests": [],
            "viewers": [],
            "viewers_in": 0,
            "viewers_max": settings().room.viewers_max(),
            "pending": [],
            "settings": settings_view(&settings()),
            // What the next room opens with (kept): "Create a Play Room" shows it.
            "room_saved": room_api::saved_view(&settings(), vpad::guest_cap(console)),
            "max_guests": vpad::guest_cap(console),
            "guest_profiles": [],
            "host_user": host_user(console).map(|(id, name)| serde_json::json!({"id": id, "name": name})),
        }),
    }
}

/// The consoles with Play Together open.
pub(crate) fn open_consoles() -> Vec<String> {
    with_parties(|m| {
        m.values()
            .filter(|p| !p.private)
            .map(|p| p.console.clone())
            .collect()
    })
}

/// The invite of `addr` as a friend's app is handed it (join_friends.rs): Play Together opened
/// first when the console is being played. `{"link", "links", "name"}`: the one link to share, the
/// home network's links (the app tries those directly), this computer's name. None: not playing.
pub(crate) async fn invite_for_friend(addr: &str) -> Option<serde_json::Value> {
    open_party(addr).await.ok()?;
    let r = make_invite(addr, false, false, true);
    if !r.status().is_success() {
        return None;
    }
    let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.ok()?;
    let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
    let link = v["share"]["url"].as_str()?.to_string();
    let links: Vec<serde_json::Value> = v["urls"]
        .as_array()
        .map(|a| a.iter().take(4).cloned().collect())
        .unwrap_or_default();
    Some(serde_json::json!({
        "link": link,
        "links": links,
        "name": crate::room_env::device_name(),
    }))
}

/// The PS4 user in front on `console` as its open room last read it (None: no room, or not read).
pub(crate) fn front_user(console: &str) -> Option<String> {
    with_party(&host_key(console), |p| p.front_user.clone()).flatten()
}

/// Play Togethers open here whose host is playing (the discovery answer's `together`).
pub(crate) fn open_playing_count() -> usize {
    let open: Vec<(String, bool)> = with_parties(|m| {
        m.values()
            .filter(|p| !p.private)
            .map(|p| (p.console.clone(), p.host_gone.is_none()))
            .collect()
    });
    open.iter()
        .filter(|(c, here)| *here && session_of(c).is_some())
        .count()
}

/// PS4Upload Play's view of the room (its `room` intent), with `stream_end` as GET /api/join.
pub(crate) fn app_view(console: &str, secrets: bool) -> serde_json::Value {
    let mut v = app_view_base(console, secrets);
    v["stream_end"] = stream_end_json(console, Instant::now());
    v
}

/// Play Together on `console` as PS4Upload Play shows it (play_app.rs): open, the invite, who
/// asks, who is in (with their app), the settings and their revision. `secrets` false leaves
/// out what lets someone in (the code and the link), for the engine's event feed.
///
/// On a PS4 one friend plays at a time on the session's controller (`max_players` 1) and the
/// rest watch; there is no user to give a player, so `ps5_users` is always null.
fn app_view_base(console: &str, secrets: bool) -> serde_json::Value {
    let now = Instant::now();
    let s = settings();
    let settings = serde_json::json!({
        "block_system_buttons": s.block_system_buttons,
        "max_players": s.max_players,
        "stream_seat": s.stream_seat,
        "invites": invites_word(s.internet_invites),
        "rev": settings_rev(),
    });
    let party = with_party(&host_key(console), |p| {
        let inv = p.current_invite(now);
        let net = if secrets {
            p.internet_json(inv.as_ref())
        } else {
            None
        };
        let codec = live_codec(&p.console);
        let pending: Vec<_> = p
            .pending
            .iter()
            .map(|a| {
                serde_json::json!({
                    "id": a.id,
                    "name": a.name,
                    "role": if a.meta.viewer { "viewer" } else { "player" },
                    "client_kind": a.client.kind,
                    "codec_warning": a.client.codec_warning(codec),
                    "came": a.meta.via().word(),
                    "tag": a.meta.tag,
                    "password_ok": a.meta.password_ok,
                    "rtt_hint": a.meta.rtt_hint,
                    "from_rooms": a.meta.stranger(),
                    "friend": a.meta.proof_json(&p.console),
                    "like_friend": a.meta.like_friend,
                    "group": a.meta.group,
                    "players": p.ask_players(a),
                    "own": a.meta.own,
                })
            })
            .collect();
        let row = |g: &Guest| {
            let mut v = serde_json::json!({
                "id": g.id,
                "role": g.role(),
                "player": g.player,
                "name": g.name,
                "state": g.state(),
                "rtt_ms": g.stats.rtt_now(),
                "via": if g.net.is_some() { "internet" } else { "lan" },
                "route": g.route_tier(now).0,
                "tier": g.route_tier(now).1,
                "tier_from": g.route_tier(now).2,
                "client_kind": g.client.kind,
                "client_app": g.client.app,
                "codec_warning": codec_warning_now(g, codec),
                "came": g.meta.via().word(),
                "tag": g.meta.tag,
                "from_rooms": g.meta.stranger(),
                "friend": g.meta.proof_json(&p.console),
                "like_friend": g.meta.like_friend,
                "group": p.group_of(g),
                "own": g.meta.own,
                "can_watch": p.may_watch(g),
                "user": serde_json::Value::Null,
                "wait_profile": g.awaits_seat,
                "wait_why": g.awaits_seat.then(|| wait_why(g)),
                "user_gone": g.user_gone,
                "last_user": last_user(&p.console, g),
                "stream_seat": g.on_seat(),
            });
            quickplay::merge(&mut v, p.pick_json(g, now));
            v
        };
        let guests: Vec<_> = p
            .guests
            .iter()
            .filter(|g| g.active() && !g.viewer())
            .map(row)
            .collect();
        let viewers: Vec<_> = p
            .guests
            .iter()
            .filter(|g| g.active() && g.viewer())
            .map(|g| {
                let mut v = row(g);
                v["paused"] = g.pause.is_some().into();
                v["pause"] = g.pause.map(Pause::word).into();
                v["talk"] = g.may_talk.into();
                v["can_play"] = g.meta.caps.iter().any(|c| c == "viewers").into();
                let asks = g.asks_seat(now);
                v["asks_seat"] = asks.is_some().into();
                v["asks_seat_s"] = asks.map(|d| d.as_secs()).into();
                v
            })
            .collect();
        (
            p.console.clone(),
            p.reach.clone(),
            inv,
            net,
            p.host_gone.is_none(),
            pending,
            guests,
            viewers,
            p.viewers_max(),
        )
    })
    // A private room ("Play from another device") is no Play Room: closed here too.
    .filter(|_| !with_party(&host_key(console), |p| p.private).unwrap_or(false));
    let Some((c, reach, inv, net, playing, pending, guests, viewers, viewers_max)) = party else {
        return serde_json::json!({
            "open": false,
            "settings": settings,
            "max_guests": MAX_GUESTS,
        });
    };
    let invite = inv.map(|i| {
        let expires_in_s = i.until.saturating_duration_since(now).as_secs();
        if !secrets {
            return serde_json::json!({ "expires_in_s": expires_in_s });
        }
        let code = i.code.clone();
        let full = invite_json(&c, &reach, Some(i), net, now);
        serde_json::json!({
            "code": code,
            "code_display": code_display(&code),
            "url": full["share"]["url"],
            "works": full["share"]["works"],
            "expires_in_s": expires_in_s,
        })
    });
    let room = with_party(&host_key(&c), |p| room_api::room_view(p, now));
    let front = with_party(&host_key(&c), |p| p.front_user.clone()).flatten();
    let mut v = serde_json::json!({
        "open": true,
        "playing": playing,
        "invite": invite,
        "pending": pending,
        "guests": guests,
        "viewers": viewers,
        "viewers_max": viewers_max,
        "settings": settings,
        "max_guests": MAX_GUESTS,
        "room": room,
        "session": {"user": front},
        "ps5_users": serde_json::Value::Null,
    });
    if let Some(extra) = with_party(&host_key(&c), |p| p.room_pick_json(now)) {
        quickplay::merge(&mut v, extra);
    }
    crate::join_comms::extend_state(&c, &mut v);
    if !secrets {
        if let Some(r) = v.get_mut("room").and_then(|r| r.as_object_mut()) {
            // The chat log stays with the host's own views (the paired app on the host's TV),
            // never the event feed.
            r.remove("chat_log");
        }
    }
    v
}

#[derive(serde::Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "console", alias = "host")]
    addr: String,
}

/// `GET /api/join?addr=`: Play Together on that console (`open` false when it is not).
pub async fn get_state(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<AddrQuery>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    touch_reach(&q.addr, &headers);
    // What the PS4's helper can do for a room, for the next look (`host_caps`).
    #[cfg(not(test))]
    if vpad::pads_due(&q.addr) {
        let c = q.addr.clone();
        tokio::spawn(async move { ask_pads(&c).await });
    }
    let mut v = state_json(&q.addr);
    // PS4Upload Play apps on this network joining a friend's internet room through this engine
    // now (join_net/bridge.rs).
    v["bridges"] = crate::join_net::bridge::count().into();
    Json(v).into_response()
}

/// `GET /api/join/routes?addr=`: how each guest on that console is connected and how well
/// (join_route.rs): the tiers' lines, each guest's way, tier and what its app measured, and the
/// checks socket's counts. Read-only, this computer (or `PS4UPLOAD_ALLOW_IP`) only.
pub async fn routes(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<AddrQuery>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    Json(crate::join_route::routes_json(&state_json(&q.addr))).into_response()
}

#[derive(serde::Deserialize)]
pub struct AddrBody {
    #[serde(alias = "console", alias = "host")]
    addr: String,
    /// `POST /api/join/open` only: "Create a Play Room"'s choices (other routes ignore it).
    #[serde(default)]
    room: Option<serde_json::Value>,
}

/// The room choices of an open, as a room change for `addr` (None: none sent). A `room` that is
/// not a room change is 400 `bad`, as `/api/join/room` answers it.
#[allow(clippy::result_large_err)]
fn open_choices(b: &AddrBody) -> Result<Option<room_api::RoomBody>, Response> {
    let Some(serde_json::Value::Object(o)) = &b.room else {
        return match &b.room {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(_) => Err(bad(StatusCode::BAD_REQUEST, "bad")),
        };
    };
    let mut o = o.clone();
    o.insert("addr".into(), b.addr.clone().into());
    serde_json::from_value(serde_json::Value::Object(o))
        .map(Some)
        .map_err(|_| bad(StatusCode::BAD_REQUEST, "bad"))
}

/// The choices that need the room open (`game`, `lock`), applied once it is.
fn open_only_choices(b: &AddrBody) -> Option<room_api::RoomBody> {
    let o = b.room.as_ref()?.as_object()?;
    let mut only = serde_json::Map::new();
    for k in ["game", "lock"] {
        if let Some(v) = o.get(k) {
            only.insert(k.into(), v.clone());
        }
    }
    if only.is_empty() {
        return None;
    }
    only.insert("addr".into(), b.addr.clone().into());
    serde_json::from_value(serde_json::Value::Object(only)).ok()
}

/// The host's request: how guests reach this engine now.
fn touch_reach(console: &str, headers: &HeaderMap) {
    let (port, web_base) = reach_from(headers);
    with_party(&host_key(console), |p| {
        p.reach.port = port;
        p.reach.web_base = web_base;
    });
}

/// What a `not_playing` refusal says beside the code, for a bug report: the console that was
/// asked for (`asked`), the console this engine is streaming as its session was started
/// (`streaming`, null when none runs) and whether that session is on its way out (`stopping`).
/// A stream on show with `streaming` null is a page showing another engine's session; a
/// `streaming` that is not `asked` is the panel and the stream naming the console differently.
fn not_playing_json(asked: &str, live: Option<(String, bool)>) -> serde_json::Value {
    serde_json::json!({
        "error": "not_playing",
        "asked": asked,
        "streaming": live.as_ref().map(|(host, _)| host),
        "stopping": live.is_some_and(|(_, stopping)| stopping),
    })
}

/// The `not_playing` refusal of [`open`], and a line in the log. The panel asks again every 2 s
/// while the stream starts, so the same finding is logged once a minute.
fn not_playing(asked: &str) -> Response {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let v = not_playing_json(asked, crate::room_rp::live_brief());
    let line = format!(
        "join: open asked for {asked}, no session runs for it (streaming: {}, stopping: {})",
        v["streaming"].as_str().unwrap_or("none"),
        v["stopping"]
    );
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let again = last
        .as_ref()
        .is_some_and(|(l, at)| *l == line && at.elapsed() < Duration::from_secs(60));
    if !again {
        crate::log_at!(Info, "together", "{line}");
        *last = Some((line, Instant::now()));
    }
    drop(last);
    (StatusCode::CONFLICT, Json(v)).into_response()
}

/// `POST /api/join/open {addr, room?}`: open Play Together for the session being played on `addr`,
/// with an invite ready (409 `not_playing` when none runs, with what the engine found instead:
/// `asked`, `streaming` (the console it is streaming, or null) and `stopping`; 409 `old_helper`
/// when the helper has
/// no guest controllers: "Update the helper to play together"; 502 when the console does not
/// answer). Opening an open one changes nothing, also while its host's stream restarts (a new
/// bitrate from the panel's "Lower to", #720): the party waits [`HOST_RESTART_WINDOW`] for them,
/// so the panel opened again before the new session is up gets that party, not `not_playing`.
/// (Nearby apps learn of it from the host app's mesh presence, which the app publishes from
/// `GET /api/join`.)
///
/// `room` (13.0.12): the choices of "Create a Play Room", as `POST /api/join/room` takes them
/// (`addr` is this body's). They are checked and kept before the room opens, so a room made
/// Public opens Public; a refusal answers as `/api/join/room` would and opens nothing. Before,
/// they were dropped: every new room opened with the last room's settings (Private by default),
/// and a room the host made Public never reached the Rooms list.
pub async fn open(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<AddrBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    let choices = match open_choices(&b) {
        Ok(c) => c,
        Err(r) => return r,
    };
    // Only once a stream runs: until then the answer is not_playing, and the client asks again.
    let playing = session_of(&b.addr).is_some() || with_party(&host_key(&b.addr), |_| ()).is_some();
    if let (Some(c), true) = (choices, playing) {
        match tokio::task::spawn_blocking(move || room_api::apply_room(&c)).await {
            Ok(Ok(())) => {}
            Ok(Err(resp)) => return *resp,
            Err(_) => return bad(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
        }
    }
    match open_party(&b.addr).await {
        Ok(()) => {
            touch_reach(&b.addr, &headers);
            // What belongs to the open room only (the game picked before playing, the lock).
            if let Some(only) = open_only_choices(&b) {
                let _ = tokio::task::spawn_blocking(move || room_api::apply_room(&only)).await;
            }
            Json(state_json(&b.addr)).into_response()
        }
        Err(OpenErr::NotPlaying) => not_playing(&b.addr),
    }
}

/// Why Play Together could not open.
pub(crate) enum OpenErr {
    /// No session runs for the console.
    NotPlaying,
}

/// Opens Play Together on `addr` (an open one stays as it is): what [`open`] and PS5Upload Play
/// (play_app.rs) do.
pub(crate) async fn open_party(addr: &str) -> Result<(), OpenErr> {
    open_party_for(addr, false).await
}

/// [`open_party`]; `for_ask`: for a friend who asks to play again, not by the host
/// ([`Party::for_ask`]).
async fn open_party_for(addr: &str, for_ask: bool) -> Result<(), OpenErr> {
    let key = host_key(addr);
    let Some(session) = session_of(addr) else {
        if with_room(&key, |p| p.for_ask &= for_ask).is_some() {
            return Ok(());
        }
        return Err(OpenErr::NotPlaying);
    };
    // Whether the helper has guest controllers (Players 2-4); without them a guest plays on the
    // session's own controller (room_rp.rs). Never a reason not to open.
    ask_pads(addr).await;
    // The host's name in rooms: theirs, never the machine's (join_room.rs `host_player`).
    let host_name = crate::join_room::host_player_now(&settings().room);
    keep_runtime();
    // (A private room held for the host's other device becomes this Play Room: that device stays.)
    let (created, was_private) = with_parties(|m| {
        if let Some(p) = m.get_mut(&key) {
            if p.private {
                p.private = false;
                p.room_code = take_end_code(addr, Instant::now());
                p.room.opened_at = Instant::now();
                p.host_name = host_name.clone();
                p.for_ask = for_ask;
                return (true, true);
            }
            p.for_ask &= for_ask;
            return (false, false);
        }
        let mut p = Party::new(addr, session, host_name, settings());
        p.for_ask = for_ask;
        m.insert(key.clone(), p);
        (true, false)
    });
    if created {
        let now = Instant::now();
        with_party(&key, |p| p.invite(false, now));
        crate::log_at!(Info, "together", "join: Play Together open on {addr}");
        if !was_private {
            spawn_watch(key);
        }
        room_api::hand_modes(addr, &settings().room);
        crate::join_net::lobby::changed();
    }
    Ok(())
}

/// `POST /api/join/close {addr}`: every guest out, invites void.
/// Closes Play Together on `addr`: every guest out, invites void. Whether one was open.
pub(crate) fn close_party(addr: &str) -> bool {
    let key = host_key(addr);
    let now = Instant::now();
    // The host's other device ("Play from another device") stays: only the room closes.
    let fx = with_parties(|m| match m.get_mut(&key) {
        Some(p) if p.private => None,
        Some(p) if p.self_device_in() => Some(p.close_to_private(now)),
        Some(_) => m.remove(&key).map(|mut p| p.close(now)),
        None => None,
    });
    let was = fx.is_some();
    // Closed by the host: no restart card, and the next room gets a new code.
    forget_end(addr);
    crate::join_comms::room_closed(addr);
    apply(addr, fx.unwrap_or_default());
    crate::join_net::lobby::changed();
    was
}

#[derive(serde::Deserialize)]
pub struct InviteBody {
    #[serde(alias = "console", alias = "host")]
    addr: String,
    /// A new key (the old link stops working).
    #[serde(default)]
    new: bool,
    /// Also an internet invite: a room on the signalling hub (`invite.internet.url`).
    #[serde(default)]
    internet: bool,
    /// The one link, as "Invites work" says: the internet invite when that is "anywhere" (and the
    /// hub address and certificate allow it), else the home network's; never refused for it.
    #[serde(default)]
    share: bool,
}

/// `POST /api/join/invite {addr, new?, internet?, share?}`: `{key, code, code_display, url, urls,
/// expires_in_s, share, internet}`. `share` is the one link to show (`share.url`, where it works:
/// `share.works` "anywhere" or "wifi", and `share.why` for the Wi-Fi: "setting", "offline" (the hub
/// can't be reached), "local"; see [`share_json`]). With `share` in the request the engine makes the
/// internet link when Settings › Play Together › Invites work says Anywhere, as `internet` does,
/// and quietly keeps to the home network's link otherwise. The same invite again while the room is open, unless `new` (the old link
/// and code stop working). With `internet`, also a link for friends anywhere (`internet.url`): the
/// engine opens a room on the signalling hub in the settings and the guest's browser connects to
/// it peer to peer (409 `internet_off` when the settings turned internet invites off, 409
/// `hub_url` when the hub address is not a `wss://` one). The hub's room stays open while
/// the invite lasts (as long as the Play Room) or an internet guest is in.
pub async fn invite(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<InviteBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    touch_reach(&b.addr, &headers);
    make_invite(&b.addr, b.new, b.internet, b.share)
}

/// [`invite`] once the host's request is checked: also PS5Upload Play's "New invite"
/// (play_app.rs), as the one link (`share`).
pub(crate) fn make_invite(addr: &str, new: bool, internet: bool, share: bool) -> Response {
    let b = InviteBody {
        addr: addr.to_string(),
        new,
        internet,
        share,
    };
    let s = settings();
    // The one link: the internet one when invites work anywhere and it can be made; otherwise the
    // home network's, never a refusal (`share` says which, and why).
    let internet = b.internet
        || (b.share
            && s.internet_invites
            && crate::join_net::hub_url_ok(&s.hub_url)
            && crate::join_net::fingerprint().is_some());
    if b.internet {
        if !s.internet_invites {
            return bad(StatusCode::CONFLICT, "internet_off");
        }
        if !crate::join_net::hub_url_ok(&s.hub_url) {
            return bad(StatusCode::CONFLICT, "hub_url");
        }
        if crate::join_net::fingerprint().is_none() {
            return bad(StatusCode::INTERNAL_SERVER_ERROR, "no_certificate");
        }
    }
    let now = Instant::now();
    let key = host_key(&b.addr);
    let made = with_room(&key, |p| {
        p.for_ask = false; // the host's own invite: their room now
        let inv = p.invite(b.new, now);
        // A room that closed by itself (the invite before this one lapsed with no internet guest
        // in) is gone for good: this invite gets a new one. Kept, it left every later invite on
        // the home network's link until Play Together was closed and opened again.
        if internet
            && inv.is_some()
            && p.internet
                .as_ref()
                .is_none_or(|r| r.url() != s.hub_url || r.ended())
        {
            let k = key.clone();
            p.internet = crate::join_net::hub::Room::start(
                crate::join_net::Kind::Join,
                Box::new(move || internet_wanted(&k)),
                s.hub_url.clone(),
            );
        }
        let net = p.internet_json(inv.as_ref());
        (inv, net, p.console.clone(), p.reach.clone())
    });
    // New link: a new code. The room's card carries its fingerprint (`ck`), so the hub finds the
    // room by the new code at once and by the old one no more; and the warning about many wrong
    // codes is over.
    if b.new {
        crate::join_room::clear_code_warning();
    }
    crate::join_net::lobby::changed();
    match made {
        None => bad(StatusCode::CONFLICT, "closed"),
        Some((None, ..)) => bad(StatusCode::INTERNAL_SERVER_ERROR, "no_random"),
        Some((inv, net, c, reach)) => Json(invite_json(&c, &reach, inv, net, now)).into_response(),
    }
}

/// The Play Together `key` still wants its internet room: open, with the invite current or an
/// internet guest still in (one coming back needs the hub to reconnect).
pub(crate) fn internet_wanted(key: &str) -> bool {
    let now = Instant::now();
    with_party(key, |p| {
        p.internet.is_some()
            && (p.current_invite(now).is_some()
                || p.owner_link.is_some()
                || p.guests.iter().any(|g| g.active() && g.net.is_some()))
    })
    .unwrap_or(false)
}

/// The open room whose "Play as me" link `key` is: (party key, console).
fn owner_room(key: &str) -> Option<(String, String)> {
    with_parties(|m| {
        m.iter()
            .find(|(_, p)| p.owner_key_is(key))
            .map(|(k, p)| (k.clone(), p.console.clone()))
    })
}

/// A hello with the room's "Play as me" key: the device that has the link is seated as the host
/// (no ask: the host made it for themselves). While the host's stream is not running (they
/// stopped, a restart) it waits here, told `{"stage": "waiting", "why": "host_stopped",
/// "owner": true}`, for as long as the room waits for the host. Nothing is started, woken or
/// launched for it. None: the socket closed while waiting.
async fn seat_owner<S: GuestSocket>(
    socket: &mut S,
    key: &str,
    console: &str,
    link: &str,
    name: &str,
    mut meta: Meta,
) -> Option<Admit> {
    let device = meta.who.tag_sha256.clone();
    let claim = with_party(key, |p| p.owner_claim(link, device.as_deref()))
        .unwrap_or(Err(OwnerRefusal::Key));
    if let Err(why) = claim {
        crate::log_at!(
            Info,
            "together",
            "join: a Play as me link for {console} was opened and refused ({})",
            why.word()
        );
        return Some(Admit::Refused("key"));
    }
    let still = |p: &Party| p.owner_key_is(link);
    let away =
        with_party(key, |p| p.host_gone.is_some()).unwrap_or(true) || session_of(console).is_none();
    if away {
        crate::log_at!(
            Info,
            "together",
            "join: Play as me on {console}: waiting for the host's stream to run"
        );
        if socket
            .send(say(serde_json::json!({
                "stage": "waiting", "why": "host_stopped", "owner": true,
            })))
            .await
            .is_err()
        {
            return None;
        }
        loop {
            let st = with_party(key, |p| (still(p), p.host_gone.is_none()));
            match st {
                None => return Some(Admit::Refused("closed")),
                Some((false, _)) => return Some(Admit::Refused("key")),
                Some((true, true)) if session_of(console).is_some() => break,
                Some(_) => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(WATCH_EVERY) => {}
                _ = closed(socket) => return None,
            }
        }
    }
    meta.via = Some(crate::join_room::Via::Invite);
    meta.group = None;
    meta.me = false;
    let now = Instant::now();
    let r = with_party(key, |p| {
        if !still(p) {
            return None;
        }
        p.admit_owner(name, meta.clone(), now)
    })
    .flatten();
    let Some((gid, fx)) = r else {
        return Some(Admit::Refused("closed"));
    };
    apply(console, fx);
    crate::log_at!(
        Info,
        "together",
        "join: Play as me: the host plays as themselves (Player 1, the stream's own controller) from another device on {console} (guest {gid})"
    );
    Some(Admit::New(console.to_string(), gid))
}

#[derive(serde::Deserialize)]
pub struct OwnerBody {
    #[serde(alias = "console", alias = "host")]
    addr: String,
}

/// `POST /api/join/owner {addr}`: "Play as me", a private link for the host's own device (the
/// host's API only, never a guest's). Whoever opens it plays as the host: the stream's own
/// controller (Player 1, the signed-in user), merged with the host's own controller here, with
/// no ask. One at a time: a new one ends the old one and whoever is on it. The first device that
/// opens it has it. Answers `{"owner_link": {url, works, lan_url, made_s, opened, guest}}` (as
/// `owner_link` in `GET /api/join`); 409 `closed` (no room open on `addr`), 500 `no_random`.
pub async fn owner_link(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<OwnerBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    touch_reach(&b.addr, &headers);
    make_owner_link(&b.addr)
}

/// [`owner_link`] once the host's request is checked.
pub(crate) fn make_owner_link(addr: &str) -> Response {
    let s = settings();
    // The internet link when invites work anywhere (the room's own hub room carries it), else
    // the home network's.
    let internet = s.internet_invites
        && crate::join_net::hub_url_ok(&s.hub_url)
        && crate::join_net::fingerprint().is_some();
    let now = Instant::now();
    let key = host_key(addr);
    let made = with_room(&key, |p| {
        let inv = p.invite(false, now);
        if internet
            && inv.is_some()
            && p.internet
                .as_ref()
                .is_none_or(|r| r.url() != s.hub_url || r.ended())
        {
            let k = key.clone();
            p.internet = crate::join_net::hub::Room::start(
                crate::join_net::Kind::Join,
                Box::new(move || internet_wanted(&k)),
                s.hub_url.clone(),
            );
        }
        let (_, fx) = p.make_owner_link(now)?;
        Some((fx, p.console.clone(), p.owner_link_json(now)))
    });
    match made {
        None => bad(StatusCode::CONFLICT, "closed"),
        Some(None) => bad(StatusCode::INTERNAL_SERVER_ERROR, "no_random"),
        Some(Some((fx, console, v))) => {
            apply(&console, fx);
            crate::log_at!(
                Info,
                "together",
                "join: Play as me: the host made a private link for their own device on {console}"
            );
            Json(serde_json::json!({ "owner_link": v })).into_response()
        }
    }
}

/// `POST /api/join/owner/end {addr}`: ends the host's "Play as me" link. It stops working, and
/// the device on it is told `{"bye": "ended"}` and let go (what it held is released). The host's
/// stream, the room and every other guest stay. `{"ok": true}` (also when there was none); 409
/// `closed` (no room open on `addr`).
pub async fn owner_end(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<OwnerBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    match end_owner(&b.addr) {
        Some(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        None => bad(StatusCode::CONFLICT, "closed"),
    }
}

/// Ends the "Play as me" link on `addr`: whether there was one (None: no room open).
pub(crate) fn end_owner(addr: &str) -> Option<bool> {
    let now = Instant::now();
    let (had, console, fx) = with_room(&host_key(addr), |p| {
        let had = p.owner_link.is_some();
        (had, p.console.clone(), p.end_owner_link(now))
    })?;
    apply(&console, fx);
    if had {
        crate::log_at!(
            Info,
            "together",
            "join: Play as me: the host ended their private link on {console}"
        );
    }
    Some(had)
}

#[derive(serde::Deserialize)]
pub struct DecideBody {
    id: u64,
    /// true, false, "group" (let every player from that PS5 in), "me" (the host's own device:
    /// Player 1) or "watch" (they asked to play: let them in as a viewer instead).
    allow: serde_json::Value,
}

/// The host's answer as `decide` takes it: true / false, "group", "me", "watch".
pub(crate) fn decision_from(v: &serde_json::Value) -> Option<Decision> {
    match v {
        serde_json::Value::Bool(true) => Some(Decision::Allow),
        serde_json::Value::Bool(false) => Some(Decision::Deny),
        serde_json::Value::String(s) if s == "group" => Some(Decision::AllowGroup),
        serde_json::Value::String(s) if s == "me" => Some(Decision::Me),
        serde_json::Value::String(s) if s == "watch" => Some(Decision::Watch),
        _ => None,
    }
}

/// `POST /api/join/decide {id, allow}`: answer a guest who asks. `allow: "watch"` lets someone
/// who asked to play in as a viewer instead: 409 `old_client` (their page or app is from before
/// viewers and would show a controller), `group` (another controller of a PS5 already in),
/// `no_viewers` (the room takes none), `viewers_full`.
pub async fn decide(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<DecideBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    let Some(d) = decision_from(&b.allow) else {
        return bad(StatusCode::BAD_REQUEST, "allow");
    };
    let found = with_parties(|m| {
        m.values()
            .find(|p| p.pending.iter().any(|a| a.id == b.id))
            .map(|p| p.console.clone())
    });
    let ok = match found {
        Some(console) => match decide_on(&console, b.id, d) {
            Ok(()) => true,
            Err(e @ ("not_own" | "old_client" | "group" | "no_viewers" | "viewers_full")) => {
                return bad(StatusCode::CONFLICT, e)
            }
            Err(_) => false,
        },
        None => false,
    };
    Json(serde_json::json!({ "ok": ok })).into_response()
}

#[derive(serde::Deserialize)]
pub struct PlayerBody {
    #[serde(alias = "console", alias = "host")]
    addr: String,
    player: u8,
}

/// Answers ask `id` on `addr` only (PS5Upload Play acts on its own console's Play Together). The
/// first answer wins: Err("already_answered") when the ask is no longer waiting (answered from
/// PS5Upload or another app, given up, timed out).
/// `d`: Allow, AllowGroup ("let all from that PS5 in"), Me ("It's me": only an ask from the
/// host's own device, Err("not_own") otherwise), Watch ("Let them watch": Err("old_client"),
/// "group", "no_viewers", "viewers_full" when that cannot be) or Deny.
pub(crate) fn decide_on(addr: &str, id: u64, d: Decision) -> Result<(), &'static str> {
    let found = with_party(&host_key(addr), |p| {
        let i = p.pending.iter().position(|a| a.id == id)?;
        if d == Decision::Me && !p.pending[i].meta.own {
            return Some(Err("not_own"));
        }
        // "Let them watch" for someone who asked to play: only a page or app that knows viewers
        // (an older one would be told "joined" and show a controller that does nothing), never
        // another controller of a PS5 already in, and only while a viewer's place is free. The
        // ask stays waiting when refused: the host can still say yes or no.
        if d == Decision::Watch && !p.pending[i].meta.viewer {
            let m = &p.pending[i].meta;
            if m.group.is_some() {
                return Some(Err("group"));
            }
            if !m.caps.iter().any(|c| c == "viewers") {
                return Some(Err("old_client"));
            }
        }
        // A yes that lets them in to watch (someone from Rooms where the only controller is the
        // host's, see `admit`) needs a viewer's place just the same.
        let m = &p.pending[i].meta;
        let watches = matches!(d, Decision::Allow | Decision::AllowGroup)
            && m.stranger()
            && m.caps.iter().any(|c| c == "viewers")
            && !vpad::has_pads(addr);
        if (d == Decision::Watch || watches) && !m.viewer {
            let (max, n) = (p.viewers_max(), p.viewers_in() as u8);
            if max == 0 {
                return Some(Err("no_viewers"));
            }
            if n >= max {
                return Some(Err("viewers_full"));
            }
        }
        if !matches!(d, Decision::Deny) {
            p.for_ask = false; // the host's yes: a room like any other from now on
        }
        Some(Ok(p.pending.remove(i)))
    })
    .flatten();
    let a = match found {
        Some(Ok(a)) => a,
        Some(Err(e)) => return Err(e),
        None => return Err("already_answered"),
    };
    let _ = a.answer.send(d);
    Ok(())
}

/// `POST /api/join/playing {addr, player}`: the host saw the guest pick a user ("They're in"):
/// PS and Create are blocked for them from now (when the setting is on).
pub async fn playing(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<PlayerBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    let ok = with_party(&host_key(&b.addr), |p| {
        p.guests
            .iter_mut()
            .find(|g| g.active() && !g.viewer() && g.player == b.player)
            .map(|g| g.playing = true)
            .is_some()
    })
    .unwrap_or(false);
    Json(serde_json::json!({ "ok": ok })).into_response()
}

/// `GET /api/join/profiles?addr=`: the profiles signed in on that console (`users`: `{id, name,
/// foreground}`, `foreground` the one in front: the host's own), what the host chose for each
/// guest's player (`seats`: `{player, user, name, owner}`), and the helper's companion that seats
/// guests in them (`companion`: running, starting, no_bind, unavailable, off; null when not asked
/// yet). Only signed-in profiles can be chosen (502 `unreachable` when the console does not
/// answer).
pub async fn profiles(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<AddrQuery>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    let c = q.addr.clone();
    let users = match tokio::task::spawn_blocking(move || link::port_for(&c).users(&c)).await {
        Ok(Ok(u)) => u,
        Ok(Err(e)) => return bad(StatusCode::BAD_GATEWAY, &format!("unreachable: {e:#}")),
        Err(e) => return bad(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    // A player's user signed out on the PS4 (after a restart, most often): their input stops and
    // their page says to wait, until it is signed in again (read here, as the host's page asks).
    users_seen(&q.addr, &users);
    let (companion, seats) = with_party(&host_key(&q.addr), |p| (p.companion.clone(), p.seats()))
        .unwrap_or((None, Vec::new()));
    Json(serde_json::json!({
        "users": users,
        "seats": seats,
        "companion": companion,
        "host_user": host_user(&q.addr).map(|(id, name)| serde_json::json!({"id": id, "name": name})),
    }))
    .into_response()
}

#[derive(serde::Deserialize, Default)]
pub struct SettingsBody {
    /// The console `guest_profiles` are for (user ids are that console's).
    #[serde(default, alias = "console", alias = "host")]
    addr: Option<String>,
    /// "Guests play as": the profile for each guest's player on `addr` (`{player: 2-4, user,
    /// name, owner}`), replacing the last; empty: the TV asks every guest.
    #[serde(default)]
    guest_profiles: Option<Vec<SeatProfile>>,
    #[serde(default)]
    block_system_buttons: Option<bool>,
    #[serde(default)]
    max_players: Option<u8>,
    #[serde(default)]
    stream_seat: Option<bool>,
    #[serde(default)]
    internet_invites: Option<bool>,
    /// "Invites work": "anywhere" or "wifi" (the same choice as `internet_invites`; this one wins).
    #[serde(default)]
    invites: Option<String>,
    #[serde(default)]
    hub_url: Option<String>,
    /// Where the guest pages are (`https://play.example.com/`); "" is the default.
    #[serde(default)]
    page_base: Option<String>,
    #[serde(default)]
    stun: Option<Vec<String>>,
    /// Back to the default: any of "hub_url", "page_base", "stun".
    #[serde(default)]
    reset: Option<Vec<String>>,
    #[serde(default)]
    upnp: Option<bool>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    video_track: Option<bool>,
    /// PS5Upload Play may find this computer on the LAN (UDP 19261, crate::play_discovery).
    #[serde(default)]
    play_discovery: Option<bool>,
}

/// A STUN server as the settings take it: `host:port`, a name or an address, nothing else.
fn stun_server_ok(s: &str) -> bool {
    let Some((host, port)) = s.rsplit_once(':') else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    port.parse::<u16>().is_ok_and(|p| p > 0)
        && !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

/// STUN servers as the settings keep them (a `stun:` prefix and empty entries dropped), or None
/// for more than 8 or one that is not `host:port`.
fn clean_stun(v: &[String]) -> Option<Vec<String>> {
    let v: Vec<String> = v
        .iter()
        .map(|x| x.trim().trim_start_matches("stun:").to_string())
        .filter(|x| !x.is_empty())
        .collect();
    (v.len() <= 8 && v.iter().all(|x| stun_server_ok(x))).then_some(v)
}

/// `b`'s changes made to the settings in `cell`, under its lock from the read to the store, so
/// two requests at once never lose one's change: the settings as stored and whether invites
/// worked anywhere before. `Err(field)` for a value refused, with nothing changed.
fn update_settings(
    cell: &Mutex<Option<Settings>>,
    b: &SettingsBody,
    d: &crate::room_env::Defaults,
) -> Result<(Settings, bool), &'static str> {
    let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = g.clone().unwrap_or_default();
    let was_anywhere = s.internet_invites;
    apply_body(&mut s, b, d)?;
    *g = Some(s.clone());
    Ok((s, was_anywhere))
}

/// `b`'s changes made to `s`; `Err(field)` at the first value refused.
fn apply_body(
    s: &mut Settings,
    b: &SettingsBody,
    d: &crate::room_env::Defaults,
) -> Result<(), &'static str> {
    if let Some(v) = b.block_system_buttons {
        s.block_system_buttons = v;
    }
    if let Some(v) = b.max_players {
        s.max_players = v.clamp(1, MAX_GUESTS);
    }
    if let Some(v) = b.stream_seat {
        s.stream_seat = v;
    }
    if let Some(v) = b.internet_invites {
        s.internet_invites = v;
    }
    match b.invites.as_deref() {
        None => {}
        Some("anywhere") => s.internet_invites = true,
        Some("wifi") => s.internet_invites = false,
        Some(_) => return Err("invites"),
    }
    if let Some(v) = &b.hub_url {
        let v = v.trim();
        if v.is_empty() {
            s.hub_url = d.hub_url.clone();
        } else if crate::join_net::hub_url_ok(v) {
            s.hub_url = v.to_string();
        } else {
            return Err("hub_url");
        }
    }
    if let Some(v) = &b.page_base {
        if v.trim().is_empty() {
            s.page_base = d.page_base.clone();
        } else {
            match crate::join_net::page_base(v) {
                Some(v) => s.page_base = v,
                None => return Err("page_base"),
            }
        }
    }
    if let Some(v) = &b.stun {
        match clean_stun(v) {
            Some(v) => s.stun = v,
            None => return Err("stun"),
        }
    }
    for what in b.reset.iter().flatten() {
        match what.as_str() {
            "hub_url" => s.hub_url = d.hub_url.clone(),
            "page_base" => s.page_base = d.page_base.clone(),
            "stun" => s.stun = d.stun.clone(),
            _ => return Err("reset"),
        }
    }
    if let Some(v) = b.upnp {
        s.upnp = v;
    }
    if let Some(v) = b.port {
        if !port_ok(v) {
            return Err("port");
        }
        s.port = v;
    }
    if let Some(v) = b.video_track {
        s.video_track = v;
    }
    if let Some(v) = b.play_discovery {
        s.play_discovery = v;
    }
    Ok(())
}

/// `POST /api/join/settings {block_system_buttons?, max_players?, stream_seat?,
/// invites?, internet_invites?, hub_url?, page_base?, stun?, reset?, upnp?, video_track?}`: the host's choices (every
/// console). Fewer players lets nobody go; it only stops new ones. `stream_seat` off moves a friend
/// on the stream's controller to a pad of their own. `invites` is "Invites work": "anywhere" (the
/// one link, through the hub) or "wifi" (the home network's link only; 400 `invites` otherwise),
/// the same choice as `internet_invites` on or off. Every setting here is kept across restarts
/// (and for the next Play Together) except `guest_profiles`.
/// "wifi" closes the internet rooms (guests already in keep playing). `hub_url` is the signalling hub (`wss://…`; 400 `hub_url`
/// otherwise), `page_base` where the guest pages are (`https://play.example.com/`: links open
/// `<page_base>join/`, `pad/` or `share/`; `http://` only to this computer, no query or fragment;
/// 400 `page_base` otherwise), `stun` the STUN servers (`host:port`, at most 8; empty: none),
/// `reset` a list of `hub_url`, `page_base` and `stun` to put back to the default (an empty
/// `hub_url` or `page_base` does the same; 400 `reset` for another name). The hub, page base and
/// STUN servers are kept across restarts while they differ from the default, which a self-hosted
/// engine may take from `PS4UPLOAD_HUB_URL` and `PS4UPLOAD_PAGE_BASE`; `settings.sources` says
/// which each is ("custom", "environment" or "default"). `upnp` is whether the
/// router is asked for a port, `video_track` whether internet guests get the picture as a video
/// track (new connections; the data channel otherwise), `play_discovery` whether PS5Upload Play
/// can find this computer on the LAN (UDP 19261).
///
/// `guest_profiles` with `addr` ("Guests play as" on that console): each guest's player gets the
/// profile the host chose (`{player: 2-4, user, name, owner}`; a player left out: the TV asks).
/// Only signed-in profiles can be seated. The host's own profile (the one in front) needs `owner`
/// true, the host's confirmation that the guest may use its saves and trophies (409
/// `owner_confirm` otherwise; `owner_unknown` when the console does not say which one is in front,
/// for any profile newly chosen without `owner`); 400 `addr` without a console, 400 `player`, `user` or `duplicate`
/// for a list that is not one profile per player.
pub async fn set_settings(
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<SettingsBody>,
) -> Response {
    if let Some(r) = guard(&peer, &headers) {
        return r;
    }
    apply_settings(b).await
}

/// The settings' revision: one more at each change, from PS5Upload or PS5Upload Play. The last
/// change wins; the revision tells everyone which one that was.
static SETTINGS_REV: AtomicU64 = AtomicU64::new(1);

/// The settings' revision now ([`SETTINGS_REV`]).
pub(crate) fn settings_rev() -> u64 {
    SETTINGS_REV.load(Ordering::Relaxed)
}

/// The settings change PS4Upload Play may make: Block PS, players, the stream's controller,
/// Invites work ("anywhere" or "wifi"). Answers as [`set_settings`] does.
pub(crate) async fn app_settings(
    block_system_buttons: Option<bool>,
    max_players: Option<u8>,
    stream_seat: Option<bool>,
    invites: Option<String>,
) -> Response {
    apply_settings(SettingsBody {
        block_system_buttons,
        max_players,
        stream_seat,
        invites,
        ..SettingsBody::default()
    })
    .await
}

/// [`set_settings`] once the request is checked.
async fn apply_settings(mut b: SettingsBody) -> Response {
    // "Guests play as" (a user per player number, set ahead) is gone: the host gives each player
    // a user as they join (`POST /api/join/assign`). An older app's list is read and left aside.
    if b.guest_profiles.take().is_some() {
        crate::log_at!(
            Info,
            "together",
            "join: an app sent \"Guests play as\" choices: not used any more (the host gives each player a user as they join)"
        );
    }
    let d = crate::room_env::defaults();
    let (s, was_anywhere) = match update_settings(&SETTINGS, &b, d) {
        Ok(v) => v,
        Err(why) => return bad(StatusCode::BAD_REQUEST, why),
    };
    let rev = SETTINGS_REV.fetch_add(1, Ordering::Relaxed) + 1;
    if ((b.internet_invites.is_some() || b.invites.is_some()) && s.internet_invites != was_anywhere)
        || b.port.is_some()
        || b.hub_url.is_some()
        || b.page_base.is_some()
        || b.stun.is_some()
        || b.reset.is_some()
        || b.block_system_buttons.is_some()
        || b.max_players.is_some()
        || b.stream_seat.is_some()
        || b.upnp.is_some()
        || b.video_track.is_some()
        || b.play_discovery.is_some()
    {
        save_invites(&s);
    }
    let fx = with_parties(|m| {
        m.values_mut()
            .map(|p| {
                p.settings = s.clone();
                if !s.internet_invites {
                    p.internet = None;
                }
                let fx = if s.stream_seat {
                    Vec::new()
                } else {
                    p.give_back_seat("the host turned it off")
                };
                (p.console.clone(), fx)
            })
            .collect::<Vec<_>>()
    });
    for (console, fx) in fx {
        apply(&console, fx);
    }
    // The room's lobby follows: off the hub (and out of its list) when invites work on the Wi-Fi
    // only, on the hub that is set now, back when they work anywhere again. And the router's port.
    crate::join_net::lobby::changed();
    crate::join_net::rtc::settings_changed();
    if !s.internet_invites {
        // The phone link's internet link too (phones already in keep playing).
        crate::pad_link::internet_off();
        crate::share::internet_off();
    }
    let mut out = serde_json::json!({ "settings": settings_view(&s), "rev": rev });
    if let Some(addr) = b.addr.as_deref().filter(|a| !a.trim().is_empty()) {
        out["guest_profiles"] =
            serde_json::json!(with_party(&host_key(addr), |p| p.seats()).unwrap_or_default());
    }
    Json(out).into_response()
}

/// The routes (lib.rs registers the same ones): the host API (this computer only) and the
/// guest's page and socket (the LAN).
#[cfg(test)]
pub(crate) fn router<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/join", get(page))
        .route("/api/join/ws", get(ws))
        .route("/api/join/bridge", get(bridge))
        .route("/api/join/relay", get(relay))
        .route("/api/join/signal", get(signal))
        .route("/api/join/probe", get(crate::join_route::probe))
        .route("/api/join/routes", get(routes))
        .route("/api/join", get(get_state))
        .route("/api/join/open", post(open))
        .route("/api/join/close", post(close))
        .route("/api/join/invite", post(invite))
        .route("/api/join/owner", post(owner_link))
        .route("/api/join/owner/end", post(owner_end))
        .route("/api/join/self", get(self_play::get_view))
        .route("/api/join/self/code", post(self_play::make_code))
        .route("/api/join/self/find", get(self_play::find))
        .route("/api/join/self/rename", post(self_play::rename))
        .route("/api/join/self/settings", post(self_play::set_settings))
        .route("/api/join/self/end", post(self_play::end))
        .route("/api/join/self/forget", post(self_play::forget))
        .route("/api/join/decide", post(decide))
        .route("/api/join/kick", post(kick))
        .route("/api/join/room", post(room))
        .route("/api/join/unblock", post(unblock))
        .route("/api/join/seat", post(seat))
        .route("/api/join/viewer", post(viewer_set))
        .route("/api/join/ready", post(room_api::ready))
        .route("/api/join/history", get(crate::join_history::get))
        .route(
            "/api/join/history/forget",
            post(crate::join_history::forget_route),
        )
        .route("/api/join/preview", get(preview))
        .route("/api/join/rooms", get(rooms_proxy))
        .route("/api/join/hub-status", get(crate::hub_status::route))
        .route("/api/join/rooms/status", get(rooms_status_proxy))
        .route("/api/join/rooms/art", get(rooms_art_proxy))
        .route("/api/join/rooms/find", get(rooms_find_proxy))
        .route("/api/join/rooms/{id}/preview", get(rooms_preview_proxy))
        .route("/api/join/playing", post(playing))
        .route("/api/join/settings", post(set_settings))
        .merge(crate::join_comms::router())
}

// ── The helper link ──────────────────────────────────────────────────────────────────────────────

pub(crate) mod link {
    //! One thread per console sends the guests' pads to the helper (`vpad.*`).

    use std::collections::{BTreeMap, HashMap};
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use crate::vpad::{
        self, bind_err, Ack, Bind, Companion, ConsoleUser, Opened, Output, PadState, StateItem,
    };
    use anyhow::Result;
    use tokio::sync::oneshot;

    use crate::room_rp::host_key;

    /// A change of a button is held at least this long before it is undone (a quick tap still
    /// reaches the game, which reads the pad once a frame).
    pub(crate) const HOLD: Duration = Duration::from_millis(16);
    /// A link with no slots ends after this long.
    const IDLE_END: Duration = Duration::from_secs(5);
    /// Commands taken before the link does what is due (states, heartbeats).
    const CMDS_PER_ROUND: usize = 64;
    /// Helper failures wait this long, doubling up to [`BACKOFF_MAX`].
    const BACKOFF_MIN: Duration = Duration::from_millis(250);
    const BACKOFF_MAX: Duration = Duration::from_secs(4);
    /// A pad the helper had and now refuses to make again (a user signed out, say) is given up
    /// after this long: the guest is told, rather than staying "playing" with dead input.
    pub(crate) const REOPEN_GIVE_UP: Duration = Duration::from_secs(30);
    /// The rumble and light bar are read this often while they change, else every
    /// [`OUTPUT_IDLE`].
    const OUTPUT_FAST: Duration = Duration::from_millis(50);
    const OUTPUT_IDLE: Duration = Duration::from_millis(250);
    /// After a change of rumble or light, reading stays fast this long.
    const OUTPUT_FAST_FOR: Duration = Duration::from_secs(1);

    /// The helper's answer to a body it could not read.
    const ERR_BAD_REQUEST: &str = "bad_request";

    /// A refusal about one pad (not the helper as a whole).
    fn slot_refusal(err: Option<&str>) -> bool {
        matches!(
            err,
            Some("vpad_not_open") | Some("vpad_not_owner") | Some(ERR_BAD_REQUEST)
        )
    }

    /// The helper (a test seam).
    pub(crate) trait Port: Send + Sync + 'static {
        /// `bind`: seat the pad in the user the host chose ([`vpad::Bind`]).
        fn open(
            &self,
            host: &str,
            slot: u8,
            token: &str,
            bind: Option<Bind>,
        ) -> Result<Option<Opened>>;
        fn states(&self, host: &str, items: &[StateItem]) -> Result<Option<Ack>>;
        fn hb(&self, host: &str, slot: u8, token: &str, live: bool) -> Result<Option<Ack>>;
        fn close(&self, host: &str, slot: u8, token: &str) -> Result<Option<Ack>>;
        fn output(&self, host: &str, slot: u8) -> Result<Option<Output>>;
        fn status(&self, host: &str) -> Result<Option<serde_json::Value>>;
        /// Keeps the helper's vinput companion up for binds (`vpad.hb {"companion": true}`).
        fn companion(&self, _host: &str) -> Result<Option<Companion>> {
            Ok(None)
        }
        /// The users signed in on the console.
        fn users(&self, _host: &str) -> Result<Vec<ConsoleUser>> {
            Ok(Vec::new())
        }
        /// A notification on the console's screen (the helper's `toast.send`).
        fn toast(&self, _host: &str, _title: &str, _body: &str) -> Result<()> {
            Ok(())
        }
    }

    struct HelperPort;

    impl Port for HelperPort {
        fn open(
            &self,
            host: &str,
            slot: u8,
            token: &str,
            bind: Option<Bind>,
        ) -> Result<Option<Opened>> {
            vpad::open_with(host, slot, token, None, bind)
        }
        fn companion(&self, host: &str) -> Result<Option<Companion>> {
            vpad::companion(host)
        }
        fn users(&self, host: &str) -> Result<Vec<ConsoleUser>> {
            vpad::users(host)
        }
        fn states(&self, host: &str, items: &[StateItem]) -> Result<Option<Ack>> {
            vpad::states(host, items)
        }
        fn hb(&self, host: &str, slot: u8, token: &str, live: bool) -> Result<Option<Ack>> {
            vpad::hb(host, slot, token, live)
        }
        fn close(&self, host: &str, slot: u8, token: &str) -> Result<Option<Ack>> {
            vpad::close(host, slot, token)
        }
        fn output(&self, host: &str, slot: u8) -> Result<Option<Output>> {
            vpad::output(host, slot)
        }
        fn status(&self, host: &str) -> Result<Option<serde_json::Value>> {
            vpad::status(host)
        }
        fn toast(&self, host: &str, title: &str, body: &str) -> Result<()> {
            crate::room_rp::toast(host, &format!("{title}: {body}"));
            Ok(())
        }
    }

    #[cfg(test)]
    pub(crate) static TEST_PORTS: Mutex<Option<HashMap<String, Arc<dyn Port>>>> = Mutex::new(None);

    /// A stand-in helper for a console that is not there: a recorded session played as a live
    /// host (rp_dev_replay.rs, a test engine only). Set once, at start.
    static DEV_PORTS: Mutex<Option<HashMap<String, Arc<dyn Port>>>> = Mutex::new(None);

    /// The helper port for `console` (a test may put a fake one in).
    /// A test put a fake helper in for `console`.
    #[cfg(test)]
    pub(crate) fn has_test_port(console: &str) -> bool {
        TEST_PORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|m| m.contains_key(&host_key(console)))
    }

    pub(crate) fn port_for(console: &str) -> Arc<dyn Port> {
        #[cfg(test)]
        {
            let g = TEST_PORTS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = g.as_ref().and_then(|m| m.get(&host_key(console))) {
                return p.clone();
            }
        }
        {
            let g = DEV_PORTS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = g.as_ref().and_then(|m| m.get(&host_key(console))) {
                return p.clone();
            }
        }
        Arc::new(HelperPort)
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum OpenResult {
        /// The pad is there (no profile was chosen for the player: the console asks who it is).
        Ok,
        /// The pad is there, seated in the profile the host chose (this user id): the console
        /// does not ask.
        Seated(u32),
        /// The pad is there, but the profile the host chose could not be given to it: the console
        /// asks who it is, as without a choice. Why: [`Unseated`] notes.
        Unseated(&'static str),
        /// The pad is there, and was already: the helper still had it for this token (a close
        /// that never reached it, the helper unreachable then). It is the same pad, with whoever
        /// the console signed in on it: the guest's picking stands as it was (a pad treated as new
        /// gave a guest signed in on it their PS button back).
        Kept,
        /// Another owner holds the slot.
        Busy,
        /// The helper has no Play Together.
        OldHelper,
        Failed(String),
    }

    impl OpenResult {
        /// The pad is there.
        pub(crate) fn is_ok(&self) -> bool {
            matches!(
                self,
                OpenResult::Ok | OpenResult::Seated(_) | OpenResult::Unseated(_) | OpenResult::Kept
            )
        }

        /// The guest's refusal for it.
        pub(crate) fn why(&self) -> &'static str {
            match self {
                OpenResult::Ok
                | OpenResult::Seated(_)
                | OpenResult::Unseated(_)
                | OpenResult::Kept => "ok",
                OpenResult::Busy => "full",
                OpenResult::OldHelper => "old_helper",
                OpenResult::Failed(_) => "unreachable",
            }
        }
    }

    /// Why a chosen profile was not given to the pad ([`OpenResult::Unseated`]).
    pub(crate) mod unseated {
        /// The helper's companion was still starting after [`super::BIND_WAIT`].
        pub const STARTING: &str = "starting";
        /// The helper cannot bind (no companion, or its libSceMbus did not start).
        pub const UNAVAILABLE: &str = "unavailable";
        /// The profile is not signed in on the console.
        pub const SIGNED_OUT: &str = "signed_out";
        /// The console did not say who is signed in.
        pub const UNKNOWN: &str = "unknown";
        /// The profile is the one in front (the host's own) and the host did not confirm it.
        pub const OWNER: &str = "owner";
        /// The console did not take the bind.
        pub const FAILED: &str = "failed";
        /// The helper is too old to bind.
        pub const OLD_HELPER: &str = "old_helper";
    }

    /// The note for a seat the helper refused ([`bind_err`]).
    fn unseated_note(err: &str) -> &'static str {
        match err {
            bind_err::STARTING => unseated::STARTING,
            bind_err::SIGNED_OUT => unseated::SIGNED_OUT,
            bind_err::UNKNOWN => unseated::UNKNOWN,
            bind_err::OWNER => unseated::OWNER,
            _ => unseated::UNAVAILABLE,
        }
    }

    /// A seat the helper says is starting is asked again this often, for [`BIND_WAIT`] at most
    /// (then the pad is made without it: the console asks).
    const BIND_RETRY: Duration = Duration::from_millis(250);
    pub(crate) const BIND_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });

    pub(crate) enum Cmd {
        /// Make (or keep) Player `slot`'s pad for `token`, seated in `bind`'s user when the host
        /// chose one.
        Open {
            slot: u8,
            token: String,
            bind: Option<Bind>,
            reply: oneshot::Sender<OpenResult>,
        },
        /// The guest's latest state. Like every command about a pad, for the pad `token` owns
        /// only: a guest let go (kicked) can have one on its way still, and the slot may be the
        /// next guest's by then.
        State {
            slot: u8,
            token: String,
            state: PadState,
        },
        /// Let go of everything (the guest's socket closed).
        Neutral { slot: u8, token: String },
        /// Remove the pad (its guest left, or an open its guest stopped waiting for).
        Close { slot: u8, token: String },
        /// The user a pad is seated in from now on (a player picked one on the TV): a pad made
        /// again (the helper restarted) is seated in it, with no picker. Nothing is made now.
        Want {
            slot: u8,
            token: String,
            bind: Option<Bind>,
        },
    }

    /// What the link tells join.rs.
    #[derive(Debug, PartialEq)]
    pub(crate) enum Event {
        /// The game changed Player `slot`'s rumble or light bar.
        Output { slot: u8, out: Output },
        /// The pad was made anew (the helper restarted): `seat` says whether it is seated in the
        /// host's chosen profile again ([`OpenResult::Seated`]) or the console asks the guest who
        /// they are ([`OpenResult::Ok`], [`OpenResult::Unseated`]).
        Reopened { slot: u8, seat: OpenResult },
        /// The helper no longer has the slot for us and cannot make it again.
        Lost { slot: u8 },
        /// The helper read who sits in Player `slot`'s pad (13.0 helpers, `vpad.hb`): a user other
        /// than the one it was made for (a pick), once per change.
        Owner { slot: u8, user: Option<u32> },
        /// The helper's reading of who sits in Player `slot`'s pad changed (`vpad.hb` `user`, 0:
        /// nobody yet): every change, with the user the pad was made for and how old the
        /// helper's reading was (ms). Play Rooms undo a pick of a user in use from it.
        Seen {
            slot: u8,
            user: u32,
            made_for: Option<u32>,
            seen_ms: Option<i64>,
        },
        /// What the console did with Player `slot`'s states so far: put on the pad (`taken`) or
        /// refused (`refused`, `err` the last refusal's errno when the helper said it). Told on
        /// the first state taken, on every refusal at most every [`IO_TELL_EVERY`], and that
        /// often while the counts change.
        Io {
            slot: u8,
            taken: u64,
            refused: u64,
            err: Option<i32>,
        },
    }

    /// How often [`Event::Io`] is told at most while the counts change (the first state taken
    /// and the first refusal are told at once).
    pub(crate) const IO_TELL_EVERY: Duration = Duration::from_secs(10);

    pub(crate) type EventFn = Arc<dyn Fn(Event) + Send + Sync>;

    /// One slot's input: the latest state from the guest, the last one the console got, and the
    /// presses and releases since (so none is lost to coalescing).
    #[derive(Clone, Debug)]
    pub(crate) struct SlotIo {
        pub sent: PadState,
        pub latest: PadState,
        /// Buttons that went down / up in the guest's states since the last send.
        down: u32,
        up: u32,
        /// When each button last changed in what was sent.
        changed_at: [Option<Instant>; 32],
        /// Send even if equal (a new pad starts neutral and must get the latest).
        force: bool,
    }

    impl Default for SlotIo {
        fn default() -> Self {
            SlotIo {
                sent: PadState::NEUTRAL,
                latest: PadState::NEUTRAL,
                down: 0,
                up: 0,
                changed_at: [None; 32],
                force: false,
            }
        }
    }

    impl SlotIo {
        pub(crate) fn push(&mut self, s: PadState) {
            self.down |= s.buttons & !self.latest.buttons;
            self.up |= self.latest.buttons & !s.buttons;
            self.latest = s;
        }

        /// What to send now (None: nothing new, or a hold must run out first), and when to look
        /// again for a change still held back.
        ///
        /// Latest wins, except for the buttons: a button pressed and released between two sends
        /// is sent pressed first (and released at least [`HOLD`] later); one released and
        /// pressed again is sent released first. A button the console just saw change keeps its
        /// state for [`HOLD`] before it changes back; sticks, triggers and touch still go at once.
        pub(crate) fn plan(&self, now: Instant) -> (Option<PadState>, Option<Instant>) {
            let latest = self.latest.buttons;
            let sent = self.sent.buttons;
            let mut b = latest;
            b |= self.down & !latest & !sent; // pressed and released since: send the press
            b &= !(self.up & latest & sent); // released and pressed again: send the release
            let mut later: Option<Instant> = None;
            let diff = b ^ sent;
            for (bit, at) in self.changed_at.iter().enumerate() {
                let m = 1u32 << bit;
                if diff & m == 0 {
                    continue;
                }
                if let Some(t) = *at {
                    let until = t + HOLD;
                    if until > now {
                        b ^= m; // keep what the console has until the hold runs out
                        later = Some(later.map_or(until, |l: Instant| l.min(until)));
                    }
                }
            }
            if b != latest && later.is_none() {
                // an edge goes now, the latest follows once it has been held
                later = Some(now + HOLD);
            }
            let mut cand = self.latest.clone();
            cand.buttons = b;
            let send = (self.force || cand != self.sent).then_some(cand);
            (send, later)
        }

        /// `s` reached the console.
        pub(crate) fn commit(&mut self, s: PadState, now: Instant) {
            let diff = s.buttons ^ self.sent.buttons;
            for (bit, at) in self.changed_at.iter_mut().enumerate() {
                if diff & (1 << bit) != 0 {
                    *at = Some(now);
                }
            }
            self.sent = s;
            self.down = 0;
            self.up = 0;
            self.force = false;
        }
    }

    struct Slot {
        token: String,
        opened: bool,
        handle: Option<i64>,
        /// The profile the host chose for this player: every open (a reopen too) asks for it.
        want: Option<Bind>,
        /// This open asks for `want` (false after the helper refused it: made without, the
        /// console asks).
        try_bind: bool,
        /// Why `want` was not given to the pad, while it is not.
        note: Option<&'static str>,
        /// The pad is seated in `want`'s user.
        seated: bool,
        /// Its last open found the pad still there for this token (`resumed`): see
        /// [`OpenResult::Kept`].
        kept: bool,
        /// A seat the helper said is starting is asked again until this.
        bind_until: Option<Instant>,
        /// The next open no sooner than this.
        open_at: Instant,
        waiters: Vec<oneshot::Sender<OpenResult>>,
        seq: u32,
        io: SlotIo,
        /// Since when the helper has refused to make this pad again.
        refused_since: Option<Instant>,
        /// The guest is connected and sending: heartbeats say `live` (the helper keeps a held
        /// stick held). False while they reconnect (the pad stays, neutral).
        live: bool,
        last_call: Instant,
        last_input: Instant,
        out_last: Option<Output>,
        /// The last owner reading the helper gave (`vpad.hb` `has_user`), to tell a change.
        owner_seen: Option<bool>,
        /// The last user the helper read on the pad (`vpad.hb` `user`), to tell a change.
        user_seen: Option<u32>,
        out_due: Instant,
        out_fast_until: Instant,
        /// States the console took and refused (the last refusal's errno), and when they were
        /// last told ([`Event::Io`]) and as what.
        taken: u64,
        refused: u64,
        err: Option<i32>,
        io_told: Option<(Instant, u64, u64)>,
    }

    impl Slot {
        fn new(token: String, want: Option<Bind>, now: Instant) -> Self {
            Slot {
                token,
                opened: false,
                handle: None,
                want,
                try_bind: want.is_some(),
                note: None,
                seated: false,
                kept: false,
                bind_until: None,
                open_at: now,
                waiters: Vec::new(),
                seq: 0,
                io: SlotIo::default(),
                refused_since: None,
                live: false,
                last_call: now,
                last_input: now,
                out_last: None,
                owner_seen: None,
                user_seen: None,
                out_due: now,
                out_fast_until: now,
                taken: 0,
                refused: 0,
                err: None,
                io_told: None,
            }
        }

        /// [`Event::Io`] when due: the first state taken, the first refusal, else at most every
        /// [`IO_TELL_EVERY`] while the counts change.
        fn io_due(&mut self, slot: u8, now: Instant) -> Option<Event> {
            let due = match self.io_told {
                None => true,
                Some((_, _, 0)) if self.refused > 0 => true,
                Some((at, t, r)) => {
                    (t, r) != (self.taken, self.refused)
                        && now.saturating_duration_since(at) >= IO_TELL_EVERY
                }
            };
            if !due {
                return None;
            }
            self.io_told = Some((now, self.taken, self.refused));
            Some(Event::Io {
                slot,
                taken: self.taken,
                refused: self.refused,
                err: self.err,
            })
        }

        /// What an open of this pad answers.
        fn result(&self) -> OpenResult {
            match (self.want, self.seated, self.note) {
                (Some(b), true, _) => OpenResult::Seated(b.user),
                _ if self.kept => OpenResult::Kept,
                (Some(_), false, note) => OpenResult::Unseated(note.unwrap_or(unseated::FAILED)),
                (None, ..) => OpenResult::Ok,
            }
        }

        /// The next open asks for the chosen profile again (a reopen: the helper restarted).
        fn bind_again(&mut self) {
            self.try_bind = self.want.is_some();
            self.bind_until = None;
        }
    }

    pub(crate) struct LinkState {
        host: String,
        port: Arc<dyn Port>,
        events: EventFn,
        slots: BTreeMap<u8, Slot>,
        /// Pads to remove: (slot, token).
        closing: Vec<(u8, String)>,
        retry_at: Option<Instant>,
        backoff: Duration,
        /// Look again at this time for held-back input.
        wake_at: Option<Instant>,
        pub(crate) calls: u64,
    }

    impl LinkState {
        pub(crate) fn new(host: &str, port: Arc<dyn Port>, events: EventFn) -> Self {
            LinkState {
                host: host.to_string(),
                port,
                events,
                slots: BTreeMap::new(),
                closing: Vec::new(),
                retry_at: None,
                backoff: Duration::ZERO,
                wake_at: None,
                calls: 0,
            }
        }

        pub(crate) fn idle(&self) -> bool {
            self.slots.is_empty() && self.closing.is_empty()
        }

        pub(crate) fn on_cmd(&mut self, c: Cmd, now: Instant) {
            match c {
                Cmd::Open {
                    slot,
                    token,
                    bind,
                    reply,
                } => {
                    if let Some(s) = self.slots.get_mut(&slot) {
                        if s.token == token && s.want != bind {
                            // The same guest, another profile (the host changed it while they
                            // were away): the helper keeps a pad in the profile it was made for,
                            // so the pad goes and is made again in the new one.
                            if let Some(old) = self.slots.remove(&slot) {
                                for w in old.waiters {
                                    let _ = w.send(OpenResult::Failed("replaced".into()));
                                }
                                self.closing.push((slot, old.token));
                            }
                            let mut s = Slot::new(token, bind, now);
                            s.waiters.push(reply);
                            self.slots.insert(slot, s);
                            return;
                        }
                        if s.token == token {
                            if s.opened {
                                let _ = reply.send(s.result());
                            } else {
                                s.waiters.push(reply);
                            }
                            return;
                        }
                        // a new owner for the slot: the old pad goes first
                        if let Some(old) = self.slots.remove(&slot) {
                            self.closing.push((slot, old.token));
                        }
                    }
                    let mut s = Slot::new(token, bind, now);
                    s.waiters.push(reply);
                    self.slots.insert(slot, s);
                }
                Cmd::State { slot, token, state } => {
                    if let Some(s) = self.slots.get_mut(&slot).filter(|s| s.token == token) {
                        s.io.push(state);
                        s.last_input = now;
                        s.live = true;
                    }
                }
                Cmd::Neutral { slot, token } => {
                    if let Some(s) = self.slots.get_mut(&slot).filter(|s| s.token == token) {
                        s.io.push(PadState::NEUTRAL);
                        s.last_input = now;
                        s.live = false;
                    }
                }
                Cmd::Close { slot, token } => {
                    if self.slots.get(&slot).is_some_and(|s| s.token == token) {
                        self.remove(slot);
                    }
                }
                Cmd::Want { slot, token, bind } => {
                    if let Some(s) = self.slots.get_mut(&slot).filter(|s| s.token == token) {
                        s.want = bind;
                        s.try_bind = bind.is_some();
                    }
                }
            }
        }

        fn remove(&mut self, slot: u8) {
            if let Some(s) = self.slots.remove(&slot) {
                for w in s.waiters {
                    let _ = w.send(OpenResult::Failed("closed".into()));
                }
                self.closing.push((slot, s.token));
            }
        }

        fn ok(&mut self) {
            self.backoff = Duration::ZERO;
            self.retry_at = None;
        }

        /// The helper could not be reached: wait, then open every pad again (a no-op for a pad
        /// it still has; a restarted helper makes them anew).
        fn fail(&mut self, now: Instant) {
            self.backoff = (self.backoff * 2).clamp(BACKOFF_MIN, BACKOFF_MAX);
            self.retry_at = Some(now + self.backoff);
            for s in self.slots.values_mut() {
                s.opened = false;
                s.bind_again();
            }
        }

        /// Does what is due: opens, closes, states, guest silence, heartbeats, rumble and light.
        pub(crate) fn tick(&mut self, now: Instant) {
            if self.retry_at.is_some_and(|t| t > now) {
                return;
            }
            self.wake_at = None;
            // Closes first (best effort): a slot let go and taken by a new guest in the same
            // round is free on the helper before the new pad is opened.
            for (slot, token) in std::mem::take(&mut self.closing) {
                self.calls += 1;
                let _ = self.port.close(&self.host, slot, &token);
            }
            // Opens.
            let to_open: Vec<(u8, String, Option<Bind>)> = self
                .slots
                .iter()
                .filter(|(_, s)| !s.opened && s.open_at <= now)
                .map(|(k, s)| (*k, s.token.clone(), s.want.filter(|_| s.try_bind)))
                .collect();
            for (slot, token, bind) in to_open {
                self.calls += 1;
                let r = self.port.open(&self.host, slot, &token, bind);
                let Some(s) = self.slots.get_mut(&slot) else {
                    continue;
                };
                let first = !s.waiters.is_empty() || s.handle.is_none();
                match r {
                    Ok(Some(o)) if o.ok => {
                        // The seat: asked for and taken, asked for and not (the console asks),
                        // or not asked this time (refused before: the note says why).
                        if bind.is_some() {
                            s.seated = o.bound == Some(true);
                            s.note = match o.bound {
                                Some(true) => None,
                                Some(false) => Some(unseated::FAILED),
                                None => Some(unseated::OLD_HELPER),
                            };
                        } else {
                            s.seated = false;
                        }
                        s.bind_until = None;
                        // a new pad where we had one: the helper restarted (or dropped it)
                        let had = s.handle.is_some();
                        let reopened = had
                            && (o.resumed == Some(false)
                                || (o.resumed.is_none() && s.handle != Some(o.handle)));
                        s.opened = true;
                        s.kept = o.resumed == Some(true);
                        s.refused_since = None;
                        s.handle = Some(o.handle);
                        s.last_call = now;
                        // every open (and resume) starts the helper's seq for the slot again
                        s.seq = 0;
                        if reopened {
                            // a new pad starts neutral, with nobody read on it yet
                            s.io.sent = PadState::NEUTRAL;
                            s.user_seen = None;
                            s.owner_seen = None;
                        }
                        if reopened || (had && o.resumed == Some(true)) {
                            // It gets the latest at once: a new pad starts neutral, and a
                            // resumed one may have been let go by the watchdog in the gap.
                            s.io.force = true;
                        }
                        let waited = !s.waiters.is_empty();
                        let res = s.result();
                        let mut told = false;
                        for w in s.waiters.drain(..) {
                            told |= w.send(res.clone()).is_ok();
                        }
                        self.ok();
                        if waited && !told {
                            // made after its guest stopped waiting (a slow helper): nobody will
                            // play it, so it goes rather than being kept alive by heartbeats
                            self.remove(slot);
                            continue;
                        }
                        if reopened {
                            (self.events)(Event::Reopened { slot, seat: res });
                        }
                    }
                    Ok(Some(o))
                        if bind.is_some() && o.err.as_deref().is_some_and(bind_err::is_bind) =>
                    {
                        // The seat was refused with nothing made. Starting: asked again for a
                        // while. Otherwise (or too long): the pad is made without it (the console
                        // asks), at once.
                        let err = o.err.unwrap_or_default();
                        if err == bind_err::STARTING
                            && now < *s.bind_until.get_or_insert(now + BIND_WAIT)
                        {
                            s.open_at = now + BIND_RETRY;
                        } else {
                            s.try_bind = false;
                            s.seated = false;
                            s.note = Some(unseated_note(&err));
                            s.open_at = now;
                        }
                        self.ok();
                    }
                    Ok(Some(o)) => {
                        let busy = o.err.as_deref() == Some(vpad::ERR_BUSY);
                        if !busy && !first {
                            // a reopen the helper refused for now: try again later, for a while
                            let since = *s.refused_since.get_or_insert(now);
                            if now.saturating_duration_since(since) < REOPEN_GIVE_UP {
                                self.fail(now);
                                return;
                            }
                        }
                        let res = if busy {
                            OpenResult::Busy
                        } else {
                            OpenResult::Failed(o.err.unwrap_or_else(|| "refused".into()))
                        };
                        self.ok();
                        self.drop_slot(slot, res, first);
                    }
                    Ok(None) => {
                        self.ok();
                        self.drop_slot(slot, OpenResult::OldHelper, first);
                    }
                    Err(e) => {
                        if first {
                            self.drop_slot(slot, OpenResult::Failed(format!("{e:#}")), true);
                        }
                        self.fail(now);
                        return;
                    }
                }
            }
            // Guest silence: the helper keeps a pad we heartbeat, so a guest that went quiet is
            // let go here.
            for s in self.slots.values_mut() {
                if s.live && now.duration_since(s.last_input) >= vpad::NEUTRAL_AFTER {
                    s.io.push(PadState::NEUTRAL);
                    s.live = false;
                }
            }
            // States: every slot with something to send, in one call.
            let mut items = Vec::new();
            let mut wake: Option<Instant> = None;
            for (slot, s) in self.slots.iter().filter(|(_, s)| s.opened) {
                let (send, later) = s.io.plan(now);
                if let Some(l) = later {
                    wake = Some(wake.map_or(l, |w: Instant| w.min(l)));
                }
                if let Some(st) = send {
                    items.push(StateItem {
                        slot: *slot,
                        token: s.token.clone(),
                        seq: s.seq.wrapping_add(1),
                        state: st,
                    });
                }
            }
            self.wake_at = wake;
            if !items.is_empty() {
                self.calls += 1;
                match self.port.states(&self.host, &items) {
                    Ok(Some(a)) if a.ok => {
                        self.ok();
                        for it in items {
                            let err = a.failed.iter().find(|f| f.slot == it.slot);
                            self.sent(
                                it,
                                err.map(|f| f.err.as_str()),
                                err.and_then(|f| f.code),
                                now,
                            );
                        }
                    }
                    Ok(Some(a)) if a.err.as_deref() == Some(ERR_BAD_REQUEST) => {
                        // The helper could not read one item and refused the batch: that is
                        // no lost link (no backoff, no reopening, heartbeats go on). Each goes
                        // alone, so one guest's state cannot hold back the others'.
                        self.ok();
                        if !self.one_by_one(items, now) {
                            self.fail(now);
                            return;
                        }
                    }
                    Ok(Some(a))
                        if items.len() == 1
                            && (slot_refusal(a.err.as_deref())
                                || a.err.as_deref() == Some(vpad::ERR_FAILED)) =>
                    {
                        // one state (`vpad.state`) refused for its pad alone (the console's
                        // insert failing is about that pad too, not the helper)
                        self.ok();
                        if let Some(it) = items.into_iter().next() {
                            self.sent(it, a.err.as_deref(), a.code, now);
                        }
                    }
                    Ok(Some(_)) | Ok(None) => {
                        // the helper does not know a slot (restarted): open them again, after
                        // a pause so a helper that keeps refusing is not asked in a loop
                        self.fail(now);
                        return;
                    }
                    Err(_) => {
                        self.fail(now);
                        return;
                    }
                }
            }
            // Heartbeats.
            let due: Vec<(u8, String, bool)> = self
                .slots
                .iter()
                .filter(|(_, s)| s.opened && now.duration_since(s.last_call) >= vpad::HEARTBEAT)
                .map(|(k, s)| (*k, s.token.clone(), s.live))
                .collect();
            for (slot, token, live) in due {
                self.calls += 1;
                match self.port.hb(&self.host, slot, &token, live) {
                    Ok(Some(a)) if a.ok => {
                        self.ok();
                        if let Some(s) = self.slots.get_mut(&slot) {
                            s.last_call = now;
                            if a.neutral == Some(true) {
                                // The helper let go after a gap (this thread was held up by
                                // another call or the network): what the guest still holds
                                // (a stick, R2) goes again, though it hasn't changed.
                                s.io.force = true;
                            }
                            // Who sits in the pad (a 13.0 helper): a pick of another user than
                            // the one it was made for is told once.
                            // Every change of the user read on it (Play Rooms' undo of a pick of
                            // a user in use), before the pick itself is told.
                            if let Some(u) = a.user.filter(|u| Some(*u) != s.user_seen) {
                                s.user_seen = Some(u);
                                (self.events)(Event::Seen {
                                    slot,
                                    user: u,
                                    made_for: a.made_for,
                                    seen_ms: a.seen_ms,
                                });
                            }
                            if a.has_user.is_some() && a.has_user != s.owner_seen {
                                s.owner_seen = a.has_user;
                                if a.has_user == Some(true) {
                                    (self.events)(Event::Owner { slot, user: a.user });
                                }
                            }
                        }
                    }
                    Ok(Some(a)) if slot_refusal(a.err.as_deref()) => {
                        // this one pad (not the helper): open it again, the others go on
                        self.ok();
                        if let Some(s) = self.slots.get_mut(&slot) {
                            s.opened = false;
                            s.bind_again();
                            s.last_call = now;
                        }
                    }
                    Ok(_) | Err(_) => {
                        self.fail(now);
                        return;
                    }
                }
            }
            // Rumble and light bar.
            let due: Vec<u8> = self
                .slots
                .iter()
                .filter(|(_, s)| s.opened && s.out_due <= now)
                .map(|(k, _)| *k)
                .collect();
            for slot in due {
                self.calls += 1;
                let r = self.port.output(&self.host, slot);
                let Some(s) = self.slots.get_mut(&slot) else {
                    continue;
                };
                match r {
                    Ok(Some(o)) => {
                        if s.out_last != Some(o) {
                            s.out_last = Some(o);
                            s.out_fast_until = now + OUTPUT_FAST_FOR;
                            (self.events)(Event::Output { slot, out: o });
                        }
                        s.out_due = now
                            + if now < s.out_fast_until {
                                OUTPUT_FAST
                            } else {
                                OUTPUT_IDLE
                            };
                    }
                    Ok(None) => s.out_due = now + Duration::from_secs(5),
                    Err(_) => {
                        self.fail(now);
                        return;
                    }
                }
            }
        }

        /// The helper's answer for one state: `err` its refusal of that item (None: taken).
        /// `code`: the errno of a `vpad_failed` refusal, when the helper said it.
        fn sent(&mut self, it: StateItem, err: Option<&str>, code: Option<i32>, now: Instant) {
            let slot = it.slot;
            let Some(s) = self.slots.get_mut(&slot) else {
                return;
            };
            match err {
                None => {
                    s.seq = it.seq;
                    s.io.commit(it.state, now);
                    s.last_call = now;
                    s.taken += 1;
                }
                Some(vpad::ERR_FAILED) => {
                    // The pad is there but the console would not take this state (its insert
                    // failed). Opening it again only resumes the same pad and fails the same way
                    // (each refusal was a reopen before, and nothing said why): counted and told
                    // instead, and let go like an unreadable one (the guest's next change goes).
                    s.seq = it.seq;
                    s.io.commit(it.state, now);
                    s.last_call = now;
                    s.refused += 1;
                    if code.is_some() {
                        s.err = code;
                    }
                }
                Some(e) if e == ERR_BAD_REQUEST => {
                    // a state it cannot read is let go (the guest's next change goes) rather
                    // than sent again and again; the pad itself is fine
                    s.seq = it.seq;
                    s.io.commit(it.state, now);
                }
                Some(_) => {
                    // not open there (the helper restarted) or not ours: open it again (the
                    // state goes once it is)
                    s.opened = false;
                    s.bind_again();
                }
            }
            if let Some(ev) = s.io_due(slot, now) {
                (self.events)(ev);
            }
        }

        /// A batch the helper refused: each state alone (one it still cannot read goes once more
        /// without its motion, then is let go). False when the helper could not be reached.
        fn one_by_one(&mut self, items: Vec<StateItem>, now: Instant) -> bool {
            for it in items {
                let mut it = it;
                let mut tries = 0;
                loop {
                    tries += 1;
                    self.calls += 1;
                    match self.port.states(&self.host, std::slice::from_ref(&it)) {
                        Ok(Some(a)) if a.ok => {
                            let err = a.failed.iter().find(|f| f.slot == it.slot);
                            let code = err.and_then(|f| f.code);
                            let err = err.map(|f| f.err.clone());
                            self.sent(it, err.as_deref(), code, now);
                        }
                        Ok(Some(a)) if a.err.as_deref() == Some(ERR_BAD_REQUEST) => {
                            if tries == 1 && it.state.motion.is_some() {
                                it.state.motion = None;
                                continue;
                            }
                            self.sent(it, Some(ERR_BAD_REQUEST), None, now);
                        }
                        Ok(Some(a)) => {
                            let err = a.err.unwrap_or_else(|| "refused".into());
                            self.sent(it, Some(&err), a.code, now);
                        }
                        Ok(None) | Err(_) => return false,
                    }
                    break;
                }
            }
            true
        }

        fn drop_slot(&mut self, slot: u8, res: OpenResult, first: bool) {
            if let Some(s) = self.slots.remove(&slot) {
                for w in s.waiters {
                    let _ = w.send(res.clone());
                }
                if !first {
                    (self.events)(Event::Lost { slot });
                }
            }
        }

        /// How long the thread may sleep.
        pub(crate) fn wait(&self, now: Instant) -> Duration {
            if self.slots.is_empty() {
                return if self.closing.is_empty() {
                    Duration::from_secs(1)
                } else {
                    Duration::ZERO
                };
            }
            let mut at = now + Duration::from_millis(250);
            let mut min = |t: Instant| {
                if t < at {
                    at = t;
                }
            };
            if let Some(t) = self.retry_at {
                min(t);
            } else {
                if let Some(t) = self.wake_at {
                    min(t);
                }
                for s in self.slots.values() {
                    if !s.opened {
                        min(s.open_at.max(now));
                        continue;
                    }
                    min(s.last_call + vpad::HEARTBEAT);
                    min(s.out_due);
                    if s.live {
                        min(s.last_input + vpad::NEUTRAL_AFTER);
                    }
                }
            }
            at.saturating_duration_since(now)
        }
    }

    type LinkTx = (u64, mpsc::Sender<Cmd>);
    static LINKS: Mutex<Option<HashMap<String, LinkTx>>> = Mutex::new(None);

    fn spawn_link(host: &str) -> LinkTx {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let gen = GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = mpsc::channel::<Cmd>();
        let h = host.to_string();
        std::thread::Builder::new()
            .name("ps4upload-vpad".into())
            .spawn(move || run_link(h, gen, rx))
            .ok();
        (gen, tx)
    }

    fn run_link(host: String, gen: u64, rx: mpsc::Receiver<Cmd>) {
        let key = host_key(&host);
        let console = host.clone();
        let events: EventFn = Arc::new(move |e| super::on_link_event(&console, e));
        let mut st = LinkState::new(&host, port_for(&host), events);
        let mut idle_since: Option<Instant> = None;
        loop {
            match rx.recv_timeout(st.wait(Instant::now())) {
                Ok(c) => {
                    st.on_cmd(c, Instant::now());
                    // What is already waiting goes in the same round (latest wins), but no more
                    // than CMDS_PER_ROUND: a busy channel never holds off the states and
                    // heartbeats of the others.
                    for _ in 1..CMDS_PER_ROUND {
                        match rx.try_recv() {
                            Ok(c) => st.on_cmd(c, Instant::now()),
                            Err(_) => break,
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            st.tick(Instant::now());
            if !st.idle() {
                idle_since = None;
                continue;
            }
            let since = *idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() > IDLE_END {
                if try_end(&mut st, &rx, &key, gen, Instant::now()) {
                    return;
                }
                idle_since = None;
                st.tick(Instant::now());
            }
        }
    }

    /// An idle link leaves [`LINKS`], unless a command came in at the last moment. All under the
    /// lock [`send`] sends under: what was sent is in the channel, and nothing can be sent after.
    /// Removed first and looked at afterwards, an open that came between them left a pad nobody
    /// heartbeats or closes, with the only sender gone and the next look ending this thread.
    pub(crate) fn try_end(
        st: &mut LinkState,
        rx: &mpsc::Receiver<Cmd>,
        key: &str,
        gen: u64,
        now: Instant,
    ) -> bool {
        let mut g = LINKS.lock().unwrap_or_else(|e| e.into_inner());
        while let Ok(c) = rx.try_recv() {
            st.on_cmd(c, now);
        }
        if !st.idle() {
            return false;
        }
        if let Some(map) = g.as_mut() {
            if map.get(key).is_some_and(|(g2, _)| *g2 == gen) {
                map.remove(key);
            }
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn test_put_link(key: &str, gen: u64, tx: mpsc::Sender<Cmd>) {
        let mut g = LINKS.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashMap::new)
            .insert(key.to_string(), (gen, tx));
    }

    #[cfg(test)]
    pub(crate) fn test_has_link(key: &str) -> bool {
        let g = LINKS.lock().unwrap_or_else(|e| e.into_inner());
        g.as_ref().is_some_and(|m| m.contains_key(key))
    }

    /// Sends `cmd` to `console`'s link; an open starts one when none runs.
    pub(crate) fn send(console: &str, cmd: Cmd) {
        let key = host_key(console);
        let mut g = LINKS.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        let cmd = match map.get(&key) {
            Some((_, tx)) => match tx.send(cmd) {
                Ok(()) => return,
                Err(mpsc::SendError(c)) => c, // that link ended: start another
            },
            None => cmd,
        };
        if !matches!(cmd, Cmd::Open { .. }) {
            return; // nothing open on a console without a link
        }
        // the link's thread talks to the console by the address the host gave
        let (gen, tx) = spawn_link(console);
        let _ = tx.send(cmd);
        map.insert(key, (gen, tx));
    }
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
