//! Work that goes on while the Android app is in the background.
//!
//! Android freezes the process of an app that is not on screen, and the engine runs inside it, so
//! an upload stopped when the person switched apps or locked the phone. This watcher asks the
//! engine every second what it is doing and, while anything runs, keeps a foreground service up
//! (`android_bg`): it keeps the process and the Wi-Fi going and shows the progress as a
//! notification. An iPhone has nothing like it; there the app keeps the screen on instead.
//!
//! "Running" is work in the engine, or work the page says it is doing itself (a download it
//! saves), said again within the last 5 minutes. The service stops 30 s after nothing runs.
//! The decisions live in [`step`], which is pure and unit-tested.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Deserialize;

/// What the page says counts this long after it last said it (it says it every minute): a page
/// that died cannot keep the service up forever.
const HOLD_TTL_MS: u64 = 5 * 60 * 1000;
/// Nothing running for this long stops the service. Covers the gap between queue items.
const IDLE_GRACE_MS: u64 = 30 * 1000;
/// While work runs, the service hears from the watcher at least this often, even with the same
/// text: its wake lock has a timeout and is renewed by these.
const KEEPALIVE_MS: u64 = 60 * 1000;
/// Weight of the newest sample in the speed average.
const EMA_ALPHA: f64 = 0.3;

/// One piece of work the engine does now (`ps4upload_engine::background::Job`; the engine is
/// linked in on a phone only, and these tests run on a computer).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Job {
    pub id: String,
    pub kind: &'static str,
    pub label: String,
    pub done: u64,
    /// 0 when it is not known.
    pub total: u64,
}

/// The notification's words; the page sends its language's, English until it does.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct BgStrings {
    pub uploading: String,
    pub installing: String,
    pub working: String,
    /// Work with no name to show.
    pub busy: String,
    pub jobs_running: String,
    pub progress_of: String,
    pub channel: String,
}

impl Default for BgStrings {
    fn default() -> Self {
        let s = |v: &str| v.to_string();
        Self {
            uploading: s("Uploading {name}"),
            installing: s("Installing {name}"),
            working: s("Working on {name}"),
            busy: s("PS4Upload is working"),
            jobs_running: s("{n} jobs running"),
            progress_of: s("{done} of {total}"),
            channel: s("Transfers in progress"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub title: String,
    pub text: String,
    /// `None` when the total is unknown (a bar that only moves).
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Start(Progress),
    Update(Progress),
    Stop,
    /// A job ended: the page looks at once, a hidden one's timers being slow.
    Ended,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Rate {
    bytes: u64,
    at_ms: u64,
    bps: f64,
}

#[derive(Debug, Default)]
pub struct State {
    /// The service (and its notification) is up.
    up: bool,
    idle_since_ms: Option<u64>,
    last: Option<Progress>,
    /// When the service was last told anything.
    last_sent_ms: u64,
    rates: HashMap<String, Rate>,
}

/// One look's decisions. `hold`: the page's own work, in its words ("" when it gave none).
pub fn step(
    state: &mut State,
    jobs: &[Job],
    hold: Option<&str>,
    strings: &BgStrings,
    now_ms: u64,
) -> Vec<Action> {
    let mut out = Vec::new();
    if state
        .rates
        .keys()
        .any(|id| !jobs.iter().any(|j| &j.id == id))
    {
        out.push(Action::Ended);
    }
    update_rates(&mut state.rates, jobs, now_ms);
    if !jobs.is_empty() || hold.is_some() {
        state.idle_since_ms = None;
        let p = format_progress(jobs, hold, &state.rates, strings);
        if !state.up {
            state.up = true;
            state.last_sent_ms = now_ms;
            out.push(Action::Start(p.clone()));
            state.last = Some(p);
        } else if state.last.as_ref() != Some(&p)
            || now_ms.saturating_sub(state.last_sent_ms) >= KEEPALIVE_MS
        {
            state.last_sent_ms = now_ms;
            out.push(Action::Update(p.clone()));
            state.last = Some(p);
        }
    } else if state.up {
        match state.idle_since_ms {
            None => {
                state.idle_since_ms = Some(now_ms);
                // The last job's 99% would otherwise stay there through the grace period.
                let p = format_progress(&[], None, &state.rates, strings);
                if state.last.as_ref() != Some(&p) {
                    out.push(Action::Update(p.clone()));
                    state.last = Some(p);
                }
            }
            Some(t) if now_ms.saturating_sub(t) >= IDLE_GRACE_MS => {
                state.up = false;
                state.idle_since_ms = None;
                state.last = None;
                out.push(Action::Stop);
            }
            Some(_) => {}
        }
    }
    out
}

/// Each job's speed: a moving average of its bytes over the time between looks. Jobs that ended
/// are forgotten.
fn update_rates(rates: &mut HashMap<String, Rate>, jobs: &[Job], now_ms: u64) {
    rates.retain(|id, _| jobs.iter().any(|j| &j.id == id));
    for j in jobs {
        match rates.get_mut(&j.id) {
            None => {
                rates.insert(
                    j.id.clone(),
                    Rate {
                        bytes: j.done,
                        at_ms: now_ms,
                        bps: 0.0,
                    },
                );
            }
            Some(r) => {
                let dt = now_ms.saturating_sub(r.at_ms);
                if dt == 0 {
                    continue;
                }
                let sample = j.done.saturating_sub(r.bytes) as f64 * 1000.0 / dt as f64;
                r.bps = if r.bps == 0.0 {
                    sample
                } else {
                    EMA_ALPHA * sample + (1.0 - EMA_ALPHA) * r.bps
                };
                r.bytes = j.done;
                r.at_ms = now_ms;
            }
        }
    }
}

/// `1.2 GB`, `38 MB`: one decimal below 10.
fn fmt_bytes(n: f64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut v = n.max(0.0);
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 || v >= 10.0 {
        format!("{v:.0} {}", UNITS[u])
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// "Uploading <name>" / "42% · 1.2 GB of 2.9 GB · 38 MB/s" for one job, "<n> jobs running" with
/// the sum for several, the page's own words when only it is busy.
fn format_progress(
    jobs: &[Job],
    hold: Option<&str>,
    rates: &HashMap<String, Rate>,
    s: &BgStrings,
) -> Progress {
    let page = hold.map(str::trim).filter(|h| !h.is_empty());
    let title = match jobs {
        [] => page.unwrap_or(&s.busy).to_string(),
        [one] if one.label.trim().is_empty() => page.unwrap_or(&s.busy).to_string(),
        [one] => {
            let words = match one.kind {
                "upload" => &s.uploading,
                "install" => &s.installing,
                _ => &s.working,
            };
            words.replace("{name}", one.label.trim())
        }
        many => s.jobs_running.replace("{n}", &many.len().to_string()),
    };
    let done: u64 = jobs.iter().map(|j| j.done).sum();
    // One job without a known total makes the sum meaningless as a part of a whole.
    let total: Option<u64> = if jobs.is_empty() {
        None
    } else {
        jobs.iter().map(|j| (j.total > 0).then_some(j.total)).sum()
    };
    let bps: f64 = jobs
        .iter()
        .filter_map(|j| rates.get(&j.id))
        .map(|r| r.bps)
        .sum();
    let percent = total.map(|t| ((done.min(t) as f64 / t as f64) * 100.0).floor() as u8);
    let mut parts = Vec::new();
    if let Some(p) = percent {
        parts.push(format!("{p}%"));
    }
    match total {
        Some(t) => parts.push(
            s.progress_of
                .replace("{done}", &fmt_bytes(done as f64))
                .replace("{total}", &fmt_bytes(t as f64)),
        ),
        None if done > 0 => parts.push(fmt_bytes(done as f64)),
        None => {}
    }
    if bps >= 1.0 {
        parts.push(format!("{}/s", fmt_bytes(bps)));
    }
    Progress {
        title,
        text: parts.join(" · "),
        percent,
    }
}

// ── What the page says ───────────────────────────────────────────────────────

struct Hold {
    words: String,
    at_ms: u64,
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);
static STRINGS: Mutex<Option<BgStrings>> = Mutex::new(None);

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn hold_at(now: u64) -> Option<String> {
    let hold = HOLD.lock().unwrap_or_else(|e| e.into_inner());
    hold.as_ref()
        .filter(|h| now.saturating_sub(h.at_ms) < HOLD_TTL_MS)
        .map(|h| h.words.clone())
}

/// The page has work running (what it is, in words; said again every minute while it lasts), or
/// none (null).
#[tauri::command]
pub fn bg_work_hold(words: Option<String>) {
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = words.map(|words| Hold {
        words,
        at_ms: now_ms(),
    });
}

/// The notification's words in the person's language.
#[tauri::command]
pub fn bg_strings(strings: BgStrings) {
    *STRINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(strings);
}

// ── The task ─────────────────────────────────────────────────────────────────

/// Start watching, once per process (Android can run setup again when its Activity is recreated).
#[cfg(target_os = "android")]
pub fn spawn(app: &tauri::AppHandle, engine: ps4upload_engine::AppState) {
    use std::sync::OnceLock;
    use std::time::Duration;
    use tauri::Emitter;

    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut state = State::default();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let jobs: Vec<Job> = ps4upload_engine::background::jobs(&engine)
                .into_iter()
                .map(|j| Job {
                    id: j.id,
                    kind: j.kind,
                    label: j.label,
                    done: j.done,
                    total: j.total,
                })
                .collect();
            let strings = STRINGS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default();
            let now = now_ms();
            let percent = |p: &Progress| p.percent.map_or(-1, i32::from);
            for a in step(&mut state, &jobs, hold_at(now).as_deref(), &strings, now) {
                match a {
                    Action::Start(p) => {
                        crate::android_bg::start(&p.title, &p.text, percent(&p), &strings.channel)
                    }
                    Action::Update(p) => crate::android_bg::update(&p.title, &p.text, percent(&p)),
                    Action::Stop => crate::android_bg::stop(),
                    Action::Ended => {
                        let _ = app.emit("bg-job-ended", ());
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, kind: &'static str, label: &str, done: u64, total: u64) -> Job {
        Job {
            id: id.into(),
            kind,
            label: label.into(),
            done,
            total,
        }
    }

    fn look(st: &mut State, jobs: &[Job], hold: Option<&str>, now: u64) -> Vec<Action> {
        step(st, jobs, hold, &BgStrings::default(), now)
    }

    #[test]
    fn a_running_job_starts_then_updates_the_service() {
        let mut st = State::default();
        let a = look(&mut st, &[job("j", "upload", "Game", 0, 100)], None, 0);
        assert!(matches!(a.as_slice(), [Action::Start(p)] if p.title == "Uploading Game"));
        // Nothing changed: nothing to say.
        assert!(look(&mut st, &[job("j", "upload", "Game", 0, 100)], None, 1000).is_empty());
        let a = look(&mut st, &[job("j", "upload", "Game", 50, 100)], None, 2000);
        assert!(matches!(a.as_slice(), [Action::Update(p)] if p.percent == Some(50)));
    }

    #[test]
    fn a_stalled_job_still_renews_the_service_once_a_minute() {
        let mut st = State::default();
        let stuck = [job("a", "upload", "Game", 10, 100)];
        look(&mut st, &stuck, None, 0);
        look(&mut st, &stuck, None, 2_000);
        assert!(look(&mut st, &stuck, None, 30_000).is_empty());
        let a = look(&mut st, &stuck, None, 63_000);
        assert!(matches!(a.as_slice(), [Action::Update(_)]), "{a:?}");
        assert!(look(&mut st, &stuck, None, 64_000).is_empty());
    }

    #[test]
    fn the_pages_own_work_keeps_the_service_up_in_its_words() {
        let mut st = State::default();
        let a = look(&mut st, &[], Some("Download: save.zip"), 0);
        assert!(matches!(a.as_slice(), [Action::Start(p)]
            if p.title == "Download: save.zip" && p.percent.is_none()));
        let mut st = State::default();
        let a = look(&mut st, &[], Some(""), 0);
        assert!(matches!(a.as_slice(), [Action::Start(p)] if p.title == "PS4Upload is working"));
    }

    #[test]
    fn the_service_stops_after_the_grace_period_not_before() {
        let mut st = State::default();
        look(&mut st, &[job("j", "upload", "Game", 1, 2)], None, 0);
        let a = look(&mut st, &[], None, 1_000);
        assert!(a.contains(&Action::Ended), "{a:?}");
        assert!(a
            .iter()
            .any(|a| matches!(a, Action::Update(p) if p.percent.is_none())));
        assert!(look(&mut st, &[], None, 30_999).is_empty());
        assert_eq!(look(&mut st, &[], None, 31_000), vec![Action::Stop]);
        // Stopped: nothing more to say.
        assert!(look(&mut st, &[], None, 90_000).is_empty());
    }

    #[test]
    fn work_back_in_the_grace_period_keeps_the_service() {
        let mut st = State::default();
        look(&mut st, &[job("a", "upload", "A", 1, 2)], None, 0);
        look(&mut st, &[], None, 1_000);
        let a = look(&mut st, &[job("b", "install", "B", 0, 0)], None, 20_000);
        assert!(matches!(a.as_slice(), [Action::Update(p)] if p.title == "Installing B"));
        // The idle clock starts again.
        assert!(!look(&mut st, &[], None, 32_000).contains(&Action::Stop));
    }

    #[test]
    fn the_text_has_percent_bytes_and_speed() {
        let mut st = State::default();
        let at = |n| [job("j", "upload", "Bloodborne", n, 2_900_000_000)];
        look(&mut st, &at(1_180_000_000), None, 0);
        let a = look(&mut st, &at(1_218_000_000), None, 1000);
        let [Action::Update(p)] = a.as_slice() else {
            panic!("{a:?}")
        };
        assert_eq!(p.text, "42% · 1.2 GB of 2.9 GB · 38 MB/s");
    }

    #[test]
    fn several_jobs_add_up_and_an_unknown_total_has_no_percent() {
        let mut st = State::default();
        let a = look(
            &mut st,
            &[
                job("a", "upload", "A", 1_000_000, 4_000_000),
                job("b", "install", "B", 1_000_000, 4_000_000),
            ],
            None,
            0,
        );
        assert!(matches!(a.as_slice(), [Action::Start(p)]
            if p.title == "2 jobs running" && p.text == "25% · 2.0 MB of 8.0 MB"));
        let mut st = State::default();
        let a = look(&mut st, &[job("a", "job", "", 5_000, 0)], None, 0);
        assert!(matches!(a.as_slice(), [Action::Start(p)]
            if p.title == "PS4Upload is working" && p.text == "5.0 kB" && p.percent.is_none()));
    }

    #[test]
    fn what_the_page_says_is_forgotten_when_it_stops_saying_it() {
        bg_work_hold(Some("x".into()));
        let now = now_ms();
        assert_eq!(hold_at(now).as_deref(), Some("x"));
        assert_eq!(hold_at(now + HOLD_TTL_MS), None);
        bg_work_hold(None);
        assert_eq!(hold_at(now), None);
    }

    #[test]
    fn words_the_page_did_not_send_stay_english() {
        let s: BgStrings = serde_json::from_str(r#"{"uploading":"Envoi de {name}"}"#).unwrap();
        assert_eq!(s.uploading, "Envoi de {name}");
        assert_eq!(s.installing, "Installing {name}");
    }
}
