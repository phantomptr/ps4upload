//! "Play from another device" starts Play itself (`crate::join::self_play::start`): when the
//! host's own device is let in and no Remote Play session runs for its console, the engine wakes
//! the PS4 and starts the session with no page open anywhere, as the app's own start does (rp.rs
//! `begin`: the paired user from the engine's own store). Starting this one console's session is all the device may do beside playing:
//!
//! * a session that already runs is joined, never started again or changed; one for another
//!   console is left alone and the device is told so;
//! * at most [`STARTS_MAX`] starts in [`STARTS_WINDOW`], whoever asks, so a page that reconnects
//!   in a loop can't wake the PS4 again and again;
//! * a session started here ends [`LEAVE_AFTER`] after the device left or was lost, unless the host
//!   opened a page on it or a Play Room. One the host started is never ended from here;
//! * the PS4 is never put to rest and no game is closed;
//! * the host can turn it off (`start` in `POST /api/join/self/settings`): the device then waits
//!   for the host to start Play, as in 0.0.21;
//! * one device at a time: another one that comes while one plays is told which, and takes over
//!   only when it says so (`{"self_take": 1}`); the first is told why it stopped (`bye` "taken").
//!
//! This device's page is told each step: `{"self_start": {"stage": "waking" | "starting" |
//! "passcode" | "failed", "console", "retry"?, "why"?, "wait_s"?, "other"?}}`. It may answer `{"self_again":
//! 1}` (try again after "failed") and `{"self_passcode": "1234" | null}` (the PS4 user's sign-in
//! passcode, or don't enter it). The passcode goes to the console and is never kept or logged.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Starts from other devices at most, in [`STARTS_WINDOW`].
pub(crate) const STARTS_MAX: usize = 3;
pub(crate) const STARTS_WINDOW: Duration = Duration::from_secs(5 * 60);
/// From the start to the first picture at most (a PS4 in rest mode takes up to a minute).
pub(crate) const START_WAIT: Duration = Duration::from_secs(if cfg!(test) { 20 } else { 120 });
/// A session started here with no device on it, no page and no room ends after this.
pub(crate) const LEAVE_AFTER: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

/// The picture when none was chosen and nobody played here yet: every PS4 streams it.
pub(crate) const PICTURE: (u32, u32) = (720, 60);

/// One more start now, unless [`STARTS_MAX`] were made in the window. Err: wait this long.
pub(crate) fn allow(starts: &mut VecDeque<Instant>, now: Instant) -> Result<(), u64> {
    while starts
        .front()
        .is_some_and(|t| now.saturating_duration_since(*t) >= STARTS_WINDOW)
    {
        starts.pop_front();
    }
    if starts.len() >= STARTS_MAX {
        let first = starts.front().copied().unwrap_or(now);
        return Err(STARTS_WINDOW
            .saturating_sub(now.saturating_duration_since(first))
            .as_secs()
            .max(1));
    }
    starts.push_back(now);
    Ok(())
}

/// Where a session on its way is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Progress {
    Waking,
    Starting,
    /// The PS4 asks for the user's sign-in passcode (true: the last one was wrong).
    Passcode(bool),
    Playing,
    Ended(String),
}

/// The word the page gets for how a start ended: a few it has words for, else `failed`.
pub(crate) fn why_word(code: &str) -> &'static str {
    match code {
        "no_credentials" | "no_such_user" | "keys" | "pairing_unknown" | "not_registered" => {
            "not_paired"
        }
        "asleep" | "unreachable" | "wake_failed" => "no_answer",
        "rp_off" => "rp_off",
        "in_use" | "held" => "in_use",
        "busy" => "busy",
        "busy_other" => "other_console",
        "passcode_cancelled" | "passcode_timeout" | "passcode_too_many" => "passcode",
        "timeout" => "timeout",
        _ => "failed",
    }
}

#[cfg(not(test))]
mod driver {
    use super::{Progress, PICTURE};
    use crate::rp::{Ask, NoStart, Session};
    use crate::rp_ws::Phase;
    use std::sync::Arc;

    /// A session started here with nobody on it ends by itself after this (it is kept alive while
    /// the device plays or waits, [`keep`]).
    const KEEP_ALIVE_S: u64 = 120;

    fn session(console: &str, id: u64) -> Option<Arc<Session>> {
        crate::room_rp::rp()?.get(console).filter(|s| s.id == id)
    }

    /// The session's id, and whether it was started now (false: one ran there already).
    pub(crate) async fn start(
        console: &str,
        picture: Option<(u32, u32)>,
    ) -> Result<(u64, bool), String> {
        let st = crate::room_rp::state().ok_or("failed")?;
        crate::rp::wait_for_ending(&st.rp, console).await;
        if let Some(s) = st.rp.running() {
            if crate::room_rp::host_key(&s.addr) != crate::room_rp::host_key(console) {
                return Err("busy_other".into());
            }
            if !crate::rp::ending(&s) {
                s.touch();
                return Ok((s.id, false));
            }
        }
        // As the person last played here (their user, the picture), else the defaults.
        let last = st.rp.last_start(console);
        let (height, fps) = picture
            .or_else(|| last.as_ref().map(|l| (l.height, l.fps)))
            .unwrap_or(PICTURE);
        let ask = Ask {
            user: last.as_ref().and_then(|l| l.user.clone()),
            height,
            fps,
            bitrate_kbps: last
                .filter(|_| picture.is_none())
                .and_then(|l| l.bitrate_kbps),
            keep_alive_s: KEEP_ALIVE_S,
            ..Ask::default()
        };
        match crate::rp::begin(&st, console, ask) {
            Ok(s) => Ok((s.id, true)),
            Err(NoStart::NotPaired | NoStart::NoSuchUser(_) | NoStart::Damaged) => {
                Err("no_credentials".into())
            }
            Err(NoStart::Busy(_)) => Err("busy".into()),
            Err(NoStart::NoDataDir | NoStart::Spawn(_)) => Err("failed".into()),
        }
    }

    pub(crate) fn progress(console: &str, id: u64) -> Progress {
        let Some(s) = session(console, id) else {
            return Progress::Ended("ended".into());
        };
        match s.shared.phase() {
            Phase::Streaming => Progress::Playing,
            Phase::Starting => {
                if let Some(wrong) = s.shared.passcode_asked() {
                    Progress::Passcode(wrong)
                } else if s
                    .shared
                    .stages()
                    .last()
                    .is_some_and(|v| v["stage"] == "waking")
                {
                    Progress::Waking
                } else {
                    Progress::Starting
                }
            }
            Phase::Idle | Phase::Ending => Progress::Ended(crate::rp::ended_code(&s)),
        }
    }

    /// The passcode goes to the PS4 only: never kept or logged.
    pub(crate) fn passcode(console: &str, id: u64, digits: Option<String>) -> bool {
        use ps4upload_rp::rp_stream::{valid_passcode, Passcode};
        let answer = match digits {
            None => Passcode::Cancel,
            Some(d) if valid_passcode(d.trim()) => Passcode::Digits(d.trim().to_string()),
            Some(_) => return false,
        };
        session(console, id).is_some_and(|s| {
            s.shared.passcode_asked().is_some() && s.shared.answer_passcode(answer)
        })
    }

    pub(crate) fn keep(console: &str, id: u64) {
        if let Some(s) = session(console, id) {
            s.touch();
        }
    }

    /// Ends it, unless a page shows it.
    pub(crate) fn release(console: &str, id: u64) {
        if let Some(s) = session(console, id).filter(|s| s.shared.viewer_count() == 0) {
            s.stop();
        }
    }

    pub(crate) fn page_attached(console: &str) -> bool {
        crate::room_rp::rp()
            .and_then(|rp| rp.get(console))
            .is_some_and(|s| s.shared.viewer_count() > 0)
    }
}

pub(super) use driver::{keep, page_attached, passcode, progress, release, start};

/// Tests: a pretend console. Nothing real is ever woken or started in a test.
#[cfg(test)]
pub(crate) mod driver {
    use super::Progress;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// How the next starts go on a console.
    #[derive(Clone, Debug, Default)]
    pub(crate) struct Plan {
        /// Refused at once with this code.
        pub refuse: Option<&'static str>,
        /// Ends before the picture with this code.
        pub end: Option<&'static str>,
        /// Asks for this passcode.
        pub passcode: Option<&'static str>,
        pub waking: Duration,
        pub starting: Duration,
    }

    struct Run {
        session: u64,
        at: Instant,
        plan: Plan,
        passed: bool,
        wrong: bool,
    }

    #[derive(Default)]
    pub(crate) struct Fake {
        pub plans: HashMap<String, Plan>,
        run: HashMap<String, Run>,
        next: u64,
        pub starts: Vec<String>,
        pub pictures: Vec<Option<(u32, u32)>>,
        pub released: Vec<String>,
        pub pages: Vec<String>,
    }

    pub(crate) static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

    pub(crate) fn with<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
        f(FAKE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(Fake::default))
    }

    fn live(console: &str, session: u64) {
        crate::join::FAKE_LIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(console.to_string(), session);
    }

    pub(crate) async fn start(
        console: &str,
        picture: Option<(u32, u32)>,
    ) -> Result<(u64, bool), String> {
        let key = crate::join::host_key(console);
        let r = with(|f| {
            f.starts.push(key.clone());
            f.pictures.push(picture);
            let plan = f.plans.get(&key).cloned().unwrap_or(Plan {
                refuse: Some("no_credentials"),
                ..Plan::default()
            });
            if let Some(c) = plan.refuse {
                return Err(c.to_string());
            }
            f.next += 1;
            let session = 7000 + f.next;
            f.run.insert(
                key.clone(),
                Run {
                    session,
                    at: Instant::now(),
                    plan,
                    passed: false,
                    wrong: false,
                },
            );
            Ok(session)
        })?;
        live(&key, r);
        Ok((r, true))
    }

    pub(crate) fn progress(console: &str, session: u64) -> Progress {
        let key = crate::join::host_key(console);
        let p = with(|f| {
            let Some(r) = f.run.get(&key).filter(|r| r.session == session) else {
                return Progress::Ended("ended".into());
            };
            let t = r.at.elapsed();
            if t < r.plan.waking {
                return Progress::Waking;
            }
            if t < r.plan.waking + r.plan.starting {
                return Progress::Starting;
            }
            if let Some(c) = r.plan.end {
                return Progress::Ended(c.into());
            }
            if r.plan.passcode.is_some() && !r.passed {
                return Progress::Passcode(r.wrong);
            }
            Progress::Playing
        });
        if matches!(p, Progress::Ended(_)) {
            live(&key, 0);
        }
        p
    }

    pub(crate) fn passcode(console: &str, session: u64, digits: Option<String>) -> bool {
        let key = crate::join::host_key(console);
        with(|f| {
            let Some(r) = f.run.get_mut(&key).filter(|r| r.session == session) else {
                return false;
            };
            match digits {
                None => r.plan.end = Some("passcode_cancelled"),
                Some(d) if Some(d.as_str()) == r.plan.passcode => r.passed = true,
                Some(_) => r.wrong = true,
            }
            true
        })
    }

    pub(crate) fn keep(_console: &str, _session: u64) {}

    pub(crate) fn release(console: &str, _session: u64) {
        let key = crate::join::host_key(console);
        with(|f| {
            f.run.remove(&key);
            f.released.push(key.clone());
        });
        live(&key, 0);
    }

    pub(crate) fn page_attached(console: &str) -> bool {
        let key = crate::join::host_key(console);
        with(|f| f.pages.contains(&key))
    }
}
