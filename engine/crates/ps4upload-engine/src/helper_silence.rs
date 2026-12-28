//! "The PS4 went silent right after a helper send", noticed and written down.
//!
//! A PS4 can stop answering anything (the helper, the ELF loader on 9021) right after a helper
//! send: the old helper exits and the new one never starts. Why cannot be found without the
//! console. What this module does instead:
//!
//! - after a send that reached the PS4 ([`after_send`]), it watches the status checks the engine
//!   already runs (`GET /api/ps4/status`: nothing new is sent to the PS4 and the loader is never
//!   asked). When, within [`WATCH`] of the send and before the new helper answered, the checks begin
//!   to find the PS4 not answering at all (the network discovery and the helper's port both silent,
//!   which also means the loader is gone) and go on so for [`CONFIRM`], it records the silence in the engine log, with the helper
//!   versions, the PS4's firmware and model, the bytes sent and the seconds from the send to the
//!   silence. Never an address.
//! - for [`HOLD`] after such a silence, or until a person's send went through, no unattended send
//!   goes to that PS4 ([`auto_send_refusal`], checked by host_helper.rs).
//! - the app reads the record (`GET /api/ps4/helper-silence?addr=`, [`current`]) to tell the
//!   person what happened and what to do.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::Query;
use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How long after a send a PS4 that stops answering counts as gone silent by it.
pub(crate) const WATCH: Duration = Duration::from_secs(90);
/// How long nothing at all must answer before that counts: a PS4 that hangs never answers again, and
/// one missed answer while a helper is replaced means nothing.
pub(crate) const CONFIRM: Duration = Duration::from_secs(20);
/// How long unattended sends stay off for a PS4 that went silent after one (a person's
/// successful send ends it sooner).
pub(crate) const HOLD: Duration = Duration::from_secs(30 * 60);

/// What a helper send that reached the PS4 was.
#[derive(Debug, Clone, Default)]
pub(crate) struct SendFacts {
    /// The image's size.
    pub bytes: u64,
    /// Unattended (PS4Upload Play's Host sending the helper first).
    pub auto: bool,
}

/// The record of one silence. Built to be posted in public: no address, no serial.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct Silence {
    pub at_unix_ms: u64,
    pub helper_from: Option<String>,
    pub firmware: Option<String>,
    pub model: Option<String>,
    pub bytes_sent: u64,
    pub seconds_after_send: u64,
    /// `"automatic"` or `"by_hand"`.
    pub sent_by: &'static str,
    /// Unattended sends to this PS4 stay off until then (Unix ms), or a person's send.
    pub hold_until_unix_ms: u64,
}

/// What the status checks last said about a PS4.
#[derive(Debug, Clone, Default)]
struct Known {
    version: Option<String>,
    instance: Option<u64>,
    firmware: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Clone)]
struct Watch {
    ended: Instant,
    facts: SendFacts,
    old_version: Option<String>,
    old_instance: Option<u64>,
    /// Since when no check found anything answering.
    silent_since: Option<Instant>,
}

#[derive(Debug, Default)]
struct Console {
    known: Known,
    watch: Option<Watch>,
    /// The last silence, while it is the PS4's news.
    silence: Option<Silence>,
    /// Something answered from the PS4 again since that silence.
    answered_since: bool,
    hold_until: Option<Instant>,
}

fn book() -> MutexGuard<'static, HashMap<String, Console>> {
    static M: OnceLock<Mutex<HashMap<String, Console>>> = OnceLock::new();
    M.get_or_init(|| {
        // A hold outlives an app restart: kept in memory only, closing and opening the app ended
        // it, and the next unattended send went to a PS4 that had just gone silent.
        let now = now_ms();
        let consoles = load_holds()
            .into_iter()
            .filter(|(_, until)| *until > now)
            .map(|(k, until)| {
                let c = Console {
                    hold_until: Some(Instant::now() + Duration::from_millis(until - now)),
                    ..Console::default()
                };
                (k, c)
            })
            .collect();
        Mutex::new(consoles)
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// Where the holds are kept across restarts: PS4 key -> until (Unix ms).
fn holds_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None; // tests never touch the person's data folder
    }
    ps4upload_core::state_dir::state_dir().map(|d| d.join("helper_send_holds.json"))
}

fn load_holds() -> HashMap<String, u64> {
    holds_path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Writes the holds that still run. Called with the book locked, so writes never interleave.
fn save_holds(b: &HashMap<String, Console>) {
    let Some(p) = holds_path() else { return };
    let now = now_ms();
    let all: HashMap<&str, u64> = b
        .iter()
        .filter_map(|(k, c)| {
            let left = c.hold_until?.checked_duration_since(Instant::now())?;
            Some((k.as_str(), now + left.as_millis() as u64))
        })
        .collect();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(&all) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

fn key(host: &str) -> String {
    ps4upload_ava1::client::host_of(host).to_ascii_lowercase()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A helper send reached `console`: the next [`WATCH`] is watched. A person's send ends a hold.
pub(crate) fn after_send(console: &str, facts: SendFacts) {
    let mut b = book();
    let c = b.entry(key(console)).or_default();
    if !facts.auto {
        c.silence = None;
        if c.hold_until.take().is_some() {
            ps4upload_core::clog!(
                Info,
                "helper",
                "helper sent by hand after the PS4 went silent; automatic sends are on again"
            );
            save_holds(&b);
        }
    }
    let c = b.entry(key(console)).or_default();
    c.watch = Some(Watch {
        ended: Instant::now(),
        old_version: c.known.version.clone(),
        old_instance: c.known.instance,
        silent_since: None,
        facts,
    });
}

/// The send just watched for `console` went unattended (host_helper.rs).
pub(crate) fn mark_auto(console: &str) {
    if let Some(w) = book().get_mut(&key(console)).and_then(|c| c.watch.as_mut()) {
        w.facts.auto = true;
    }
}

/// A status check answered (`status_json`): the helper's version, instance, firmware and model
/// are noted, and a new helper (not the one the send replaced) ends the watch.
pub(crate) fn after_status_ok(console: &str, status: &Value) {
    let mut b = book();
    let c = b.entry(key(console)).or_default();
    let instance = status.get("instance_id").and_then(Value::as_u64);
    let text = |k: &str| {
        status
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(w) = &mut c.watch {
        w.silent_since = None;
        if w.old_instance.is_none() || instance != w.old_instance {
            c.watch = None;
        }
    }
    if c.silence.is_some() {
        c.answered_since = true;
    }
    c.known.instance = instance;
    if let Some(v) = text("version") {
        c.known.version = Some(v);
    }
    if let Some(f) = text("firmware") {
        c.known.firmware = Some(f);
    }
    if let Some(m) = text("model") {
        c.known.model = Some(m);
    }
}

/// A status check found nothing answering. `silent`: the network discovery and the helper's
/// port both said nothing (rest mode, or a port that refused, is not silence). The record, when
/// one is made.
pub(crate) fn after_status_failed(console: &str, silent: bool) -> Option<Silence> {
    let s = {
        let mut b = book();
        // Only a PS4 a send was watched for: a failed check of any other address adds nothing.
        let c = b.get_mut(&key(console))?;
        let w = c.watch.as_mut()?;
        if !silent {
            w.silent_since = None;
        }
        let after = w
            .silent_since
            .unwrap_or_else(Instant::now)
            .duration_since(w.ended);
        if after > WATCH {
            c.watch = None;
            return None;
        }
        if !silent || w.silent_since.get_or_insert_with(Instant::now).elapsed() < CONFIRM {
            return None;
        }
        let w = c.watch.take()?;
        let now = now_ms();
        let s = Silence {
            at_unix_ms: now,
            helper_from: w.old_version,
            firmware: c.known.firmware.clone(),
            model: c.known.model.clone(),
            bytes_sent: w.facts.bytes,
            seconds_after_send: after.as_secs(),
            sent_by: if w.facts.auto { "automatic" } else { "by_hand" },
            hold_until_unix_ms: now + HOLD.as_millis() as u64,
        };
        c.silence = Some(s.clone());
        c.answered_since = false;
        c.hold_until = Some(Instant::now() + HOLD);
        save_holds(&b);
        s
    };
    ps4upload_core::clog!(Error, "helper", "helper_send_silence: {}", describe(&s));
    Some(s)
}

/// One line of the record, for the log.
fn describe(s: &Silence) -> String {
    let or_unknown = |v: &Option<String>| v.clone().unwrap_or_else(|| "unknown".into());
    format!(
        "the PS4 stopped answering {} s after a helper send (old helper {}, firmware {}, model \
         {}, {} bytes sent {})",
        s.seconds_after_send,
        or_unknown(&s.helper_from),
        or_unknown(&s.firmware),
        or_unknown(&s.model),
        s.bytes_sent,
        if s.sent_by == "automatic" {
            "automatically"
        } else {
            "by hand"
        },
    )
}

/// Why an unattended send to `console` must not go now: it went silent after a send less than
/// [`HOLD`] ago and nobody has sent one by hand since. `None`: it may go.
pub(crate) fn auto_send_refusal(console: &str) -> Option<Duration> {
    let b = book();
    let until = b.get(&key(console))?.hold_until?;
    until.checked_duration_since(Instant::now())
}

/// What the app shows for `console`: the last silence, whether the PS4 answered since, and
/// whether unattended sends are still held. Null when there is nothing to say.
pub(crate) fn current(console: &str) -> Value {
    let b = book();
    let Some(c) = b.get(&key(console)) else {
        return Value::Null;
    };
    let Some(s) = &c.silence else {
        return Value::Null;
    };
    json!({
        "silence": s,
        "answered_since": c.answered_since,
        "held": c.hold_until.is_some_and(|u| u > Instant::now()),
    })
}

#[derive(Debug, Deserialize)]
pub(crate) struct SilenceQuery {
    #[serde(alias = "console", alias = "host")]
    addr: Option<String>,
}

/// `GET /api/ps4/helper-silence?addr=` → `{silence: {at_unix_ms, helper_from, firmware, model,
/// bytes_sent, seconds_after_send, sent_by, hold_until_unix_ms}, answered_since, held}`, or
/// `{silence: null}`: whether the PS4 stopped answering right after the last helper send. Read
/// from what the engine noted; the PS4 is not asked.
pub(crate) async fn route(Query(q): Query<SilenceQuery>) -> impl IntoResponse {
    let v = current(q.addr.as_deref().unwrap_or("").trim());
    Json(if v.is_null() {
        json!({ "silence": null })
    } else {
        v
    })
}

/// Test seam: makes the last send to `host` look `by` older.
#[cfg(test)]
pub(crate) fn tests_age_send(host: &str, by: Duration) {
    if let Some(w) = book().get_mut(&key(host)).and_then(|c| c.watch.as_mut()) {
        w.ended = w.ended.checked_sub(by).unwrap_or(w.ended);
    }
}

/// Test seam: as if nothing had answered from `host` for `by` longer than it has.
#[cfg(test)]
pub(crate) fn tests_age_silence(host: &str, by: Duration) {
    if let Some(at) = book()
        .get_mut(&key(host))
        .and_then(|c| c.watch.as_mut())
        .and_then(|w| w.silent_since.as_mut())
    {
        *at = at.checked_sub(by).unwrap_or(*at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn helper(instance: u64, version: &str) -> Value {
        json!({ "instance_id": instance, "version": version, "firmware": "9.00", "model": "CUH-7216B" })
    }

    /// Nothing answers from `host`, and goes on so for [`CONFIRM`].
    fn stays_silent(host: &str) -> Option<Silence> {
        assert!(
            after_status_failed(host, true).is_none(),
            "one check that nothing answered says nothing yet"
        );
        tests_age_silence(host, CONFIRM);
        after_status_failed(host, true)
    }

    #[test]
    fn a_ps4_that_answers_again_did_not_go_silent() {
        let host = "silence-moment.invalid";
        after_status_ok(host, &helper(1, "14.0.14"));
        after_send(host, SendFacts::default());
        assert!(after_status_failed(host, true).is_none());
        // The new helper was only starting.
        after_status_ok(host, &helper(2, "14.0.14"));
        assert!(after_status_failed(host, true).is_none());
        assert!(current(host).is_null());
        assert!(auto_send_refusal(host).is_none());
        // Something else on it answers in between: counted from the start again.
        after_send(host, SendFacts::default());
        assert!(after_status_failed(host, true).is_none());
        tests_age_silence(host, CONFIRM);
        assert!(after_status_failed(host, false).is_none());
        assert!(stays_silent(host).is_some());
    }

    #[test]
    fn a_ps4_that_goes_silent_after_a_send_is_recorded_and_held() {
        let host = "silence-a.invalid";
        after_status_ok(host, &helper(1, "0.0.16"));

        // A normal start: the new helper answers; the PS4 going away later is no event.
        after_send(
            host,
            SendFacts {
                bytes: 10,
                auto: false,
            },
        );
        assert!(after_status_failed(host, false).is_none(), "not silent");
        after_status_ok(host, &helper(2, "0.0.17"));
        assert!(after_status_failed(host, true).is_none());
        assert!(current(host).is_null());

        // The helper went, then nothing answers at all: the record.
        after_send(
            host,
            SendFacts {
                bytes: 10,
                auto: false,
            },
        );
        // The old helper (same instance) answering is not the new one starting.
        after_status_ok(host, &helper(2, "0.0.17"));
        let s = stays_silent(&format!("{host}:9130")).expect("the record");
        assert_eq!(s.helper_from.as_deref(), Some("0.0.17"));
        assert_eq!(s.firmware.as_deref(), Some("9.00"));
        assert_eq!(s.model.as_deref(), Some("CUH-7216B"));
        assert_eq!((s.sent_by, s.bytes_sent), ("by_hand", 10));
        // Once.
        assert!(after_status_failed(host, true).is_none());
        let v = current(host);
        assert_eq!(v["held"], true);
        assert_eq!(v["answered_since"], false);
        assert!(!v.to_string().contains("silence-a"), "{v}");
        assert!(auto_send_refusal(host).is_some());

        // Answering again does not lift the hold; a person's send does.
        after_status_ok(host, &helper(3, "0.0.17"));
        assert_eq!(current(host)["answered_since"], true);
        assert!(auto_send_refusal(host).is_some());
        after_send(
            host,
            SendFacts {
                bytes: 10,
                auto: false,
            },
        );
        assert!(auto_send_refusal(host).is_none());
        assert!(current(host).is_null());

        // Silence later than the watch: the PS4 simply went away.
        after_status_ok(host, &helper(4, "0.0.17"));
        after_send(
            host,
            SendFacts {
                bytes: 10,
                auto: true,
            },
        );
        tests_age_send(host, WATCH + Duration::from_secs(1));
        assert!(after_status_failed(host, true).is_none());
    }

    #[test]
    fn an_automatic_send_keeps_the_hold_and_says_so() {
        let host = "silence-b.invalid";
        after_send(
            host,
            SendFacts {
                bytes: 3,
                auto: true,
            },
        );
        let s = stays_silent(host).unwrap();
        assert_eq!(s.sent_by, "automatic");
        assert!(describe(&s).contains("automatically"));
        // Another automatic send does not lift it.
        after_send(
            host,
            SendFacts {
                bytes: 3,
                auto: true,
            },
        );
        assert!(auto_send_refusal(host).is_some());
    }
}
