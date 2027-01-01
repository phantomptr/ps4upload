//! Wake & sign in without a stream: the PS4 wakes and its paired user is signed in, without
//! starting Remote Play (ps4upload-rp `sign_in`).
//!
//! `POST /api/ps4/power/wake-login {addr, ask_passcode?}` wakes the PS4 (when it rests) and opens
//! a Remote Play control session as the paired user, which signs that user in, then lets it go.
//! When the user has a login passcode and `ask_passcode` is true, the engine keeps that session
//! open (heartbeats answered) and the call answers `{"state": "passcode", "id": "<token>",
//! "retry": bool, "wait_s": 180}`. `POST /api/ps4/power/wake-login/passcode` with `{"id",
//! "passcode": "1234"}` or `{"id", "cancel": true}` continues it; its answer is the final result
//! or another `"state": "passcode"` (a wrong one: `retry` true). Only the holder of the token can
//! answer. The session ends by itself 180 s after an unanswered ask, or after five wrong ones.
//!
//! Without `ask_passcode` (an automatic wake), a passcode request ends the sign-in at once:
//! `{"ok": true, "signed_in": false, "passcode_needed": true}`; the PS4 is awake at its
//! passcode screen.
//!
//! The passcode is passed to the PS4 and never logged or kept. Not tried on a PS4 yet.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex, OnceLock};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_rp::rp_login_pin::PasscodePrompt;
use ps4upload_rp::rp_stream::{
    valid_passcode, Passcode, PASSCODE_CANCELLED, PASSCODE_CONSOLE_GAVE_UP, PASSCODE_TIMEOUT,
    PASSCODE_TOO_MANY, PASSCODE_WAIT,
};
use ps4upload_rp::SignIn;
use serde_json::json;
use tokio::sync::mpsc;

use crate::{api_err, AppState};

const LOG: &str = "power";

/// What the sign-in thread tells the waiting request.
enum Event {
    Passcode { retry: bool },
    Done(anyhow::Result<SignIn>),
}

/// A sign-in held open while the user types the passcode.
struct Held {
    answers: std_mpsc::Sender<Passcode>,
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<Event>>,
    /// The PS4 is waiting for an answer (an answer at any other time is refused).
    asking: AtomicBool,
}

fn held() -> &'static Mutex<HashMap<String, Arc<Held>>> {
    static HELD: OnceLock<Mutex<HashMap<String, Arc<Held>>>> = OnceLock::new();
    HELD.get_or_init(Default::default)
}

fn forget(id: &str) {
    if let Ok(mut m) = held().lock() {
        m.remove(id);
    }
}

/// The sign-in thread's side: asks go out as events, answers come back over a channel.
struct ChannelPrompt {
    events: mpsc::UnboundedSender<Event>,
    answers: std_mpsc::Receiver<Passcode>,
    gone: bool,
}

impl PasscodePrompt for ChannelPrompt {
    fn passcode_needed(&mut self, retry: bool) {
        ps4upload_core::clog!(
            Info,
            LOG,
            "wake-login: the PS4 asks for the user's passcode (retry {retry})"
        );
        if self.events.send(Event::Passcode { retry }).is_err() {
            self.gone = true;
        }
    }
    fn passcode(&mut self) -> Option<Passcode> {
        match self.answers.try_recv() {
            Ok(a) => Some(a),
            Err(std_mpsc::TryRecvError::Empty) => None,
            Err(std_mpsc::TryRecvError::Disconnected) => {
                self.gone = true;
                None
            }
        }
    }
    fn stopped(&mut self) -> bool {
        self.gone
    }
}

/// The sign-in itself, given who (if anyone) types the passcode.
pub(crate) type SignInJob =
    Box<dyn FnOnce(Option<&mut dyn PasscodePrompt>) -> anyhow::Result<SignIn> + Send>;

fn token() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Run a Wake & sign in; with `ask`, a passcode request is handed to the caller (see the module
/// notes) instead of ending the sign-in.
pub(crate) async fn run(job: SignInJob, ask: bool) -> Response {
    if !ask {
        let r = tokio::task::spawn_blocking(move || job(None))
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r);
        return finished(r);
    }
    let id = token();
    let (etx, erx) = mpsc::unbounded_channel();
    let (atx, arx) = std_mpsc::channel();
    let h = Arc::new(Held {
        answers: atx,
        events: tokio::sync::Mutex::new(erx),
        asking: AtomicBool::new(false),
    });
    if let Ok(mut m) = held().lock() {
        m.insert(id.clone(), h.clone());
    }
    let thread_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let mut prompt = ChannelPrompt {
            events: etx.clone(),
            answers: arx,
            gone: false,
        };
        let r = job(Some(&mut prompt));
        // Gone from the table first: a late answer is "expired", not "not asking".
        forget(&thread_id);
        let _ = etx.send(Event::Done(r));
    });
    next(&h, &id).await
}

/// Wait for the sign-in's next step and answer with it.
async fn next(h: &Held, id: &str) -> Response {
    let ev = h.events.lock().await.recv().await;
    match ev {
        Some(Event::Passcode { retry }) => {
            h.asking.store(true, Ordering::SeqCst);
            Json(json!({
                "state": "passcode",
                "id": id,
                "retry": retry,
                "wait_s": PASSCODE_WAIT.as_secs(),
            }))
            .into_response()
        }
        Some(Event::Done(r)) => {
            forget(id);
            finished(r)
        }
        None => {
            forget(id);
            finished(Err(anyhow::anyhow!("the sign-in ended unexpectedly")))
        }
    }
}

/// The stable code the app turns into words, for the passcode endings.
fn passcode_error_code(text: &str) -> Option<&'static str> {
    if text.contains(PASSCODE_CANCELLED) {
        Some("passcode_cancelled")
    } else if text.contains(PASSCODE_TOO_MANY) {
        Some("passcode_too_many")
    } else if text.contains(PASSCODE_TIMEOUT) || text.contains(PASSCODE_CONSOLE_GAVE_UP) {
        Some("passcode_timeout")
    } else {
        None
    }
}

fn finished(r: anyhow::Result<SignIn>) -> Response {
    match r {
        Ok(SignIn::SignedIn) => Json(json!({ "ok": true, "signed_in": true })).into_response(),
        Ok(SignIn::PasscodeNeeded) => {
            Json(json!({ "ok": true, "signed_in": false, "passcode_needed": true })).into_response()
        }
        Err(e) => {
            let text = format!("{e:#}");
            ps4upload_core::clog!(Warn, LOG, "wake-login: {text}");
            let off = || (crate::rp_page::error_status(&e)["code"] == "rp_off").then_some("rp_off");
            let reason = passcode_error_code(&text)
                .or_else(off)
                .unwrap_or("sign_in_failed");
            api_err(StatusCode::BAD_GATEWAY, reason, text)
        }
    }
}

#[derive(Debug, serde::Deserialize, Default)]
pub struct WakeLoginBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// Someone is there to type the user's login passcode if the PS4 asks.
    #[serde(default)]
    ask_passcode: bool,
}

/// `POST /api/ps4/power/wake-login {addr, ask_passcode?}`: see the module notes.
pub async fn wake_login(State(st): State<AppState>, Json(b): Json<WakeLoginBody>) -> Response {
    let Some(addr) = b
        .addr
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
    else {
        return crate::missing_addr();
    };
    let Some(dir) = st.data_dir.as_deref() else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder with the pairing (set PS4UPLOAD_DATA_DIR)",
        );
    };
    let Some(stored) = crate::rp::load(dir, &addr) else {
        return api_err(
            StatusCode::CONFLICT,
            "not_registered",
            "Wake & sign in uses the Remote Play pairing: pair this PS4 under Play first.",
        );
    };
    if st
        .rp
        .get(&addr)
        .is_some_and(|s| s.shared.phase() != crate::rp_ws::Phase::Idle)
    {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "A Remote Play stream with this PS4 is running: its user is already signed in.",
        );
    }
    let creds = match ps4upload_rp::SessionCreds::from_hex(
        &stored.creds.regist_key,
        &stored.creds.rp_key,
    ) {
        Ok(c) => c,
        Err(_) => {
            return api_err(
                StatusCode::CONFLICT,
                "not_registered",
                "The saved pairing for this PS4 is damaged. Forget it and pair again.",
            )
        }
    };
    ps4upload_core::clog!(Info, LOG, "wake-login {addr}");
    let job: SignInJob = Box::new(move |prompt| ps4upload_rp::sign_in(&addr, &creds, true, prompt));
    run(job, b.ask_passcode).await
}

/// A passcode as the app sent it: never printed, not even in a debug dump.
#[derive(serde::Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct PasscodeBody {
    id: String,
    #[serde(default)]
    passcode: Option<Secret>,
    #[serde(default)]
    cancel: bool,
}

/// `POST /api/ps4/power/wake-login/passcode {id, passcode | cancel}`: the user's answer.
pub async fn answer(Json(req): Json<PasscodeBody>) -> Response {
    let h = held().lock().ok().and_then(|m| m.get(&req.id).cloned());
    let Some(h) = h else {
        return api_err(
            StatusCode::NOT_FOUND,
            "passcode_expired",
            "This sign-in has ended: press Wake & sign in again.",
        );
    };
    let answer = if req.cancel {
        Passcode::Cancel
    } else {
        match req.passcode {
            Some(Secret(p)) if valid_passcode(&p) => Passcode::Digits(p),
            _ => {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "a passcode is four digits",
                )
            }
        }
    };
    if !h.asking.swap(false, Ordering::SeqCst) {
        return api_err(
            StatusCode::CONFLICT,
            "no_passcode_asked",
            "The PS4 is not waiting for a passcode right now.",
        );
    }
    if h.answers.send(answer).is_err() {
        forget(&req.id);
        return finished(Err(anyhow::anyhow!(PASSCODE_CONSOLE_GAVE_UP)));
    }
    next(&h, &req.id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    async fn body(r: Response) -> (StatusCode, serde_json::Value) {
        let status = r.status();
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&b).unwrap())
    }

    async fn send(id: &str, v: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let mut v = v;
        v["id"] = id.into();
        let req: PasscodeBody = serde_json::from_value(v).unwrap();
        body(answer(Json(req)).await).await
    }

    /// A PS4 that wants `good`, asking up to `asks` times, like ps4upload-rp's ctrl does.
    fn console(good: &'static str, asks: usize) -> SignInJob {
        Box::new(move |p: Option<&mut dyn PasscodePrompt>| {
            let Some(p) = p else {
                return Ok(SignIn::PasscodeNeeded);
            };
            for i in 0..asks {
                p.passcode_needed(i > 0);
                let t0 = Instant::now();
                let got = loop {
                    if p.stopped() {
                        anyhow::bail!(PASSCODE_CANCELLED);
                    }
                    if let Some(a) = p.passcode() {
                        break a;
                    }
                    if t0.elapsed() > Duration::from_millis(500) {
                        anyhow::bail!(PASSCODE_TIMEOUT);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                match got {
                    Passcode::Cancel => anyhow::bail!(PASSCODE_CANCELLED),
                    Passcode::Digits(d) if d == good => return Ok(SignIn::SignedIn),
                    Passcode::Digits(_) => {}
                }
            }
            anyhow::bail!(PASSCODE_TOO_MANY)
        })
    }

    #[tokio::test]
    async fn a_passcode_round_trip_signs_in_and_a_wrong_one_asks_again() {
        let (st, v) = body(run(console("1234", 5), true).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["state"], "passcode");
        assert_eq!(v["retry"], false);
        assert_eq!(v["wait_s"], 180);
        let id = v["id"].as_str().unwrap().to_string();
        assert_eq!(id.len(), 32);
        let (st, _) = send(&id, json!({ "passcode": "12" })).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        let (st, v) = send("nope", json!({ "passcode": "1234" })).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(v["reason"], "passcode_expired");
        let (st, v) = send(&id, json!({ "passcode": "0000" })).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["state"], "passcode");
        assert_eq!(v["retry"], true);
        let (st, v) = send(&id, json!({ "passcode": "1234" })).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["signed_in"], true);
        let (st, _) = send(&id, json!({ "passcode": "1234" })).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn cancel_ends_the_sign_in() {
        let (_, v) = body(run(console("1234", 5), true).await).await;
        let id = v["id"].as_str().unwrap().to_string();
        let (st, v) = send(&id, json!({ "cancel": true })).await;
        assert_eq!(st, StatusCode::BAD_GATEWAY);
        assert_eq!(v["reason"], "passcode_cancelled");
    }

    #[tokio::test]
    async fn five_wrong_passcodes_say_so() {
        let (_, mut v) = body(run(console("1234", 5), true).await).await;
        let id = v["id"].as_str().unwrap().to_string();
        for _ in 0..5 {
            assert_eq!(v["state"], "passcode");
            v = send(&id, json!({ "passcode": "0000" })).await.1;
        }
        assert_eq!(v["reason"], "passcode_too_many");
    }

    #[tokio::test]
    async fn an_automatic_wake_does_not_ask() {
        let (st, v) = body(run(console("1234", 5), false).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["signed_in"], false);
        assert_eq!(v["passcode_needed"], true);
        assert!(v.get("id").is_none());
    }

    #[tokio::test]
    async fn remote_play_off_has_its_own_reason() {
        for text in [
            "the PS4 took no Remote Play connection (connecting for session init: refused)",
            "session init refused (HTTP 403): 80108b12",
        ] {
            let (st, v) = body(run(Box::new(move |_| anyhow::bail!(text)), false).await).await;
            assert_eq!(st, StatusCode::BAD_GATEWAY);
            assert_eq!(v["reason"], "rp_off", "{text}");
        }
        let (_, v) = body(run(Box::new(|_| anyhow::bail!("timed out")), false).await).await;
        assert_eq!(v["reason"], "sign_in_failed");
    }

    #[test]
    fn a_passcode_is_never_printed() {
        let req: PasscodeBody =
            serde_json::from_value(json!({ "id": "x", "passcode": "1234" })).unwrap();
        assert!(!format!("{req:?}").contains("1234"));
    }
}
