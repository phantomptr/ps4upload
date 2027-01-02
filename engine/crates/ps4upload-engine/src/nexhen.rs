//! nexHEN (github.com/ItsJokerZz/nexHEN), the homebrew enabler for PS4 and PS5, as PS4Upload
//! works with it. What it offers the app, from its README and docs/configuration.md (v1.00):
//!
//! - its ELF loader on 9021 (PS4Upload's default port for sending the helper), a BIN loader on
//!   9090 as GoldHEN's, FTP on 2121, the kernel log on 3232 and, on PS4, its package installer on
//!   12800;
//! - `/data/nexHEN/`: `payloads/` and `payloads.ini` (the payloads it loads at startup: one file
//!   name per line, `?autoload` to start it at every boot), `plugins/` + `plugins.ini`, `pkgs/`,
//!   `cheats/` (the GoldHEN repository's cheat files, by the same names, in one folder; cheats.rs
//!   writes there too).
//!
//! Routes:
//! - `GET /api/ps4/nexhen?addr=` → `{"installed","running","autoload","helper_file","fan_target"}`: its folder
//!   is there; its installer answers on 12800 (told from anything else by its answer); the
//!   helper is listed with `?autoload` in payloads.ini; the helper's file is in its payloads.
//! - `POST /api/ps4/nexhen/autoload {addr, on}` → the same: on puts this engine's helper in
//!   `/data/nexHEN/payloads/ps4upload.elf` and lists it first in payloads.ini with `?autoload`, so
//!   nexHEN starts the helper at every boot; off takes the line out (the file stays, harmless).
//!   The other lines of payloads.ini stay as they are.
//!
//! Also: a payload send waits for nexHEN while it starts (ps4upload_core::nexhen), and remembers
//! which PS4s run it ([`before_send`], [`after_send`]); and its package installer is the last fallback for an install ([`install_instead`]), whose
//! progress reads like any other install's ([`install_status`]).
//!
//! Not tried on a PS4 yet when written; the autoload's effect shows only after a reboot.

use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::awake::Moment;
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const ROOT: &str = "/data/nexHEN";
pub const PAYLOADS: &str = "/data/nexHEN/payloads";
pub const PAYLOADS_INI: &str = "/data/nexHEN/payloads.ini";
/// The helper's name in nexHEN's payloads.
pub const HELPER_FILE: &str = "ps4upload.elf";
/// nexHEN's settings on the PS4.
pub const CONFIG_INI: &str = "/data/nexHEN/config.ini";
/// The PS4s nexHEN was seen running on (the data folder's file).
pub const SEEN_FILE: &str = "nexhen-seen.json";
/// An install nexHEN's installer took is `task` TASK_BASE + its queue entry's id: past any number
/// the PS4's own installer gives, and a whole number to every client.
pub const TASK_BASE: i64 = 1_000_000_000_000;
/// How long a queue entry may sit unchanged before it counts as stuck.
const STALL: Duration = Duration::from_secs(10 * 60);

/// The port nexHEN's installer answers on.
fn installer_port() -> u16 {
    #[cfg(test)]
    if let Some(p) = tests::INSTALLER.with(std::cell::Cell::get) {
        return p;
    }
    ps4upload_core::nexhen::INSTALLER_PORT
}

/// nexHEN's queue on `addr` when its installer answers there: it runs.
async fn queue(addr: &str) -> Option<Vec<Entry>> {
    let host = ps4upload_ava1::client::host_of(addr);
    let port = installer_port();
    let body = tokio::task::spawn_blocking(move || {
        ps4upload_core::nexhen::installer_state_on(&host, port)
    })
    .await
    .ok()
    .flatten()?;
    Some(entries(&body))
}

/// Whether nexHEN runs on `addr` now.
pub async fn running(addr: &str) -> bool {
    queue(addr).await.is_some()
}

// ── Which PS4s run it, for a payload send ──────────────────────────────────────────────────────

fn seen_file(st: &AppState) -> Option<std::path::PathBuf> {
    st.data_dir.as_deref().map(|d| d.join(SEEN_FILE))
}

fn saved_seen(file: &std::path::Path) -> std::collections::BTreeSet<String> {
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// Before a payload send: a PS4 nexHEN ran on in an earlier run of this engine is taken in.
pub fn before_send(st: &AppState, addr: &str) {
    let key = host_key(addr);
    if seen_file(st).is_some_and(|f| saved_seen(&f).contains(&key)) {
        ps4upload_core::nexhen::note_seen_from_record(&key);
    }
}

/// After one: what the send learned about nexHEN there is kept.
pub fn after_send(st: &AppState, addr: &str) {
    let key = host_key(addr);
    let Some(file) = seen_file(st) else { return };
    let mut all = saved_seen(&file);
    let changed = if ps4upload_core::nexhen::seen(&key) {
        all.insert(key)
    } else {
        all.remove(&key)
    };
    if changed {
        let _ = crate::settings_store::write_atomic(
            &file,
            &serde_json::to_vec(&all).unwrap_or_default(),
        );
    }
}

// ── The fan target it holds ────────────────────────────────────────────────────────────────────

/// The fan target in nexHEN's config.ini (`fan.target` in `[general]`, 50 to 95 °C); none when it
/// leaves the fan alone (0).
pub fn fan_target_of(ini: &str) -> Option<i64> {
    let mut general = false;
    let mut target = None;
    for line in ini.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.split(']').next()) {
            general = name.trim().eq_ignore_ascii_case("general");
        } else if general && !line.starts_with([';', '#']) {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "fan.target" {
                    target = v.split([';', '#']).next().unwrap_or("").trim().parse().ok();
                }
            }
        }
    }
    target.filter(|c| (50..=95).contains(c))
}

// ── Its package installer ──────────────────────────────────────────────────────────────────────

/// One package in its installer's queue (`GET /state` → `items[]`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub target: String,
    /// `waiting`, `uploading`, `installing`, `paused`, `done` or `error`.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub pct: f64,
    #[serde(default)]
    pub msg: String,
    #[serde(default)]
    pub size: u64,
}

fn entries(state: &[u8]) -> Vec<Entry> {
    #[derive(Deserialize)]
    struct State {
        #[serde(default)]
        items: Vec<Entry>,
    }
    serde_json::from_slice::<State>(state)
        .map(|s| s.items)
        .unwrap_or_default()
}

fn ended(e: &Entry) -> bool {
    matches!(e.state.as_str(), "done" | "error")
}

/// The entry an install just handed over became: one that was not there before (an old `done` entry
/// for the same package says nothing about it), or the one still going when nexHEN said the package
/// was queued already.
fn ours<'a>(before: &[Entry], now: &'a [Entry], target: &str, already: bool) -> Option<&'a Entry> {
    let mine = || now.iter().rev().filter(|e| e.target == target);
    mine()
        .find(|e| !before.iter().any(|b| b.id == e.id))
        .or_else(|| mine().find(|e| already && !ended(e)))
}

/// An install the PS4's own installer could not start, handed to nexHEN's when it runs there:
/// `target` is a .pkg on the PS4 or a link it can fetch. Its `task`; why nexHEN did not take it;
/// or none when nexHEN does not run there (the caller's own failure stands).
pub async fn install_instead(addr: &str, target: &str) -> Option<Result<i64, String>> {
    if !ps4upload_core::nexhen::install_target_ok(target) {
        return None;
    }
    let before = queue(addr).await?;
    ps4upload_core::clog!(
        Info,
        "install",
        "the PS4's installer could not be used: installing {target} through nexHEN's on {addr}"
    );
    let (host, t, port) = (
        ps4upload_ava1::client::host_of(addr),
        target.to_string(),
        installer_port(),
    );
    let sent = tokio::task::spawn_blocking(move || {
        ps4upload_core::nexhen::submit_install_on(&host, port, &t)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    let already = match sent {
        Ok(reply) => serde_json::from_slice::<serde_json::Value>(&reply)
            .ok()
            .is_some_and(|v| v["already_queued"] == json!(true)),
        Err(e) => return Some(Err(e)),
    };
    for _ in 0..10 {
        if let Some(now) = queue(addr).await {
            if let Some(e) = ours(&before, &now, target, already) {
                return Some(Ok(TASK_BASE + e.id));
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Some(Err(
        "nexHEN's installer took the package, but does not list it: look at the PS4".into(),
    ))
}

/// Whether `task` is an install nexHEN's installer has.
pub fn is_task(task: i64) -> bool {
    task > TASK_BASE
}

/// A queue entry as an install's status reads (`GET /api/ps4/install/status`): `via: "nexhen"`,
/// and `message` when it failed, was paused there or is stuck (`stuck`).
fn status_of(e: &Entry, stuck: bool) -> serde_json::Value {
    let length = if e.size > 1000 { e.size } else { 1000 };
    let done = (length as f64 * e.pct.clamp(0.0, 100.0) / 100.0) as u64;
    let (error, message) = match e.state.as_str() {
        "error" => (
            "nexhen_failed",
            match e.msg.trim() {
                "" => "nexHEN's installer reported an error".to_string(),
                m => format!("nexHEN's installer: {m}"),
            },
        ),
        "paused" => (
            "nexhen_paused",
            "nexHEN paused the install; it is left to nexHEN's installer".into(),
        ),
        "done" => ("0x00000000", String::new()),
        _ if stuck => (
            "nexhen_stuck",
            "nexHEN's installer has made no progress for 10 minutes; it is left to it".into(),
        ),
        _ => ("0x00000000", String::new()),
    };
    let mut v = json!({
        "ok": true,
        "via": "nexhen",
        "task": TASK_BASE + e.id,
        "transferred": if e.state == "done" { length } else { done.min(length - 1) },
        "length": length,
        "error": error,
        "rest_sec": 0,
        "preparing": 0,
        "local_copy": 0,
    });
    if !message.is_empty() {
        v["message"] = json!(message);
    }
    v
}

/// Whether the entry has not changed for [`STALL`] (each look is remembered).
/// The time this computer slept is not counted: the package may come from here.
fn is_stuck(addr: &str, e: &Entry, now: Moment) -> bool {
    type Marks = std::collections::HashMap<(String, i64), (String, Moment)>;
    static MARKS: std::sync::OnceLock<std::sync::Mutex<Marks>> = std::sync::OnceLock::new();
    let mut m = MARKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mark = format!("{} {:.1}", e.state, e.pct);
    let slot = m
        .entry((host_key(addr), e.id))
        .or_insert_with(|| (mark.clone(), now));
    if slot.0 != mark {
        *slot = (mark, now);
    }
    now.since(slot.1) >= STALL
}

/// How an install nexHEN's installer has stands; 404 `not_found` when it does not list it.
pub async fn install_status(addr: &str, task: i64) -> Result<serde_json::Value, Box<Response>> {
    let Some(q) = queue(addr).await else {
        return Err(Box::new(api_err(
            StatusCode::BAD_GATEWAY,
            "unreachable",
            "nexHEN's installer does not answer on the PS4",
        )));
    };
    match q.iter().find(|e| e.id == task - TASK_BASE) {
        Some(e) => Ok(status_of(e, is_stuck(addr, e, Moment::now()))),
        None => Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "nexHEN's installer does not list that install any more",
        ))),
    }
}

/// Cancels one.
pub async fn install_cancel(addr: &str, task: i64) -> Response {
    let (host, port) = (ps4upload_ava1::client::host_of(addr), installer_port());
    let done = tokio::task::spawn_blocking(move || {
        ps4upload_core::nexhen::cancel_on(&host, port, task - TASK_BASE)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match done {
        Ok(()) => Json(json!({"ok": true, "task": task, "unregistered": true})).into_response(),
        Err(e) => api_err(StatusCode::BAD_GATEWAY, "unreachable", e),
    }
}

/// Whether payloads.ini starts the helper at boot.
pub fn has_autoload(ini: &str) -> bool {
    ini.lines().any(|l| {
        let l = l.trim();
        l.eq_ignore_ascii_case(&format!("{HELPER_FILE}?autoload"))
    })
}

/// payloads.ini with the helper's line set: first and `?autoload` when `on`, gone when not. Every
/// other line (comments included) stays, in its order.
pub fn with_autoload(ini: &str, on: bool) -> String {
    let others: Vec<&str> = ini
        .lines()
        .filter(|l| {
            let name = l.trim().split('?').next().unwrap_or("").trim();
            !name.eq_ignore_ascii_case(HELPER_FILE)
        })
        .collect();
    let mut out = String::new();
    // Comments at the top stay at the top; the helper goes right after them.
    let lead = others
        .iter()
        .take_while(|l| {
            let t = l.trim_start();
            t.starts_with(';') || t.starts_with('#')
        })
        .count();
    for l in &others[..lead] {
        out.push_str(l);
        out.push('\n');
    }
    if on {
        out.push_str(HELPER_FILE);
        out.push_str("?autoload\n");
    }
    for l in &others[lead..] {
        out.push_str(l);
        out.push('\n');
    }
    out
}

async fn read_text(c: &ps4upload_ava1::Client, addr: &str, path: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut off = 0u64;
    loop {
        let r = c.fs_read(addr, path, off, 64 * 1024).await.ok()?;
        off += r.data.len() as u64;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() || out.len() > 256 * 1024 {
            return Some(String::from_utf8_lossy(&out).into_owned());
        }
    }
}

async fn state_of(
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<serde_json::Value, Box<Response>> {
    let installed = c.fs_stat(addr, ROOT).await.is_ok();
    if !installed {
        if let Err(e) = c.fs_stat(addr, "/data").await {
            return Err(Box::new(ava1_err(&e)));
        }
    }
    let running = running(addr).await;
    let ini = if installed {
        read_text(c, addr, PAYLOADS_INI).await.unwrap_or_default()
    } else {
        String::new()
    };
    let helper_file = installed
        && c.fs_stat(addr, &format!("{PAYLOADS}/{HELPER_FILE}"))
            .await
            .is_ok();
    // Held only while it runs.
    let fan_target = if running && installed {
        read_text(c, addr, CONFIG_INI)
            .await
            .and_then(|ini| fan_target_of(&ini))
    } else {
        None
    };
    Ok(json!({
        "fan_target": fan_target,
        "installed": installed,
        "running": running,
        "autoload": has_autoload(&ini) && helper_file,
        "helper_file": helper_file,
    }))
}

/// After a helper send: when nexHEN starts the helper at boot (the switch is on), its copy in
/// nexHEN's payloads is replaced by the helper just sent, so the next boot starts the same one
/// (a copy from another app version would otherwise come back after each boot). Waits for the new
/// helper to answer first; does nothing when the switch is off or nexHEN is not there.
pub fn refresh_autoload_copy(
    client: Option<std::sync::Arc<ps4upload_ava1::Client>>,
    addr: String,
    image: Vec<u8>,
) {
    let Some(c) = client else { return };
    tokio::spawn(async move {
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_secs(2)).await;
            // Nothing by itself on a PS4 that is falling asleep (falls_asleep.rs).
            if crate::falls_asleep::resting(&addr).await {
                return;
            }
            if c.fs_stat(&addr, "/data").await.is_ok() {
                break;
            }
        }
        let file = format!("{PAYLOADS}/{HELPER_FILE}");
        if c.fs_stat(&addr, &file).await.is_err() {
            return;
        }
        let ini = read_text(&c, &addr, PAYLOADS_INI).await.unwrap_or_default();
        if !has_autoload(&ini) || crate::falls_asleep::resting(&addr).await {
            return;
        }
        match c.fs_write(&addr, &file, &image, false).await {
            Ok(()) => ps4upload_core::clog!(
                Info,
                "payload",
                "nexHEN's copy of the helper on {addr} updated to the one just sent"
            ),
            Err(e) => ps4upload_core::clog!(
                Warn,
                "payload",
                "nexHEN's copy of the helper on {addr} not updated: {e}"
            ),
        }
    });
}

/// For removing PS4Upload from a PS4: the helper's line out of payloads.ini and its copy out of
/// nexHEN's payloads. `None` when nexHEN has neither; else what was removed.
pub async fn forget_helper(
    c: &ps4upload_ava1::Client,
    addr: &str,
) -> Result<Option<Vec<String>>, String> {
    if c.fs_stat(addr, ROOT).await.is_err() {
        return Ok(None);
    }
    let mut removed = Vec::new();
    if let Some(ini) = read_text(c, addr, PAYLOADS_INI).await {
        let next = with_autoload(&ini, false);
        if next != ini {
            c.fs_write(addr, PAYLOADS_INI, next.as_bytes(), false)
                .await
                .map_err(|e| e.to_string())?;
            removed.push(format!("{PAYLOADS_INI} (the helper's line)"));
        }
    }
    let file = format!("{PAYLOADS}/{HELPER_FILE}");
    if c.fs_stat(addr, &file).await.is_ok() {
        crate::remove_helper::delete(c, addr, &file).await?;
        removed.push(file);
    }
    Ok((!removed.is_empty()).then_some(removed))
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/nexhen?addr=`
pub async fn status(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match state_of(&c, &addr).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct AutoloadBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    on: Option<bool>,
}

/// `POST /api/ps4/nexhen/autoload`
pub async fn autoload(State(st): State<AppState>, Json(b): Json<AutoloadBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(on) = b.on else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "on is true or false",
        );
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    if c.fs_stat(&addr, ROOT).await.is_err() {
        return api_err(
            StatusCode::NOT_FOUND,
            "no_nexhen",
            "nexHEN's folder (/data/nexHEN) is not on this PS4: load nexHEN once first",
        );
    }
    if on {
        let Some(elf) = crate::bundled_helper() else {
            return api_err(
                StatusCode::SERVICE_UNAVAILABLE,
                "no_helper",
                "this engine has no helper built in to put there",
            );
        };
        let _ = c.fs_mkdir(&addr, PAYLOADS).await;
        if let Err(e) = c
            .fs_write(&addr, &format!("{PAYLOADS}/{HELPER_FILE}"), elf, false)
            .await
        {
            return ava1_err(&e);
        }
    }
    let ini = read_text(&c, &addr, PAYLOADS_INI).await.unwrap_or_default();
    let next = with_autoload(&ini, on);
    if next != ini {
        if let Err(e) = c
            .fs_write(&addr, PAYLOADS_INI, next.as_bytes(), false)
            .await
        {
            return ava1_err(&e);
        }
    }
    ps4upload_core::clog!(
        Info,
        "payload",
        "nexHEN autoload of the helper on {addr}: {on}"
    );
    match state_of(&c, &addr).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The fake installer's port, for the test on this thread.
        pub(super) static INSTALLER: std::cell::Cell<Option<u16>> =
            const { std::cell::Cell::new(None) };
    }

    fn entry(id: i64, target: &str, state: &str, pct: f64) -> Entry {
        Entry {
            id,
            target: target.into(),
            state: state.into(),
            pct,
            msg: String::new(),
            size: 0,
        }
    }

    #[test]
    fn the_fan_target_is_read_from_its_section() {
        let ini = "[overlay]\nfan = true\nfan.target = 90\n[general]\r\n; note\r\nfan.target        = 72 ; C\r\nfan.stock = 79\n";
        assert_eq!(fan_target_of(ini), Some(72));
        assert_eq!(fan_target_of("[general]\nfan.target = 0\n"), None);
        assert_eq!(fan_target_of("[general]\n;fan.target = 70\n"), None);
        assert_eq!(fan_target_of("[general]\nfan.target = off\n"), None);
        assert_eq!(fan_target_of(""), None);
    }

    #[test]
    fn an_old_entry_for_the_same_package_is_not_this_install() {
        let before = [entry(3, "/data/a.pkg", "done", 100.0)];
        let mut now = before.to_vec();
        assert_eq!(ours(&before, &now, "/data/a.pkg", false), None);
        now.push(entry(4, "/data/b.pkg", "waiting", 0.0));
        now.push(entry(5, "/data/a.pkg", "waiting", 0.0));
        assert_eq!(ours(&before, &now, "/data/a.pkg", false).unwrap().id, 5);
        // Already queued: the one still going, never the ended one.
        let before = now.clone();
        assert_eq!(ours(&before, &now, "/data/a.pkg", true).unwrap().id, 5);
        now[2].state = "done".into();
        assert_eq!(ours(&before, &now, "/data/a.pkg", true), None);
    }

    #[test]
    fn an_entry_reads_like_any_install() {
        let s = status_of(&entry(5, "x", "installing", 42.5), false);
        assert_eq!(s["task"], json!(TASK_BASE + 5));
        assert_eq!(
            (s["transferred"].as_u64(), s["length"].as_u64()),
            (Some(425), Some(1000))
        );
        assert_eq!(crate::messages::install_end(&s), None);
        // 100% is not the end: it still installs.
        let s = status_of(&entry(5, "x", "installing", 100.0), false);
        assert_eq!(crate::messages::install_end(&s), None);
        let s = status_of(&entry(5, "x", "done", 100.0), false);
        assert_eq!(crate::messages::install_end(&s), Some(None));
        for (e, stuck, code) in [
            (entry(5, "x", "error", 3.0), false, "nexhen_failed"),
            (entry(5, "x", "paused", 3.0), false, "nexhen_paused"),
            (entry(5, "x", "waiting", 3.0), true, "nexhen_stuck"),
        ] {
            let s = status_of(&e, stuck);
            assert_eq!(crate::messages::install_end(&s), Some(Some(code.into())));
            assert!(s["message"].as_str().is_some_and(|m| m.contains("nexHEN")));
        }
    }

    #[test]
    fn an_entry_is_stuck_after_ten_minutes_without_a_change() {
        let stuck = |pct| {
            let e = entry(1, "x", "installing", pct);
            is_stuck("stuck.test", &e, Moment::now())
        };
        assert!(!stuck(10.0));
        // The computer slept for an hour, then the PS4 had nine minutes to go on.
        crate::awake::sleep(STALL * 6);
        assert!(!stuck(10.0));
        crate::awake::pass(STALL - Duration::from_secs(60));
        assert!(!stuck(10.0));
        crate::awake::pass(Duration::from_secs(60));
        assert!(stuck(10.0));
        assert!(!stuck(10.1));
    }

    /// nexHEN's installer, as much as an install needs: queues what it is handed, done at the
    /// third look.
    async fn fake_installer() -> u16 {
        use axum::extract::State as S;
        use axum::routing::{get, post};
        type Q = std::sync::Arc<std::sync::Mutex<(Vec<(i64, String)>, u32)>>;
        let q: Q = Default::default();
        q.lock().unwrap().0.push((1, "/data/pkg/a.pkg".into()));
        let app = axum::Router::new()
            .route(
                "/state",
                get(|S(q): S<Q>| async move {
                    let mut q = q.lock().unwrap();
                    q.1 += 1;
                    let looks = q.1;
                    let items: Vec<String> = q
                        .0
                        .iter()
                        .map(|(id, t)| {
                            let state = if *id == 1 || looks > 3 {
                                "done"
                            } else {
                                "installing"
                            };
                            format!(r#"{{"id":{id},"target":"{t}","state":"{state}","pct":50.0}}"#)
                        })
                        .collect();
                    (
                        [("content-type", "application/json")],
                        format!(r#"{{"deleteAfter":false,"items":[{}]}}"#, items.join(",")),
                    )
                }),
            )
            .route(
                "/api/install",
                post(|S(q): S<Q>, Json(b): Json<serde_json::Value>| async move {
                    let mut q = q.lock().unwrap();
                    let id = q.0.len() as i64 + 1;
                    q.0.push((id, b["target"].as_str().unwrap().into()));
                    Json(json!({"status": "success", "message": "Queued", "already_queued": false}))
                }),
            )
            .with_state(q);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        port
    }

    #[tokio::test]
    async fn an_install_goes_through_it_to_its_end() {
        let port = fake_installer().await;
        INSTALLER.with(|p| p.set(Some(port)));
        let task = install_instead("127.0.0.1", "/data/pkg/a.pkg")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task, TASK_BASE + 2, "the new entry, not the old done one");
        assert!(is_task(task) && !is_task(i64::from(i32::MAX)));
        let mid = install_status("127.0.0.1", task).await.unwrap();
        assert_eq!(crate::messages::install_end(&mid), None, "{mid}");
        let end = install_status("127.0.0.1", task).await.unwrap();
        assert_eq!(crate::messages::install_end(&end), Some(None), "{end}");
        let gone = install_status("127.0.0.1", TASK_BASE + 9)
            .await
            .unwrap_err();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        // Not something it can install: our own failure stands.
        assert!(install_instead("127.0.0.1", "C:/a.pkg").await.is_none());
    }

    #[tokio::test]
    async fn without_nexhen_nothing_is_handed_over() {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        INSTALLER.with(|p| p.set(Some(closed)));
        assert!(install_instead("127.0.0.1", "/data/pkg/a.pkg")
            .await
            .is_none());
        assert!(!running("127.0.0.1").await);
    }

    #[test]
    fn the_helper_goes_first_after_the_comments_and_nothing_else_moves() {
        let ini = "; Load at Startup order\nftpsrv-custom.elf?autoload\nmanual-only.elf\n";
        let on = with_autoload(ini, true);
        assert_eq!(
            on,
            "; Load at Startup order\nps4upload.elf?autoload\nftpsrv-custom.elf?autoload\nmanual-only.elf\n"
        );
        assert!(has_autoload(&on));
        // On again: the same, once.
        assert_eq!(with_autoload(&on, true), on);
        let off = with_autoload(&on, false);
        assert_eq!(off, ini);
        assert!(!has_autoload(&off));
        // An old manual line for the helper is replaced, not doubled.
        assert_eq!(
            with_autoload("ps4upload.elf\n", true),
            "ps4upload.elf?autoload\n"
        );
        assert_eq!(with_autoload("", true), "ps4upload.elf?autoload\n");
    }
}
