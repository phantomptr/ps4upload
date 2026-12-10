// Ported from PS5Upload's ps5upload-core (vpad.rs): the data types and constants only.
//! Play Together's guest controllers, as the room code (join.rs) speaks of them.
//!
//! **On a PS4 there are no guest controllers.** PS5Upload's helper makes a virtual controller per
//! guest (Players 2-4); the PS4 helper has nothing like it, and PS4 Remote Play carries exactly
//! one controller: the session's own. So every call below that would ask the helper for a pad
//! answers `None`, the same answer as a helper without the method, and a guest plays only on the
//! session's controller (join.rs `STREAM_SEAT`), one guest at a time: guests take turns, the host
//! passes it (`POST /api/join/seat`). The types stay because the room code keeps its state in
//! them.

use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// The first and last player a guest can be (Player 1 is the host's Remote Play pad).
pub const FIRST_SLOT: u8 = 2;
pub const LAST_SLOT: u8 = 4;
/// How often the engine keeps an open slot (`vpad.hb` when no state went out since).
pub const HEARTBEAT: Duration = Duration::from_millis(200);
/// The helper sends a neutral state after this long without a state or heartbeat.
pub const NEUTRAL_AFTER: Duration = Duration::from_millis(400);
/// Touch points a state carries at most (the DualSense touchpad's two fingers).
pub const MAX_TOUCH: usize = 2;
/// The stick value at rest.
pub const STICK_CENTER: u8 = 128;

/// The helper's `buttons`: libScePad's bits (`payload/include/vpad.h` `VPAD_BTN_*`).
pub mod button {
    pub const CREATE: u32 = 0x1;
    pub const L3: u32 = 0x2;
    pub const R3: u32 = 0x4;
    pub const OPTIONS: u32 = 0x8;
    pub const UP: u32 = 0x10;
    pub const RIGHT: u32 = 0x20;
    pub const DOWN: u32 = 0x40;
    pub const LEFT: u32 = 0x80;
    pub const L2: u32 = 0x100;
    pub const R2: u32 = 0x200;
    pub const L1: u32 = 0x400;
    pub const R1: u32 = 0x800;
    pub const TRIANGLE: u32 = 0x1000;
    pub const CIRCLE: u32 = 0x2000;
    pub const CROSS: u32 = 0x4000;
    pub const SQUARE: u32 = 0x8000;
    pub const PS: u32 = 0x10000;
    pub const TOUCHPAD: u32 = 0x100000;
    /// What "block system buttons" takes from a guest who is playing.
    pub const SYSTEM: u32 = PS | CREATE;
}

/// The apps' pad bits (`client/src/lib/remotePlayStream.ts` `PadButton`, also Remote Play's) in
/// the order of [`APP_TO_PAD`].
pub mod app_button {
    pub const CROSS: u32 = 1;
    pub const CIRCLE: u32 = 2;
    pub const SQUARE: u32 = 4;
    pub const TRIANGLE: u32 = 8;
    pub const LEFT: u32 = 16;
    pub const RIGHT: u32 = 32;
    pub const UP: u32 = 64;
    pub const DOWN: u32 = 128;
    pub const L1: u32 = 256;
    pub const R1: u32 = 512;
    pub const L3: u32 = 1024;
    pub const R3: u32 = 2048;
    pub const OPTIONS: u32 = 4096;
    pub const SHARE: u32 = 8192;
    pub const TOUCHPAD: u32 = 16384;
    pub const PS: u32 = 32768;
}

/// Each app bit and the helper bit it is.
pub const APP_TO_PAD: [(u32, u32); 16] = [
    (app_button::CROSS, button::CROSS),
    (app_button::CIRCLE, button::CIRCLE),
    (app_button::SQUARE, button::SQUARE),
    (app_button::TRIANGLE, button::TRIANGLE),
    (app_button::LEFT, button::LEFT),
    (app_button::RIGHT, button::RIGHT),
    (app_button::UP, button::UP),
    (app_button::DOWN, button::DOWN),
    (app_button::L1, button::L1),
    (app_button::R1, button::R1),
    (app_button::L3, button::L3),
    (app_button::R3, button::R3),
    (app_button::OPTIONS, button::OPTIONS),
    (app_button::SHARE, button::CREATE),
    (app_button::TOUCHPAD, button::TOUCHPAD),
    (app_button::PS, button::PS),
];

/// An app's buttons and triggers as the helper's buttons: each bit mapped, and L2 / R2 down while
/// their trigger is pressed at all (a DualSense sets those bits too; some games read only them).
/// Bits the apps do not define are dropped.
pub fn from_app(app: u32, l2: u8, r2: u8) -> u32 {
    let mut b = APP_TO_PAD
        .iter()
        .filter(|(a, _)| app & a != 0)
        .fold(0, |acc, (_, p)| acc | p);
    if l2 > 0 {
        b |= button::L2;
    }
    if r2 > 0 {
        b |= button::R2;
    }
    b
}

/// Every bit of [`button`] the helper takes.
pub const PAD_BITS: u32 = button::CREATE
    | button::L3
    | button::R3
    | button::OPTIONS
    | button::UP
    | button::RIGHT
    | button::DOWN
    | button::LEFT
    | button::L2
    | button::R2
    | button::L1
    | button::R1
    | button::TRIANGLE
    | button::CIRCLE
    | button::CROSS
    | button::SQUARE
    | button::PS
    | button::TOUCHPAD;

/// Buttons already in libScePad's layout (a native PS5 app reads its pad with libScePad) as the
/// helper's: the same bits, any others dropped, and L2 / R2 down while their trigger is pressed
/// at all, as [`from_app`] does.
pub fn from_raw(raw: u32, l2: u8, r2: u8) -> u32 {
    let mut b = raw & PAD_BITS;
    if l2 > 0 {
        b |= button::L2;
    }
    if r2 > 0 {
        b |= button::R2;
    }
    b
}

/// One finger on the touchpad (x 0-1919, y 0-1079 as the helper scales it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Touch {
    pub id: u8,
    pub x: u16,
    pub y: u16,
}

/// The motion sensors: gyro (rad/s) and accelerometer (g), x y z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    pub gyro: [f32; 3],
    pub accel: [f32; 3],
}

/// A guest controller's whole state at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct PadState {
    pub buttons: u32,
    pub lx: u8,
    pub ly: u8,
    pub rx: u8,
    pub ry: u8,
    pub l2: u8,
    pub r2: u8,
    pub touch: Vec<Touch>,
    pub motion: Option<Motion>,
}

impl Default for PadState {
    fn default() -> Self {
        PadState::NEUTRAL
    }
}

impl PadState {
    /// Nothing held, sticks centred, no finger, no motion.
    pub const NEUTRAL: PadState = PadState {
        buttons: 0,
        lx: STICK_CENTER,
        ly: STICK_CENTER,
        rx: STICK_CENTER,
        ry: STICK_CENTER,
        l2: 0,
        r2: 0,
        touch: Vec::new(),
        motion: None,
    };
}

/// One slot's state as `vpad.states` carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct StateItem {
    pub slot: u8,
    pub token: String,
    pub seq: u32,
    pub state: PadState,
}

impl StateItem {}

/// The answer to `vpad.open`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub slot: u8,
    /// The pad's handle: a different one after a reopen means a new pad (the console asks
    /// "Who's using this controller?" again).
    #[serde(default)]
    pub handle: i64,
    /// The console user the pad started with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<u32>,
    /// The same token reopened a live pad (no new pad; its `seq` starts again at 0). False: a new
    /// pad (the console asks "Who's using this controller?").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed: Option<bool>,
    /// Asked with [`Bind`]: the pad was seated in that user (the console will not ask who is
    /// using it). False: made but not seated (the console will ask). None: not asked, or an older
    /// helper that ignored the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<bool>,
    /// Why a seat failed: the Sony code (0x809b0005 reads -2137325563) or the companion's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind_code: Option<i64>,
    /// The companion's state when a seat was refused for it (`vpad_bind_unavailable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
}

/// A `vpad.open` that seats the pad in a console user the host chose (Play Together's "Guests
/// play as"). The helper makes the pad for that user and binds it at once through the vinput
/// companion, so the console never asks "Who's using this controller?"; it never makes it for the
/// foreground user instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bind {
    pub user: u32,
    /// The host confirmed this profile although it is their own (the user in front): without it
    /// the helper refuses that user (`vpad_bind_owner`).
    pub owner: bool,
}

/// Refusals of a [`Bind`] open, with nothing made: the engine opens without it (the console asks).
pub mod bind_err {
    /// The companion is starting: ask again shortly.
    pub const STARTING: &str = "vpad_bind_starting";
    /// That user is not signed in.
    pub const SIGNED_OUT: &str = "vpad_bind_signed_out";
    /// The console did not say who is signed in.
    pub const UNKNOWN: &str = "vpad_bind_unknown";
    /// That user is the one in front and the host did not confirm it.
    pub const OWNER: &str = "vpad_bind_owner";

    /// One of these: the helper refused the seat, not the pad.
    pub fn is_bind(err: &str) -> bool {
        err.starts_with("vpad_bind_")
    }
}

/// The answer to `vpad.hb {"companion": true}`: the vinput companion kept up for Play Together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Companion {
    #[serde(default)]
    pub ok: bool,
    /// running, starting, no_bind, unavailable, off.
    #[serde(default)]
    pub companion: String,
    /// Binds can be done now.
    #[serde(default)]
    pub bind: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
}

/// One user signed in on the console (`user.list`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleUser {
    pub id: u32,
    pub name: String,
    /// The user in front (whoever the TV shows): the console's owner, as far as Play Together is
    /// concerned.
    pub foreground: bool,
}

/// One slot `vpad.states` could not apply.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotFailure {
    #[serde(default)]
    pub slot: u8,
    #[serde(default)]
    pub err: String,
    /// `vpad_failed`'s errno from the console's insert (a helper from 13.0.2 on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
}

/// The answer to `vpad.state`, `vpad.states`, `vpad.hb` and `vpad.close`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    #[serde(default)]
    pub ok: bool,
    /// States applied (`vpad.state` says true or false, read as 1 or 0; a `seq` not above the
    /// last is not applied).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "count_or_bool"
    )]
    pub applied: Option<u32>,
    /// `vpad.states`: the slots that failed (`vpad_not_open`, `vpad_not_owner`, `vpad_failed`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<SlotFailure>,
    /// `vpad.hb`: the pad is neutral (its watchdog let go).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neutral: Option<bool>,
    /// `vpad.hb` (13.0 helpers): someone sits in the pad now who is not the user it was made for
    /// (a pick on "Who's using this controller?"), or a bound pad sits in its bound user. `false`
    /// is "maybe still picking" (the console reports a new pad's owner as the user it was made for
    /// at once, so a pick of that same user can't be told apart); None: not known (older helper,
    /// no reading yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_user: Option<bool>,
    /// `vpad.hb`: the console user the pad sits in now, and the one it was made for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for: Option<u32>,
    /// `vpad.hb`: how old the helper's reading of `user` is, in ms (-1: none yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err: Option<String>,
    /// With `err` `vpad_failed`: the errno the console answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
}
/// The answer to `vpad.output`: what the game asks of Player N's controller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    /// Rumble, left (strong) and right (weak), 0-255.
    #[serde(default)]
    pub motors: [u8; 2],
    /// The light bar.
    #[serde(default)]
    pub color: [u8; 3],
}

/// The refusal `err` for a slot another token owns.
pub const ERR_BUSY: &str = "vpad_busy";

/// The refusal `err` for a state the console would not put on a pad that is there.
pub const ERR_FAILED: &str = "vpad_failed";

/// [`open`] seated in `bind`'s user: never on a PS4.
pub fn open_with(
    _addr: &str,
    _slot: u8,
    _token: &str,
    _user: Option<u32>,
    _bind: Option<Bind>,
) -> Result<Option<Opened>> {
    Ok(None)
}

/// The companion that seats guest pads: none on a PS4.
pub fn companion(_addr: &str) -> Result<Option<Companion>> {
    Ok(None)
}

/// The users signed in on the console: the PS4 helper does not list them for the room code.
pub fn users(_addr: &str) -> Result<Vec<ConsoleUser>> {
    Ok(Vec::new())
}

/// Several slots' states: no slots on a PS4.
pub fn states(_addr: &str, items: &[StateItem]) -> Result<Option<Ack>> {
    if items.is_empty() {
        return Ok(Some(Ack {
            ok: true,
            ..Default::default()
        }));
    }
    Ok(None)
}

/// Keeps a slot: no slots on a PS4.
pub fn hb(_addr: &str, _slot: u8, _token: &str, _live: bool) -> Result<Option<Ack>> {
    Ok(None)
}

/// Removes a slot's pad: nothing to remove on a PS4.
pub fn close(_addr: &str, _slot: u8, _token: &str) -> Result<Option<Ack>> {
    Ok(None)
}

/// A slot's rumble and light bar: no slots on a PS4.
pub fn output(_addr: &str, _slot: u8) -> Result<Option<Output>> {
    Ok(None)
}

/// The helper's slots: none on a PS4.
pub fn status(_addr: &str) -> Result<Option<serde_json::Value>> {
    Ok(None)
}
/// `vpad.states` counts what it applied, `vpad.state` says true or false.
fn count_or_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum N {
        Count(u32),
        Flag(bool),
    }
    Ok(Option::<N>::deserialize(d)?.map(|n| match n {
        N::Count(c) => c,
        N::Flag(b) => u32::from(b),
    }))
}
