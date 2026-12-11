// Ported from PS5Upload's ps5upload-core (vpad.rs): the data types and constants only.
//! Play Together's guest controllers: the PS4 helper's `vpad.*` methods (188-194, the same
//! names, numbers and answers as PS5Upload's helper; `payload/src/vpad_ps4.h` on a helper that
//! has them).
//!
//! Each of slots 2-4 is one virtual DualShock 4 on the PS4 (Player 2-4), owned by a token: the
//! same token opening a live slot again is a no-op (a guest coming back), another token is
//! refused (`vpad_busy`). The helper keeps the pad for the engine: no `vpad.state` or live
//! `vpad.hb` for [`NEUTRAL_AFTER`] and it puts the pad at rest; none for 90 s and it removes it.
//!
//! **A helper without them** (every helper so far) answers "unknown method": the calls below say
//! `None` and the room code keeps to the one controller PS4 Remote Play carries (join.rs
//! `STREAM_SEAT`), one guest at a time. Whether a console's helper has them is asked once in a
//! while (`vpad.status`, [`remember_pads`]) and read without a call by [`has_pads`]; only then do
//! guests 2-4 get controllers of their own, as on a PS5.
//!
//! Not tested on a PS4 yet.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use ps4upload_ava1::gen;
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
    /// The `vpad.state` body for `slot` owned by `token`.
    pub fn body(&self, slot: u8, token: &str, seq: u32) -> serde_json::Value {
        let mut v = serde_json::json!({
            "slot": slot,
            "token": token,
            "seq": seq,
            "buttons": self.buttons,
            "lx": self.lx,
            "ly": self.ly,
            "rx": self.rx,
            "ry": self.ry,
            "l2": self.l2,
            "r2": self.r2,
        });
        if !self.touch.is_empty() {
            v["touch"] = serde_json::to_value(&self.touch).unwrap_or_default();
        }
        if let Some(m) = &self.motion {
            v["gyro"] = serde_json::json!(m.gyro);
            v["accel"] = serde_json::json!(m.accel);
        }
        v
    }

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

impl StateItem {
    pub fn body(&self) -> serde_json::Value {
        self.state.body(self.slot, &self.token, self.seq)
    }
}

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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "code_num_or_hex"
    )]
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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "code_num_or_hex"
    )]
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

// ------------------------------------------------------------------------- The helper's calls

/// The deadline of one call: input that cannot get through in this long is not worth waiting for.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(2);

/// A helper answer the room code can act on: the call went through, or the helper has no such
/// method (an older helper: `None` from the functions below), or it failed.
#[derive(Debug)]
pub struct CallError {
    /// `ps4upload_ava1::client` reason (`unsupported`, `unreachable`, `refused`...).
    pub reason: &'static str,
    pub message: String,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.reason)
    }
}

impl std::error::Error for CallError {}

/// True when `e` is the helper saying it has no such method (an older helper).
pub fn is_unsupported(e: &anyhow::Error) -> bool {
    e.downcast_ref::<CallError>()
        .is_some_and(|c| c.reason == ps4upload_ava1::client::UNSUPPORTED)
}

fn call(addr: &str, method: u16, body: &serde_json::Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(body)?;
    match crate::room_rp::helper_call(addr, method, body, CALL_TIMEOUT) {
        Some(Ok(b)) => Ok(b),
        Some(Err(e)) => {
            let f = ps4upload_ava1::classify(&e);
            Err(CallError {
                reason: f.reason,
                message: f.message,
            }
            .into())
        }
        None => Err(CallError {
            reason: ps4upload_ava1::client::UNREACHABLE,
            message: "the engine has no helper connection".into(),
        }
        .into()),
    }
}

/// A refusal that is an answer all the same: the PS4 helper answers `{"ok": false, "err": ..}`.
fn answer<T: serde::de::DeserializeOwned>(r: Result<Vec<u8>>) -> Result<T> {
    Ok(serde_json::from_slice(&r?)?)
}

fn supported<T>(r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if is_unsupported(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Opens (or keeps) Player `slot`'s pad for `token`, seated in `bind`'s user when given
/// ([`Bind`]). `user` is not used on a PS4 (the console asks who uses a new pad). `None` from a
/// helper without guest controllers.
pub fn open_with(
    addr: &str,
    slot: u8,
    token: &str,
    _user: Option<u32>,
    bind: Option<Bind>,
) -> Result<Option<Opened>> {
    let mut body = serde_json::json!({"slot": slot, "token": token});
    if let Some(b) = bind {
        body["bind_user"] = b.user.into();
        if b.owner {
            body["bind_owner"] = true.into();
        }
    }
    supported(answer(call(addr, gen::METHOD_VPAD_OPEN, &body)))
}

/// The companion that seats guest pads in a user: the PS4 helper binds in `vpad.open` itself
/// and has no companion to keep up.
pub fn companion(_addr: &str) -> Result<Option<Companion>> {
    Ok(None)
}

/// What the last look at each console's users found, by address without its port.
static USERS_KNOWN: Mutex<Option<HashMap<String, UsersKnown>>> = Mutex::new(None);

#[derive(Clone, Default)]
struct UsersKnown {
    /// The helper says who is signed in (one from before 0.0.13 does not).
    listed: bool,
    /// The users with no PlayStation account.
    local: Vec<(u32, String)>,
}

/// Whether `console`'s helper names the users signed in, as last looked at ([`users`]).
pub fn lists_users(console: &str) -> bool {
    with_known(console, |k| k.listed).unwrap_or(false)
}

/// The users of `console` with no PlayStation account, as last looked at.
pub fn local_users(console: &str) -> Option<Vec<(u32, String)>> {
    with_known(console, |k| k.local.clone())
}

fn with_known<R>(console: &str, f: impl FnOnce(&UsersKnown) -> R) -> Option<R> {
    let g = USERS_KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()?.get(&crate::room_rp::host_key(console)).map(f)
}

/// The users signed in on the console (`rp.readiness` and `user.list`). A helper that does not say
/// who is signed in names only the one in front.
pub fn users(addr: &str) -> Result<Vec<ConsoleUser>> {
    let front: serde_json::Value =
        answer(call(addr, gen::METHOD_RP_READINESS, &serde_json::json!({})))?;
    let all: serde_json::Value = answer(call(addr, gen::METHOD_USER_LIST, &serde_json::json!({})))?;
    let (users, known) = users_of(&front, &all);
    USERS_KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(crate::room_rp::host_key(addr), known);
    Ok(users)
}

fn users_of(front: &serde_json::Value, all: &serde_json::Value) -> (Vec<ConsoleUser>, UsersKnown) {
    let id = |v: &serde_json::Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let fg = id(&front["foreground"]);
    let listed = front["signed_in"].as_array();
    let signed: Vec<u32> = match listed {
        Some(a) => a.iter().filter_map(id).collect(),
        None => fg.into_iter().collect(),
    };
    let rows = || all["users"].as_array().into_iter().flatten();
    let name = |u: &serde_json::Value| u["name"].as_str().unwrap_or("").trim().to_string();
    let users = signed
        .iter()
        .map(|u| ConsoleUser {
            id: *u,
            name: rows()
                .find(|r| id(&r["user_id"]) == Some(*u))
                .map(name)
                .unwrap_or_default(),
            foreground: fg == Some(*u),
        })
        .collect();
    // No account id on any of a user's rows: no account.
    let has_account = |u: u32| {
        rows().any(|r| {
            id(&r["user_id"]) == Some(u)
                && r["state"]["account_id"]
                    .as_str()
                    .is_none_or(|a| a.bytes().any(|b| b != b'0'))
        })
    };
    let local = rows()
        .filter_map(|r| Some((id(&r["user_id"])?, name(r))))
        .filter(|(u, _)| !has_account(*u))
        .collect();
    (
        users,
        UsersKnown {
            listed: listed.is_some(),
            local,
        },
    )
}

/// One slot's state.
pub fn state(addr: &str, item: &StateItem) -> Result<Option<Ack>> {
    supported(answer(call(addr, gen::METHOD_VPAD_STATE, &item.body())))
}

/// Several slots' states in one call (one is sent as `vpad.state`).
pub fn states(addr: &str, items: &[StateItem]) -> Result<Option<Ack>> {
    match items {
        [] => Ok(Some(Ack {
            ok: true,
            ..Default::default()
        })),
        [one] => state(addr, one),
        _ => {
            let body =
                serde_json::json!({"items": items.iter().map(StateItem::body).collect::<Vec<_>>()});
            supported(answer(call(addr, gen::METHOD_VPAD_STATES, &body)))
        }
    }
}

/// Keeps `slot` without changing its state; `live`: the guest is sending, so the helper's 400 ms
/// rest is put off too.
pub fn hb(addr: &str, slot: u8, token: &str, live: bool) -> Result<Option<Ack>> {
    let mut body = serde_json::json!({"slot": slot, "token": token});
    if live {
        body["live"] = true.into();
    }
    supported(answer(call(addr, gen::METHOD_VPAD_HB, &body)))
}

/// Removes `slot`'s pad.
pub fn close(addr: &str, slot: u8, token: &str) -> Result<Option<Ack>> {
    supported(answer(call(
        addr,
        gen::METHOD_VPAD_CLOSE,
        &serde_json::json!({"slot": slot, "token": token}),
    )))
}

/// The rumble and light bar the game asks of `slot`.
pub fn output(addr: &str, slot: u8) -> Result<Option<Output>> {
    supported(answer(call(
        addr,
        gen::METHOD_VPAD_OUTPUT,
        &serde_json::json!({ "slot": slot }),
    )))
}

/// The helper's slots as it reports them; `None` from a helper without guest controllers.
pub fn status(addr: &str) -> Result<Option<serde_json::Value>> {
    supported(answer(call(
        addr,
        gen::METHOD_VPAD_STATUS,
        &serde_json::json!({}),
    )))
}

// ------------------------------------------------------------------------- Has it pads?

/// How long an answer about a helper's guest controllers is trusted.
pub const PADS_KNOWN_FOR: Duration = Duration::from_secs(60);

/// What each console's helper said of guest controllers, and when (host key).
static PADS: Mutex<Option<HashMap<String, (bool, Instant)>>> = Mutex::new(None);

/// `console`'s helper has guest controllers, as last asked (no call: false until it said yes).
pub fn has_pads(console: &str) -> bool {
    PADS.lock()
        .ok()
        .and_then(|g| {
            g.as_ref()?
                .get(&crate::room_rp::host_key(console))
                .map(|v| v.0)
        })
        .unwrap_or(false)
}

/// The answer is older than [`PADS_KNOWN_FOR`], or there is none.
pub fn pads_due(console: &str) -> bool {
    PADS.lock()
        .ok()
        .and_then(|g| {
            g.as_ref()?
                .get(&crate::room_rp::host_key(console))
                .map(|v| v.1.elapsed() >= PADS_KNOWN_FOR)
        })
        .unwrap_or(true)
}

/// Remembers what `console`'s helper said (`vpad.status` answered: true; unknown method: false).
pub fn remember_pads(console: &str, yes: bool) {
    if let Ok(mut g) = PADS.lock() {
        g.get_or_insert_with(HashMap::new)
            .insert(crate::room_rp::host_key(console), (yes, Instant::now()));
    }
}

/// The most players a room on `console` takes: three guest controllers when its helper has them,
/// else the one the stream carries.
pub fn guest_cap(console: &str) -> u8 {
    if has_pads(console) {
        LAST_SLOT - FIRST_SLOT + 1
    } else {
        1
    }
}

/// The PS4 helper writes a console code as text (`"0x80020016"`), PS5Upload's as a number.
fn code_num_or_hex<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum C {
        Num(i64),
        Text(String),
    }
    Ok(Option::<C>::deserialize(d)?.and_then(|c| match c {
        C::Num(n) => Some(n as i32),
        C::Text(t) => {
            let t = t.trim();
            let v = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) => i64::from_str_radix(h, 16).ok(),
                None => t.parse::<i64>().ok(),
            };
            v.map(|n| n as i32)
        }
    }))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signed_in_users_are_the_helpers_two_answers() {
        let all = serde_json::json!({"users": [
            {"slot": 1, "user_id": 11, "name": "Anna", "state": {"account_id": "0807060504030201"}},
            {"slot": 2, "user_id": 12, "name": "Ben", "state": {"account_id": "0000000000000000"}},
            {"slot": 3, "user_id": 13, "name": "Cleo", "state": {"account_id": null}},
        ]});
        let front = serde_json::json!({"foreground": 11, "signed_in": [11, 12]});
        let (users, known) = users_of(&front, &all);
        let got: Vec<_> = users
            .iter()
            .map(|u| (u.id, u.name.as_str(), u.foreground))
            .collect();
        assert_eq!(got, [(11, "Anna", true), (12, "Ben", false)]);
        assert!(known.listed);
        // One whose account could not be read is not taken for local.
        assert_eq!(known.local, [(12, "Ben".to_string())]);
        // A helper from before it says only who is in front.
        let (users, known) = users_of(&serde_json::json!({"foreground": 11}), &all);
        assert_eq!((users.len(), known.listed), (1, false));
        let (users, _) = users_of(&serde_json::json!({"foreground": -1}), &all);
        assert!(users.is_empty());
    }

    #[test]
    fn a_helpers_answer_about_guest_controllers_is_kept_a_while() {
        let c = "10.77.200.1";
        assert!(pads_due(c), "never asked");
        assert!(!has_pads(c));
        assert_eq!(guest_cap(c), 1, "the session's one controller");
        remember_pads(c, true);
        assert!(has_pads("10.77.200.1:9295"), "the same console with a port");
        assert!(!pads_due(c));
        assert_eq!(guest_cap(c), 3, "Players 2-4");
        remember_pads(c, false);
        assert_eq!(guest_cap(c), 1);
    }

    #[test]
    fn a_state_body_is_the_helpers_vpad_state() {
        let st = PadState {
            buttons: button::CROSS,
            lx: 255,
            ..PadState::NEUTRAL
        };
        let item = StateItem {
            slot: 3,
            token: "ab".into(),
            seq: 7,
            state: st,
        };
        assert_eq!(
            item.body(),
            serde_json::json!({"slot": 3, "token": "ab", "seq": 7, "buttons": button::CROSS,
                "lx": 255, "ly": 128, "rx": 128, "ry": 128, "l2": 0, "r2": 0})
        );
    }

    #[test]
    fn the_ps4_helpers_answers_read_as_ps5_ones() {
        // vpad_ps4.c writes a console code as hex text.
        let a: Ack =
            serde_json::from_str(r#"{"ok":false,"err":"vpad_failed","code":"0x80920005"}"#)
                .unwrap();
        assert_eq!(
            (a.err.as_deref(), a.code),
            (Some("vpad_failed"), Some(0x8092_0005u32 as i32))
        );
        let a: Ack = serde_json::from_str(r#"{"ok":true,"applied":true}"#).unwrap();
        assert_eq!(a.applied, Some(1));
        let a: Ack = serde_json::from_str(
            r#"{"ok":true,"neutral":false,"has_user":null,"user":0,"made_for":0,"seen_ms":-1}"#,
        )
        .unwrap();
        assert_eq!((a.has_user, a.seen_ms), (None, Some(-1)));
        let o: Opened = serde_json::from_str(
            r#"{"ok":true,"slot":2,"handle":459533,"user":0,"resumed":false,"bound":false,"bind_code":-1}"#,
        )
        .unwrap();
        assert_eq!(
            (o.slot, o.handle, o.resumed, o.bound),
            (2, 459533, Some(false), Some(false))
        );
    }
}
