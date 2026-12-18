// Ported from PS5Upload's engine (console_pad.rs), on the PS4 helper's guest controllers.
//! A virtual DualShock 4 for automation, with no Remote Play session: `POST /api/ps4/pad/press`
//! and `POST /api/ps4/pad/release`.
//!
//! It is one of the helper's Play Together pads (`vpad.*`, methods 188-194), so it needs a helper
//! that has them (vpad.rs): another answers 501 `unsupported`. The engine takes a free player
//! place (4, then 3, then 2, so guests keep the low ones), makes the pad, holds each step's
//! buttons, sticks and triggers for its time, then lets go. The pad is kept `keep_s` seconds
//! (default 15, at most 90) so a run of presses is one controller, then removed; `release`
//! removes it at once. If the engine stops, the helper removes a pad that hears nothing for 90 s,
//! so a pad never stays connected.
//!
//! The user: the console asks "Who's using this controller?" at a new pad's first PS press.
//! `user` (a user id) with `bind: true` asks the helper to seat the pad in that user at once;
//! when the seat cannot be made the pad is made unseated and `bound` says false. The PS4 helper
//! does not list the console's users, so a user is named by id only.
//!
//! Not tested on a PS4 yet.

// The helpers answer an HTTP refusal as their error, built once where the cause is known; a
// Response is large, but these run once per request, never in a loop.
#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::vpad::{self, button, Bind, PadState, StateItem};

/// A held step is sent again this often: the helper rests a pad that hears nothing for 400 ms.
const RESEND: Duration = Duration::from_millis(150);
const MAX_STEPS: usize = 64;
const MAX_STEP_MS: u64 = 5000;
const MAX_TOTAL_MS: u64 = 60_000;
const DEFAULT_KEEP_S: u64 = 15;
const MAX_KEEP_S: u64 = 90;

/// The pad this engine holds on a console.
#[derive(Clone, Debug)]
struct Lease {
    slot: u8,
    token: String,
    seq: u32,
    /// The user it was asked to be seated in (None: the console asks).
    user: Option<u32>,
    bound: Option<bool>,
    until: Instant,
}

fn leases() -> &'static Mutex<HashMap<String, Lease>> {
    static L: OnceLock<Mutex<HashMap<String, Lease>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(HashMap::new()))
}

/// One press at a time per engine: two runs on the same pad would interleave their states.
fn run_lock() -> &'static tokio::sync::Mutex<()> {
    static R: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    R.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn fail(code: StatusCode, reason: &str, message: impl Into<String>) -> Response {
    (
        code,
        Json(json!({"error": reason, "reason": reason, "message": message.into()})),
    )
        .into_response()
}

fn token() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A button name as `POST /api/ps4/rp/input` spells it.
pub(crate) fn button_bit(name: &str) -> Option<u32> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "cross" | "x" => button::CROSS,
        "circle" => button::CIRCLE,
        "square" => button::SQUARE,
        "triangle" => button::TRIANGLE,
        "up" | "dpad_up" => button::UP,
        "down" | "dpad_down" => button::DOWN,
        "left" | "dpad_left" => button::LEFT,
        "right" | "dpad_right" => button::RIGHT,
        "l1" => button::L1,
        "r1" => button::R1,
        "l2" => button::L2,
        "r2" => button::R2,
        "l3" => button::L3,
        "r3" => button::R3,
        "options" => button::OPTIONS,
        "share" | "create" => button::CREATE,
        "touchpad" => button::TOUCHPAD,
        "ps" => button::PS,
        _ => return None,
    })
}

/// A stick axis, -1 (left or up) to 1 (right or down), as the pad's byte.
fn axis(v: f64) -> u8 {
    let v = if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    ((v + 1.0) * 127.5).round().clamp(0.0, 255.0) as u8
}

fn trigger(v: f64) -> u8 {
    let v = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (v * 255.0).round() as u8
}

#[derive(Deserialize, Clone, Default)]
pub(crate) struct PadStep {
    #[serde(default)]
    buttons: Vec<String>,
    #[serde(default)]
    left: Option<[f64; 2]>,
    #[serde(default)]
    right: Option<[f64; 2]>,
    #[serde(default)]
    l2: Option<f64>,
    #[serde(default)]
    r2: Option<f64>,
    #[serde(default)]
    duration_ms: Option<u64>,
}

impl PadStep {
    fn state(&self) -> Result<PadState, String> {
        let mut s = PadState::NEUTRAL;
        for b in &self.buttons {
            s.buttons |= button_bit(b).ok_or_else(|| format!("no button {b:?}"))?;
        }
        if let Some([x, y]) = self.left {
            s.lx = axis(x);
            s.ly = axis(y);
        }
        if let Some([x, y]) = self.right {
            s.rx = axis(x);
            s.ry = axis(y);
        }
        s.l2 = trigger(self.l2.unwrap_or(0.0));
        s.r2 = trigger(self.r2.unwrap_or(0.0));
        // A real controller sets the trigger bits too; some games read only them.
        if s.l2 > 0 {
            s.buttons |= button::L2;
        }
        if s.r2 > 0 {
            s.buttons |= button::R2;
        }
        Ok(s)
    }

    fn ms(&self) -> u64 {
        self.duration_ms.unwrap_or(100).clamp(1, MAX_STEP_MS)
    }
}

#[derive(Deserialize)]
pub(crate) struct PadPressReq {
    #[serde(default, alias = "console", alias = "host")]
    addr: String,
    /// One step, given at the top level.
    #[serde(flatten)]
    one: PadStep,
    /// Or a sequence: each step held for its time, then released for `gap_ms`.
    #[serde(default)]
    steps: Vec<PadStep>,
    #[serde(default)]
    gap_ms: Option<u64>,
    /// The console user to seat the pad in (with `bind`), by id.
    #[serde(default)]
    user: Option<u32>,
    #[serde(default)]
    bind: bool,
    #[serde(default)]
    keep_s: Option<u64>,
}

/// The steps a request means, checked.
fn plan(req: &PadPressReq) -> Result<(Vec<(PadState, u64)>, u64), String> {
    let steps: Vec<PadStep> = if req.steps.is_empty() {
        vec![req.one.clone()]
    } else {
        req.steps.clone()
    };
    if steps.len() > MAX_STEPS {
        return Err(format!("at most {MAX_STEPS} steps"));
    }
    let gap = req.gap_ms.unwrap_or(100).min(MAX_STEP_MS);
    let mut total = 0u64;
    let mut out = Vec::new();
    for s in &steps {
        let st = s.state()?;
        total += s.ms() + gap;
        out.push((st, s.ms()));
    }
    if total > MAX_TOTAL_MS {
        return Err(format!("the steps take {total} ms; at most {MAX_TOTAL_MS}"));
    }
    Ok((out, gap))
}

/// The free player place to use, highest first; `None` when guests hold all three.
fn free_slot(status: &Value) -> Option<u8> {
    let slots = status.get("slots")?.as_array()?;
    (vpad::FIRST_SLOT..=vpad::LAST_SLOT).rev().find(|s| {
        slots.iter().any(|x| {
            x.get("slot").and_then(Value::as_u64) == Some(u64::from(*s))
                && x.get("open").and_then(Value::as_bool) == Some(false)
        })
    })
}

fn unsupported() -> Response {
    fail(
        StatusCode::NOT_IMPLEMENTED,
        "unsupported",
        "The helper on this PS4 makes no virtual controllers. Send a newer helper.",
    )
}

fn console_err(e: anyhow::Error) -> Response {
    fail(StatusCode::BAD_GATEWAY, "console", format!("{e:#}"))
}

/// Opens a pad (blocking).
fn open(addr: &str, user: Option<u32>, bind: bool) -> Result<Lease, Response> {
    let status = vpad::status(addr)
        .map_err(console_err)?
        .ok_or_else(unsupported)?;
    vpad::remember_pads(addr, true);
    let slot = free_slot(&status).ok_or_else(|| {
        fail(
            StatusCode::CONFLICT,
            "no_free_pad",
            "every guest controller place (players 2-4) is in use, by Play Together guests",
        )
    })?;
    let tok = token();
    let bind_req = user.filter(|_| bind).map(|user| Bind { user, owner: true });
    let mut opened = vpad::open_with(addr, slot, &tok, None, bind_req)
        .map_err(console_err)?
        .ok_or_else(unsupported)?;
    if !opened.ok
        && bind_req.is_some()
        && opened.err.as_deref().is_some_and(vpad::bind_err::is_bind)
    {
        // The seat was refused with nothing made: make the pad unseated.
        opened = vpad::open_with(addr, slot, &tok, None, None)
            .map_err(console_err)?
            .ok_or_else(unsupported)?;
        opened.bound = Some(false);
    }
    if !opened.ok {
        let err = opened.err.unwrap_or_else(|| "vpad_failed".into());
        return Err(fail(
            StatusCode::CONFLICT,
            &err,
            format!("the console did not make the controller: {err}"),
        ));
    }
    Ok(Lease {
        slot,
        token: tok,
        seq: 0,
        user: bind_req.map(|b| b.user),
        bound: opened.bound,
        until: Instant::now(),
    })
}

fn send(addr: &str, lease: &mut Lease, state: &PadState) -> Result<(), Response> {
    lease.seq += 1;
    let item = StateItem {
        slot: lease.slot,
        token: lease.token.clone(),
        seq: lease.seq,
        state: state.clone(),
    };
    match vpad::state(addr, &item) {
        Ok(Some(a)) if a.ok => Ok(()),
        Ok(Some(a)) => {
            let err = a.err.unwrap_or_else(|| "vpad_failed".into());
            Err(fail(
                StatusCode::CONFLICT,
                &err,
                format!("the controller input was refused: {err}"),
            ))
        }
        Ok(None) => Err(unsupported()),
        Err(e) => Err(console_err(e)),
    }
}

/// Holds `state` for `ms`, sending it again every [`RESEND`] (blocking).
fn hold(addr: &str, lease: &mut Lease, state: &PadState, ms: u64) -> Result<(), Response> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        send(addr, lease, state)?;
        let now = Instant::now();
        if now >= end {
            return Ok(());
        }
        std::thread::sleep(RESEND.min(end - now));
        if Instant::now() >= end {
            return Ok(());
        }
    }
}

fn close(addr: &str, lease: &Lease) {
    let _ = vpad::close(addr, lease.slot, &lease.token);
}

/// Removes the pad once its keep time has passed (one watcher per console).
fn watch(addr: String) {
    static WATCHING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let w = WATCHING.get_or_init(|| Mutex::new(Default::default()));
    if !w
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(addr.clone())
    {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _run = run_lock().lock().await;
            let expired = {
                let mut m = leases().lock().unwrap_or_else(|e| e.into_inner());
                match m.get(&addr) {
                    Some(l) if Instant::now() >= l.until => m.remove(&addr),
                    Some(_) => continue,
                    None => None,
                }
            };
            if let Some(l) = expired {
                let a = addr.clone();
                let _ = tokio::task::spawn_blocking(move || close(&a, &l)).await;
            }
            // Nothing held now: stop watching (the next press starts a watcher again).
            let mut ws = w.lock().unwrap_or_else(|e| e.into_inner());
            if !leases()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&addr)
            {
                ws.remove(&addr);
                return;
            }
        }
    });
}

/// The PS4 named, or the one saved PS4 when none is (lib.rs `need_addr`).
fn required_addr(a: &str) -> Option<String> {
    crate::need_addr(Some(a.to_string()))
}

fn no_addr() -> Response {
    fail(StatusCode::BAD_REQUEST, "bad_request", "addr is required")
}

/// `POST /api/ps4/pad/press`
pub(crate) async fn press(Json(req): Json<PadPressReq>) -> Response {
    let Some(addr) = required_addr(&req.addr) else {
        return no_addr();
    };
    let (steps, gap) = match plan(&req) {
        Ok(p) => p,
        Err(e) => return fail(StatusCode::BAD_REQUEST, "bad_request", e),
    };
    let keep = Duration::from_secs(req.keep_s.unwrap_or(DEFAULT_KEEP_S).min(MAX_KEEP_S));
    let _run = run_lock().lock().await;
    let held = leases()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&addr);
    let user = req.user;
    let bind = req.bind;
    let a = addr.clone();
    let res = tokio::task::spawn_blocking(
        move || -> Result<(Lease, Value), (Option<Lease>, Response)> {
            // A held pad asked for another user is replaced; the same one is reused.
            let want = user.filter(|_| bind);
            let (mut lease, made) = match held {
                Some(l) if l.user == want => (l, false),
                other => {
                    if let Some(l) = other {
                        close(&a, &l);
                    }
                    (open(&a, user, bind).map_err(|r| (None, r))?, true)
                }
            };
            let started = Instant::now();
            let mut sent = 0usize;
            for (state, ms) in &steps {
                if let Err(r) = hold(&a, &mut lease, state, *ms) {
                    let _ = send(&a, &mut lease, &PadState::NEUTRAL);
                    return Err((Some(lease), r));
                }
                sent += 1;
                if let Err(r) = hold(&a, &mut lease, &PadState::NEUTRAL, gap.max(1)) {
                    return Err((Some(lease), r));
                }
            }
            let body = json!({
                "ok": true,
                "slot": lease.slot,
                "player": lease.slot,
                "user": lease.user,
                "bound": lease.bound,
                "new_pad": made,
                "steps": sent,
                "took_ms": started.elapsed().as_millis() as u64,
            });
            Ok((lease, body))
        },
    )
    .await;
    let (mut lease, mut body) = match res {
        Ok(Ok(x)) => x,
        Ok(Err((lease, r))) => {
            if let Some(mut l) = lease {
                l.until = Instant::now() + keep;
                leases()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(addr.clone(), l);
                watch(addr);
            }
            return r;
        }
        Err(e) => {
            return fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("task: {e}"),
            )
        }
    };
    lease.until = Instant::now() + keep;
    body["kept_s"] = keep.as_secs().into();
    leases()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(addr.clone(), lease);
    watch(addr);
    Json(body).into_response()
}

#[derive(Deserialize)]
pub(crate) struct PadReleaseReq {
    #[serde(default, alias = "console", alias = "host")]
    addr: String,
}

/// `POST /api/ps4/pad/release`
pub(crate) async fn release(Json(req): Json<PadReleaseReq>) -> Response {
    let Some(addr) = required_addr(&req.addr) else {
        return no_addr();
    };
    let _run = run_lock().lock().await;
    let held = leases()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&addr);
    let Some(l) = held else {
        return Json(json!({"ok": true, "removed": false})).into_response();
    };
    let slot = l.slot;
    let _ = tokio::task::spawn_blocking(move || close(&addr, &l)).await;
    Json(json!({"ok": true, "removed": true, "slot": slot})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(v: Value) -> PadPressReq {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn axes_and_triggers_map_to_bytes() {
        assert_eq!(axis(0.0), 128);
        assert_eq!(axis(-1.0), 0);
        assert_eq!(axis(1.0), 255);
        assert_eq!(axis(f64::NAN), 128);
        assert_eq!(trigger(1.0), 255);
        assert_eq!(trigger(-3.0), 0);
    }

    #[test]
    fn free_slot_takes_the_highest_free_place() {
        let s = json!({"ok": true, "slots": [{"slot": 2, "open": false}, {"slot": 3, "open": false}, {"slot": 4, "open": true}]});
        assert_eq!(free_slot(&s), Some(3));
        let full = json!({"ok": true, "slots": [{"slot": 2, "open": true}, {"slot": 3, "open": true}, {"slot": 4, "open": true}]});
        assert_eq!(free_slot(&full), None);
    }

    #[test]
    fn one_step_at_the_top_level() {
        let r = req(
            json!({"addr": "1.2.3.4", "buttons": ["cross", "l1"], "left": [1.0, 0.0], "r2": 1.0, "duration_ms": 250}),
        );
        let (steps, gap) = plan(&r).unwrap();
        assert_eq!(steps.len(), 1);
        let (s, ms) = &steps[0];
        assert_eq!(*ms, 250);
        assert_eq!(gap, 100);
        assert_eq!(s.buttons, button::CROSS | button::L1 | button::R2);
        assert_eq!((s.lx, s.ly, s.r2), (255, 128, 255));
    }

    #[test]
    fn sequences_are_bounded_and_names_checked() {
        let r = req(
            json!({"addr": "a", "steps": [{"buttons": ["down"]}, {"buttons": ["cross"], "duration_ms": 50}], "gap_ms": 200}),
        );
        let (steps, gap) = plan(&r).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(gap, 200);
        assert_eq!(steps[0].1, 100);
        assert!(plan(&req(json!({"addr": "a", "buttons": ["jump"]}))).is_err());
        let long: Vec<Value> = (0..20).map(|_| json!({"duration_ms": 5000})).collect();
        assert!(plan(&req(json!({"addr": "a", "steps": long}))).is_err());
        let many: Vec<Value> = (0..65).map(|_| json!({})).collect();
        assert!(plan(&req(json!({"addr": "a", "steps": many}))).is_err());
    }

    #[test]
    fn a_user_is_named_by_id() {
        let r = req(json!({"addr": "a", "user": 353137057, "bind": true}));
        assert_eq!((r.user, r.bind), (Some(353137057), true));
        assert!(
            serde_json::from_value::<PadPressReq>(json!({"addr": "a", "user": "Player"})).is_err()
        );
    }
}
