//! This engine as one of the devices that use a PS4 (the helper's payload/src/mesh.c).
//!
//! * `GET  /api/mesh/me`                      -> `{id,name,kind,os,app,docker_volume}`
//! * `POST /api/mesh/me`        `{name}`      -> the same (renames this device everywhere)
//! * `GET  /api/mesh/state?addr=&since=&ev=&client=` -> the PS4's picture, or `{"same":true}`
//! * `POST /api/mesh/activity`  `{addr,client,items}` -> what one window of this app is doing
//! * `POST /api/mesh/lock`      `{addr,op,name,ttl?,force?,label?,owner?}`
//! * `POST /api/mesh/device`    `{addr,op,id,name?}`
//! * `POST /api/mesh/settings`  `{addr,require_approval?,prune_days?}`
//! * `POST /api/mesh/announce`  `{addr,kind,text?}`
//!
//! Each answer carries `supported`: false when the helper is from before the list of devices, and
//! the app then behaves as before. The engine says hello to a PS4 on each new session, before its
//! first call and again every few minutes, and whenever the helper says it has not met us.
//!
//! Presence: every window of this app (the desktop window, each browser on a server) posts what
//! it is doing; the engine sends the PS4 the union, with its own uploads and installs, and drops
//! a window that stopped posting.
//!
//! The engine itself holds the lock [`INSTALL_LOCK`] while an install it started runs, so two
//! devices do not install at once ([`install_turn`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::client::{classify, host_of, CALL_TIMEOUT, UNSUPPORTED};
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

/// Say hello again after this long, so the PS4's "last seen" and our name stay current.
const HELLO_EVERY: Duration = Duration::from_secs(300);
/// A window that has not posted or polled for this long is gone. Above a minute: a browser
/// throttles a hidden tab's timers to about once a minute.
const CLIENT_GONE: Duration = Duration::from_secs(75);
/// How often the engine looks at what the PS4s should show, with or without a window.
const PRESENCE_TICK: Duration = Duration::from_secs(10);
/// After a PS4 did not take the update, leave it this long.
const PRESENCE_RETRY: Duration = Duration::from_secs(60);
/// The PS4 keeps 1.5 KiB of presence per device.
const PRESENCE_MAX: usize = 1400;
/// How long the check before a helper send waits for the PS4's list.
const OTHERS_WAIT: Duration = Duration::from_secs(3);
/// A restart is announced once in this long.
const RESTART_SAID: Duration = Duration::from_secs(30);
/// The most the helper keeps of a device's name, in bytes.
const NAME_BYTES: usize = 63;
/// And of a lock's label and an event's text: it takes no longer one at all.
const LABEL_BYTES: usize = 119;
const TEXT_BYTES: usize = 159;

/// The activity of a device that plays Remote Play on the PS4 (the client's `RP_ACTIVITY`).
pub(crate) const REMOTE_PLAY: &str = "Remote Play";

#[derive(Default)]
struct ConsoleState {
    hello_at: Option<Instant>,
    /// It lists this device by a name from before a rename.
    old_name: bool,
    /// Per window: when it last spoke, and its items.
    clients: HashMap<String, (Instant, Vec<Value>)>,
    /// What the PS4 last accepted from us.
    pushed: Option<Value>,
}

fn consoles() -> std::sync::MutexGuard<'static, HashMap<String, ConsoleState>> {
    static C: OnceLock<Mutex<HashMap<String, ConsoleState>>> = OnceLock::new();
    C.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn key(addr: &str) -> String {
    host_of(addr).to_ascii_lowercase()
}

// ---- who we are ----

pub(crate) fn kind() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if crate::room_env::in_container() {
        "docker"
    } else {
        "desktop"
    }
}

fn os_label() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        "android" => "Android",
        "ios" => "iOS",
        other => other,
    }
}

fn me_path(data_dir: Option<&Path>) -> Option<PathBuf> {
    Some(data_dir?.join("mesh-me.json"))
}

fn saved_name(data_dir: Option<&Path>) -> Option<String> {
    let text = std::fs::read(me_path(data_dir)?).ok()?;
    let v: Value = serde_json::from_slice(&text).ok()?;
    let n = v["name"].as_str()?.trim().to_string();
    (!n.is_empty()).then_some(n)
}

fn default_name() -> String {
    match kind() {
        "android" => "Android device".into(),
        "ios" => "iPhone or iPad".into(),
        // A container's host name is its id.
        "docker" => "Docker".into(),
        _ => crate::room_env::device_name(),
    }
}

/// A device name as the helper keeps it: a control character is a space, at most [`NAME_BYTES`]
/// bytes, cut on a character.
fn clean_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c < ' ' || c == '\u{7f}' { ' ' } else { c })
        .collect();
    cut(&s, NAME_BYTES).to_string()
}

/// At most `max` bytes of `s`, cut on a character.
fn cut(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A lock's label as the helper takes it.
pub(crate) fn lock_label(s: &str) -> &str {
    cut(s, LABEL_BYTES)
}

fn name(data_dir: Option<&Path>) -> String {
    clean_name(&saved_name(data_dir).unwrap_or_else(default_name))
}

/// This device's name, as the PS4s list it (the one set in the app, else the computer's own).
pub(crate) fn device_name() -> String {
    name(ps4upload_core::state_dir::state_dir().as_deref())
}

/// The `mesh.hello` body: who this engine is and, when the PS4 can reach its HTTP port
/// (`play_port`, 0: it cannot), where PS4Upload Play finds it.
pub(crate) fn hello_body(data_dir: Option<&Path>, play_port: u16) -> Value {
    let mut v = json!({
        "name": name(data_dir),
        "kind": kind(),
        "os": os_label(),
        "app": env!("CARGO_PKG_VERSION"),
    });
    if play_port != 0 {
        let base = crate::room_env::base_path();
        v["play"] = json!({
            "port": play_port,
            "join_ws": format!("{base}/api/join/ws"),
            "app_ws": format!("{base}/api/play/app"),
        });
    }
    v
}

fn me_json(st: &AppState) -> Value {
    json!({
        "id": st.client.as_ref().map(|c| ava1::hex::encode(&c.public_key())),
        "name": name(st.data_dir.as_deref()),
        "kind": kind(),
        "os": os_label(),
        "app": env!("CARGO_PKG_VERSION"),
        "docker_volume": null,
    })
}

/// `GET /api/mesh/me` — this device as the PS4s list it.
pub async fn me_get(State(st): State<AppState>) -> Response {
    Json(me_json(&st)).into_response()
}

#[derive(Deserialize)]
pub struct MeSet {
    /// Empty: the computer's own name again.
    name: String,
}

/// `POST /api/mesh/me {name}` — renames this device on every PS4.
pub async fn me_set(State(st): State<AppState>, Json(req): Json<MeSet>) -> Response {
    let Some(path) = me_path(st.data_dir.as_deref()) else {
        return no_client();
    };
    let n = clean_name(req.name.trim());
    let r = if n.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        let bytes = json!({ "name": n }).to_string();
        crate::settings_store::write_atomic(&path, bytes.as_bytes())
    };
    if let Err(e) = r {
        return crate::json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the name could not be kept: {e}"),
        );
    }
    // Every PS4 hears the new name: [`refresh`] says it, or our next call. A hello on its way still
    // says the old one: it must not count as this one ([`said`]).
    NAMED.fetch_add(1, Ordering::SeqCst);
    for c in consoles().values_mut() {
        c.old_name |= c.hello_at.take().is_some();
    }
    Json(me_json(&st)).into_response()
}

// ---- calls ----

/// Why a call failed.
pub(crate) enum Fail {
    Ava1(ava1::Ava1Error),
    /// The helper said no, in a word.
    Said(String),
}

impl Fail {
    fn answer(&self) -> Response {
        match self {
            Fail::Ava1(e) => ava1_err(e),
            Fail::Said(t) => api_err(
                StatusCode::CONFLICT,
                t,
                match t.as_str() {
                    "not_found" => "this device is not on the PS4's list any more".to_string(),
                    other => format!("the PS4 said no: {other}"),
                },
            ),
        }
    }
}

/// One text call. `Ok(None)`: the helper does not have it.
async fn text(
    c: &Client,
    addr: &str,
    method: u16,
    body: &Value,
    wait: Duration,
) -> Result<Option<Value>, Fail> {
    let b = match c
        .call(addr, method, body.to_string().as_bytes(), wait)
        .await
    {
        Ok(b) => b,
        Err(e) if classify(&e).reason == UNSUPPORTED => return Ok(None),
        Err(e) => return Err(Fail::Ava1(e)),
    };
    let v: Value =
        serde_json::from_slice(&b).map_err(|_| Fail::Said("unreadable_answer".into()))?;
    if v["ok"] == false {
        return Err(Fail::Said(
            v["err"].as_str().unwrap_or("refused").to_string(),
        ));
    }
    Ok(Some(v))
}

/// How often this device got a new name.
static NAMED: AtomicU64 = AtomicU64::new(0);

/// The PS4 heard our hello, made when we had been named `named` times. Renamed since: it knows the
/// old name, so hello is said again. Called with the PS4s locked, as the rename clears them.
fn said(s: &mut ConsoleState, named: u64) {
    let now = NAMED.load(Ordering::SeqCst) == named;
    s.hello_at = now.then(Instant::now);
    s.old_name = !now;
    // A restarted helper forgot our presence: send it again.
    s.pushed = None;
}

async fn hello(c: &Client, data_dir: Option<&Path>, addr: &str) -> Result<(), Fail> {
    let named = NAMED.load(Ordering::SeqCst);
    let body = hello_body(data_dir, crate::play_app::listen_port());
    text(c, addr, gen::METHOD_MESH_HELLO, &body, CALL_TIMEOUT).await?;
    let mut map = consoles();
    said(map.entry(key(addr)).or_default(), named);
    Ok(())
}

/// Hello if due, then the call; a helper that has not met us gets a hello and the call again.
pub(crate) async fn call(
    st: &AppState,
    addr: &str,
    method: u16,
    body: Value,
) -> Result<Option<Value>, Fail> {
    let Some(c) = &st.client else {
        return Err(Fail::Said("no_identity".into()));
    };
    let dir = st.data_dir.as_deref();
    let due = consoles()
        .get(&key(addr))
        .and_then(|c| c.hello_at)
        .is_none_or(|t| t.elapsed() >= HELLO_EVERY);
    if due {
        hello(c, dir, addr).await?;
    }
    match text(c, addr, method, &body, CALL_TIMEOUT).await {
        Err(Fail::Said(t)) if t == "say_hello_first" => {
            hello(c, dir, addr).await?;
            text(c, addr, method, &body, CALL_TIMEOUT).await
        }
        r => r,
    }
}

fn with_supported(v: Option<Value>) -> Value {
    match v {
        Some(mut v) => {
            v["supported"] = json!(true);
            v
        }
        None => json!({ "supported": false }),
    }
}

fn answer(r: Result<Option<Value>, Fail>) -> Response {
    match r {
        Ok(v) => Json(with_supported(v)).into_response(),
        Err(e) => e.answer(),
    }
}

// ---- presence ----

/// The last part of a path, as a title.
fn base_name(p: &str) -> String {
    p.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect()
}

/// Percent to the nearest ten: every other step would be a call to the PS4 in the middle of the
/// transfer it describes.
fn rough_pct(done: u64, total: u64) -> Option<u64> {
    (total > 0).then(|| (done.saturating_mul(10) / total).min(10) * 10)
}

/// The uploads, copies and installs this engine runs on `addr`.
fn own_items(st: &AppState, addr: &str) -> Vec<Value> {
    let host = key(addr);
    let mut out: Vec<Value> = st
        .transfers
        .list()
        .iter()
        .filter(|t| {
            t.state == crate::transfers::State::Running
                && (key(&t.addr) == host || t.from_addr.as_deref().is_some_and(|a| key(a) == host))
        })
        .map(|t| {
            json!({
                "kind": if t.from_addr.is_some() { "Copy" } else { "Upload" },
                "title": base_name(&t.src),
                "pct": rough_pct(t.bytes_done, t.bytes_total),
            })
        })
        .collect();
    out.extend(
        crate::install_runs::running_sources(&host)
            .iter()
            .map(|src| json!({ "kind": "Install", "title": base_name(src) })),
    );
    // With no window open to say so (schedules.rs runs them): another device's automation must not
    // put the PS4 in rest mode under them.
    if st.saves_auto.running_for(addr) || crate::console_backup::running_on(addr) {
        out.push(json!({ "kind": "save_backup" }));
    }
    if st
        .rp
        .get(addr)
        .is_some_and(|s| s.shared.phase() != crate::rp_ws::Phase::Idle)
    {
        out.push(json!({ "kind": REMOTE_PLAY }));
    }
    out
}

/// What the PS4 should show, if it differs from what it has: every live window's items, and this
/// engine's own that no window speaks of (the same kind and title).
fn presence_due(own: Vec<Value>, addr: &str, now: Instant) -> Option<Value> {
    let mut map = consoles();
    let c = map.entry(key(addr)).or_default();
    c.clients
        .retain(|_, (t, _)| now.saturating_duration_since(*t) < CLIENT_GONE);
    let mut items: Vec<Value> = c.clients.values().flat_map(|(_, i)| i.clone()).collect();
    let same = |a: &Value, b: &Value| {
        let word = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_ascii_lowercase();
        word(a, "kind") == word(b, "kind") && word(a, "title") == word(b, "title")
    };
    for o in own {
        if !items.iter().any(|i| same(i, &o)) {
            items.push(o);
        }
    }
    if kind() == "docker" && !c.clients.is_empty() {
        items.push(json!({ "kind": "browsers", "count": c.clients.len() }));
    }
    while !items.is_empty() && Value::Array(items.clone()).to_string().len() > PRESENCE_MAX {
        items.pop();
    }
    let v = Value::Array(items);
    (c.pushed.as_ref() != Some(&v)).then_some(v)
}

async fn push_presence(st: &AppState, addr: &str) -> Result<(), Fail> {
    if let Some(items) = presence_due(own_items(st, addr), addr, Instant::now()) {
        call(
            st,
            addr,
            gen::METHOD_MESH_ACTIVITY,
            json!({ "items": items }),
        )
        .await?;
        consoles().entry(key(addr)).or_default().pushed = Some(items);
    }
    Ok(())
}

/// Brings one PS4 up to date: our name when that changed, and what it shows of us. A PS4 that is
/// not connected is not called for a new name: every new session says hello by itself.
async fn refresh(st: &AppState, addr: &str) -> Result<(), Fail> {
    if consoles().get(addr).is_some_and(|c| c.old_name) {
        let Some(c) = &st.client else { return Ok(()) };
        if !c.is_connected(addr).await {
            return Ok(());
        }
        hello(c, st.data_dir.as_deref(), addr).await?;
    }
    push_presence(st, addr).await
}

/// The engine's own part, once it serves: a hello on every new session, and what each PS4 shows
/// of this engine kept current. Nothing is sent unless it changed.
pub(crate) fn spawn(st: AppState) {
    if let Some(c) = &st.client {
        let weak = Arc::downgrade(c);
        let dir = st.data_dir.clone();
        c.on_session(move |host| {
            let (weak, dir, host) = (weak.clone(), dir.clone(), host.to_string());
            tokio::spawn(async move {
                if let Some(c) = weak.upgrade() {
                    // Best effort: an old helper or a dropped session is tried again later.
                    let _ = hello(&c, dir.as_deref(), &host).await;
                    crate::tailnet_api::list_me_at_home(&c, &host).await;
                }
            });
        });
    }
    tokio::spawn(async move {
        let mut wait_until: HashMap<String, Instant> = HashMap::new();
        loop {
            tokio::time::sleep(PRESENCE_TICK).await;
            let greeted: Vec<String> = consoles()
                .iter()
                .filter(|(_, c)| c.hello_at.is_some() || c.old_name)
                .map(|(a, _)| a.clone())
                .collect();
            for addr in greeted {
                let now = Instant::now();
                if wait_until.get(&addr).is_some_and(|t| now < *t) {
                    continue;
                }
                if refresh(&st, &addr).await.is_ok() {
                    wait_until.remove(&addr);
                } else {
                    wait_until.insert(addr, now + PRESENCE_RETRY);
                }
            }
        }
    });
}

/// The other devices with work on `addr` now, as the PS4 lists them: `{id, name, kind, items}`.
/// Empty when none, and when the helper cannot say.
pub(crate) async fn others_busy(st: &AppState, addr: &str) -> Vec<Value> {
    let Some(c) = &st.client else {
        return Vec::new();
    };
    let all = json!({});
    match tokio::time::timeout(
        OTHERS_WAIT,
        text(c, addr, gen::METHOD_MESH_STATE, &all, OTHERS_WAIT),
    )
    .await
    {
        Ok(Ok(Some(v))) => busy_in(&v),
        _ => Vec::new(),
    }
}

/// [`others_busy`] for a caller that must know: why it can't be told, when it can't. With the device
/// that holds the install lock too: it takes that at once, and shows its install only later, or not
/// at all (a long list of its work is cut).
pub(crate) async fn others_on(st: &AppState, addr: &str) -> Result<Vec<Value>, String> {
    let c = st.client.as_ref().ok_or("the engine has no key")?;
    let all = json!({});
    match text(c, addr, gen::METHOD_MESH_STATE, &all, OTHERS_WAIT).await {
        Ok(Some(v)) => {
            let mut busy = busy_in(&v);
            let holds = installer_in(&v);
            busy.extend(holds.filter(|h| !busy.iter().any(|b| b["id"] == h["id"])));
            Ok(busy)
        }
        Ok(None) => Err("this helper does not say which devices use the PS4".into()),
        Err(Fail::Ava1(e)) => Err(classify(&e).message),
        Err(Fail::Said(why)) => Err(why),
    }
}

/// What this engine's own open windows say they do on `addr` now.
pub(crate) fn windows_on(addr: &str) -> Vec<Value> {
    let now = Instant::now();
    consoles().get(&key(addr)).map_or_else(Vec::new, |c| {
        c.clients
            .values()
            .filter(|(t, _)| now.saturating_duration_since(*t) < CLIENT_GONE)
            .flat_map(|(_, items)| items.clone())
            .collect()
    })
}

/// The other device that holds the install lock, as [`busy_in`] lists one.
fn installer_in(state: &Value) -> Option<Value> {
    let lock = state["locks"]
        .as_array()?
        .iter()
        .find(|l| l["name"] == INSTALL_LOCK && l["by"] != state["you"])?;
    let items = json!([{ "kind": "Install", "title": lock["label"] }]);
    Some(json!({ "id": lock["by"], "name": lock["by_name"], "items": items }))
}

fn busy_in(state: &Value) -> Vec<Value> {
    let none = Vec::new();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    state["devices"]
        .as_array()
        .unwrap_or(&none)
        .iter()
        .filter(|d| d["online"] == true && d["id"] != state["you"])
        .filter_map(|d| {
            let items: Vec<Value> = list(&d["activity"])
                .into_iter()
                .filter(|i| i["kind"].as_str().is_some_and(|k| k != "browsers"))
                .collect();
            let name = ["nick", "name"]
                .iter()
                .find_map(|k| d[*k].as_str().filter(|n| !n.is_empty()))
                .unwrap_or("");
            (!items.is_empty())
                .then(|| json!({ "id": d["id"], "name": name, "kind": d["kind"], "items": items }))
        })
        .collect()
}

/// When this device last said it restarts the helper, per PS4: the app may say so itself right
/// before it asks the engine to send, and the others need to hear it once.
fn restarts() -> std::sync::MutexGuard<'static, HashMap<String, Instant>> {
    static R: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    R.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// True once in [`RESTART_SAID`] for each PS4.
fn say_restart(addr: &str) -> bool {
    let now = Instant::now();
    let mut said = restarts();
    if said
        .get(&key(addr))
        .is_some_and(|t| now.saturating_duration_since(*t) < RESTART_SAID)
    {
        return false;
    }
    said.insert(key(addr), now);
    true
}

/// Tells every device on `addr` that this one is about to restart the helper (best effort).
pub(crate) async fn announce_restart(st: &AppState, addr: &str, version: Option<&str>) {
    let Some(c) = &st.client else { return };
    if !say_restart(addr) {
        return;
    }
    let text_ = version.map_or_else(
        || "sending the helper".to_string(),
        |v| format!("sending helper v{v}"),
    );
    let body = json!({ "kind": "restart", "text": text_ });
    let _ = tokio::time::timeout(
        OTHERS_WAIT,
        text(c, addr, gen::METHOD_MESH_ANNOUNCE, &body, OTHERS_WAIT),
    )
    .await;
}

// ---- one install at a time ----

/// The lock an install holds. `POST /api/mesh/lock` with this name sees it too.
pub(crate) const INSTALL_LOCK: &str = "install";
/// The reason token of the 409 while another device installs there.
pub(crate) const INSTALL_IN_USE: &str = "install_in_use";
const LOCK_TTL_S: u64 = 90;
const LOCK_RENEW: Duration = Duration::from_secs(30);
/// The lock's owner: this engine, whatever window asked.
const LOCK_OWNER: &str = "engine";

/// The install lock on one PS4, held (and renewed) until dropped.
pub(crate) struct InstallLock {
    client: Arc<Client>,
    addr: String,
    renew: tokio::task::JoinHandle<()>,
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        self.renew.abort();
        let (c, addr) = (self.client.clone(), self.addr.clone());
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                // The next install here has the lock already.
                if install_locks()
                    .get(&key(&addr))
                    .is_some_and(|l| l.strong_count() > 0)
                {
                    return;
                }
                let body = json!({ "op": "release", "name": INSTALL_LOCK, "owner": LOCK_OWNER });
                let _ = text(&c, &addr, gen::METHOD_MESH_LOCK, &body, CALL_TIMEOUT).await;
            });
        }
    }
}

fn install_locks() -> std::sync::MutexGuard<'static, HashMap<String, Weak<InstallLock>>> {
    static L: OnceLock<Mutex<HashMap<String, Weak<InstallLock>>>> = OnceLock::new();
    L.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn install_label(src: &str) -> String {
    let l: String = format!("Installing {}", base_name(src))
        .chars()
        .take(60)
        .collect();
    cut(&l, LABEL_BYTES).to_string()
}

/// This engine's turn to install on `addr`: the lock to hold while it runs (`None` when the
/// helper has no locks or cannot be asked: the install goes on as it did before them). While
/// another device installs there, the 409 to answer. `force` takes the turn over.
pub(crate) async fn install_turn(
    st: &AppState,
    addr: &str,
    label: &str,
    force: bool,
) -> Result<Option<Arc<InstallLock>>, Box<Response>> {
    let Some(c) = st.client.clone() else {
        return Ok(None);
    };
    if let Some(held) = install_locks().get(&key(addr)).and_then(Weak::upgrade) {
        return Ok(Some(held)); // this engine's other install there
    }
    let label = install_label(label);
    let body = |force: bool| {
        json!({ "op": "take", "name": INSTALL_LOCK, "ttl": LOCK_TTL_S, "force": force,
                "label": label, "owner": LOCK_OWNER })
    };
    let got = match call(st, addr, gen::METHOD_MESH_LOCK, body(force)).await {
        Ok(Some(v)) => v,
        Ok(None) | Err(_) => return Ok(None),
    };
    if got["got"] != true {
        if got["same_device"] == true {
            return Ok(None); // a window of this engine holds it
        }
        let who = got["by_name"].as_str().unwrap_or("Another device");
        return Err(Box::new(
            (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": format!(
                        "{who} is installing on this PS4: wait for it to end (or install with force)"
                    ),
                    "reason": INSTALL_IN_USE,
                    "code": INSTALL_IN_USE,
                    "by": got["by"],
                    "by_name": who,
                    "label": got["label"],
                    "until": got["until"],
                })),
            )
                .into_response(),
        ));
    }
    let renew = {
        let (c, addr, body) = (c.clone(), addr.to_string(), body(false));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(LOCK_RENEW).await;
                let _ = text(&c, &addr, gen::METHOD_MESH_LOCK, &body, CALL_TIMEOUT).await;
            }
        })
    };
    let lock = Arc::new(InstallLock {
        client: c,
        addr: addr.to_string(),
        renew,
    });
    let mut all = install_locks();
    // Another install here took it meanwhile: both hold the one lock, let go once after the last.
    // (This one's own ends unsent: the PS4 has one lock for this engine.)
    if let Some(held) = all.get(&key(addr)).and_then(Weak::upgrade) {
        return Ok(Some(held));
    }
    all.insert(key(addr), Arc::downgrade(&lock));
    Ok(Some(lock))
}

// ---- routes ----

fn seen(addr: &str, client: Option<&str>) {
    if let Some(cl) = client.filter(|c| !c.is_empty() && c.len() <= 64) {
        let mut map = consoles();
        let c = map.entry(key(addr)).or_default();
        // Bounded, whatever calls itself a window.
        if c.clients.len() < 64 || c.clients.contains_key(cl) {
            c.clients
                .entry(cl.to_string())
                .or_insert_with(|| (Instant::now(), Vec::new()))
                .0 = Instant::now();
        }
    }
}

#[derive(Deserialize)]
pub struct StateQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The `rev` of the last answer: the same one answers `{"same":true}`.
    since: Option<u64>,
    /// The `ev` of the last answer: only newer events are listed.
    ev: Option<u64>,
    /// This window's id.
    client: Option<String>,
}

/// `GET /api/mesh/state?addr=&since=&ev=&client=` — the devices on the PS4 and what each is
/// doing, the ones asking to connect, locks, events and the settings.
pub async fn state(State(st): State<AppState>, Query(q): Query<StateQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    seen(&addr, q.client.as_deref());
    // Presence first, so the answer already shows it.
    let _ = push_presence(&st, &addr).await;
    let body = json!({ "since": q.since.unwrap_or(0), "ev": q.ev.unwrap_or(0) });
    answer(call(&st, &addr, gen::METHOD_MESH_STATE, body).await)
}

#[derive(Deserialize)]
pub struct ActivityReq {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// This window's id.
    client: String,
    /// What it is doing: `{kind, title?, pct?, stage?}` each, at most 16.
    #[serde(default)]
    items: Vec<Value>,
}

/// `POST /api/mesh/activity {addr, client, items}` — what one window of this app is doing on the
/// PS4, for the other devices to see.
pub async fn activity(State(st): State<AppState>, Json(req): Json<ActivityReq>) -> Response {
    let Some(addr) = need_addr(req.addr) else {
        return missing_addr();
    };
    if req.client.is_empty() || req.client.len() > 64 {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "bad client id");
    }
    seen(&addr, Some(&req.client));
    if let Some(c) = consoles()
        .entry(key(&addr))
        .or_default()
        .clients
        .get_mut(&req.client)
    {
        c.1 = req
            .items
            .into_iter()
            .filter(|i| i["kind"].is_string())
            .take(16)
            .collect();
    }
    match push_presence(&st, &addr).await {
        Ok(()) => Json(json!({ "supported": true, "ok": true })).into_response(),
        Err(e) => e.answer(),
    }
}

#[derive(Deserialize)]
pub struct LockReq {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// `take` or `release`.
    op: String,
    name: String,
    /// Seconds (60 when absent, 600 at most): take it again before then to keep it.
    ttl: Option<u64>,
    /// Take it over from the device that holds it.
    #[serde(default)]
    force: bool,
    #[serde(default)]
    label: String,
    /// The window asking: its locks are its own.
    #[serde(default)]
    owner: String,
}

/// `POST /api/mesh/lock {addr, op, name, ttl?, force?, label?, owner?}` — takes or releases a
/// lock every device on the PS4 sees.
pub async fn lock(State(st): State<AppState>, Json(req): Json<LockReq>) -> Response {
    let Some(addr) = need_addr(req.addr) else {
        return missing_addr();
    };
    let body = json!({
        "op": req.op, "name": req.name, "ttl": req.ttl.unwrap_or(60), "force": req.force,
        "label": cut(&req.label, LABEL_BYTES), "owner": req.owner,
    });
    answer(call(&st, &addr, gen::METHOD_MESH_LOCK, body).await)
}

#[derive(Deserialize)]
pub struct DeviceReq {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// `rename`, `remove`, `block`, `unblock`, `allow` or `decline`.
    op: String,
    /// The device's id.
    id: String,
    /// Its new name (`rename`).
    name: Option<String>,
}

/// `POST /api/mesh/device {addr, op, id, name?}` — renames, removes, blocks or unblocks a
/// device, or answers one that asks to connect.
pub async fn device(State(st): State<AppState>, Json(req): Json<DeviceReq>) -> Response {
    let Some(addr) = need_addr(req.addr) else {
        return missing_addr();
    };
    let mut body = json!({ "op": req.op, "id": req.id });
    if let Some(n) = &req.name {
        body["name"] = json!(clean_name(n));
    }
    answer(call(&st, &addr, gen::METHOD_MESH_DEVICE, body).await)
}

#[derive(Deserialize)]
pub struct SettingsReq {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// A new device waits until one already connected allows it.
    require_approval: Option<bool>,
    /// Forget devices not seen for this many days (0: never).
    prune_days: Option<u64>,
}

/// `POST /api/mesh/settings {addr, require_approval?, prune_days?}` — the PS4's rules for
/// devices.
pub async fn settings(State(st): State<AppState>, Json(req): Json<SettingsReq>) -> Response {
    let Some(addr) = need_addr(req.addr) else {
        return missing_addr();
    };
    let mut body = json!({});
    if let Some(v) = req.require_approval {
        body["require_approval"] = json!(v);
    }
    if let Some(v) = req.prune_days {
        body["prune_days"] = json!(v);
    }
    answer(call(&st, &addr, gen::METHOD_MESH_SETTINGS, body).await)
}

#[derive(Deserialize)]
pub struct AnnounceReq {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    kind: String,
    #[serde(default)]
    text: String,
}

/// `POST /api/mesh/announce {addr, kind, text?}` — an event every device on the PS4 sees.
pub async fn announce(State(st): State<AppState>, Json(req): Json<AnnounceReq>) -> Response {
    let Some(addr) = need_addr(req.addr) else {
        return missing_addr();
    };
    if req.kind == "restart" && !say_restart(&addr) {
        return Json(json!({ "supported": true, "ok": true })).into_response();
    }
    let body = json!({ "kind": req.kind, "text": cut(&req.text, TEXT_BYTES) });
    answer(call(&st, &addr, gen::METHOD_MESH_ANNOUNCE, body).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_cut_as_the_helper_cuts_it() {
        assert_eq!(clean_name("Gaming PC"), "Gaming PC");
        assert_eq!(clean_name(&"x".repeat(300)), "x".repeat(63));
        assert_eq!(clean_name(&"é".repeat(35)), "é".repeat(31));
        assert_eq!(clean_name("tab\there\u{7f}"), "tab here ");
    }

    /// Renamed while a hello with the old name was on its way: that hello must not count.
    #[test]
    fn a_hello_from_before_a_rename_is_said_again() {
        let mut c = ConsoleState::default();
        said(&mut c, NAMED.load(Ordering::SeqCst));
        assert!(c.hello_at.is_some() && !c.old_name);
        let before = NAMED.fetch_add(1, Ordering::SeqCst);
        said(&mut c, before);
        assert!(c.hello_at.is_none() && c.old_name);
    }

    /// The PS4 hears a new name with nothing else to tell it, and one that is not connected is
    /// left alone until it is.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_connected_ps4_hears_a_new_name_by_itself() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.with_devices(Some("Mac"));
        let mut st = crate::tests::state(Some(node.client.clone()));
        let dir = node.scratch().join("engine");
        std::fs::create_dir_all(&dir).unwrap();
        st.data_dir = Some(dir);
        let addr = "127.0.0.1";
        let names = || -> Vec<String> {
            let calls = node.mesh_calls();
            let names = calls.iter().filter_map(|c| c["name"].as_str());
            names.map(String::from).collect()
        };
        hello(&node.client, st.data_dir.as_deref(), addr)
            .await
            .ok()
            .unwrap();
        assert!(refresh(&st, addr).await.is_ok());
        let told = names().len();
        let rename = |name: &str| {
            let b = serde_json::from_value(json!({ "name": name })).unwrap();
            me_set(State(st.clone()), Json(b))
        };
        assert_eq!(rename("Attic PC").await.status(), StatusCode::OK);
        assert!(refresh(&st, addr).await.is_ok());
        assert_eq!(names()[told..], ["Attic PC"]);
        // Said once.
        assert!(refresh(&st, addr).await.is_ok());
        assert_eq!(names().len(), told + 1);
        node.client.forget(addr).await;
        assert_eq!(rename("Cellar PC").await.status(), StatusCode::OK);
        assert!(refresh(&st, addr).await.is_ok());
        assert_eq!(names().len(), told + 1);
        assert!(consoles()[addr].old_name);
    }

    #[test]
    fn a_label_is_one_the_helper_takes() {
        // payload/src/mesh.c: longer than its field, with the end of the text, it is left out.
        let c = include_str!("../../../../payload/src/mesh.c");
        assert!(c.contains(&format!("#define LABEL_MAX {}", LABEL_BYTES + 1)));
        assert!(c.contains(&format!("#define EVENT_TEXT_MAX {}", TEXT_BYTES + 1)));
        let l = install_label(&format!("/data/pkg/{}.pkg", "ゲーム".repeat(30)));
        assert!(
            l.starts_with("Installing ゲーム") && l.len() <= LABEL_BYTES,
            "{l}"
        );
        assert_eq!(install_label("/data/a.pkg"), "Installing a.pkg");
    }

    #[test]
    fn the_hello_offers_play_only_on_a_port_a_ps4_can_reach() {
        assert!(hello_body(None, 0).get("play").is_none());
        assert_eq!(hello_body(None, 19310)["play"]["port"], 19310);
    }

    #[test]
    fn presence_is_every_live_window_and_the_engines_own_work() {
        let addr = "192.0.2.200";
        let now = Instant::now();
        let gone = now - CLIENT_GONE - Duration::from_secs(1);
        {
            let mut map = consoles();
            let c = map.entry(addr.into()).or_default();
            c.clients.insert(
                "a".into(),
                (now, vec![json!({"kind": "upload", "title": "A"})]),
            );
            c.clients.insert(
                "b".into(),
                (gone, vec![json!({"kind": "upload", "title": "B"})]),
            );
        }
        let own = vec![
            json!({"kind": "Upload", "title": "A", "pct": 10}),
            json!({"kind": "Install", "title": "C.pkg"}),
        ];
        let v = presence_due(own.clone(), addr, now).expect("first push");
        assert_eq!(
            v,
            json!([{"kind": "upload", "title": "A"}, {"kind": "Install", "title": "C.pkg"}])
        );
        consoles().get_mut(addr).unwrap().pushed = Some(v);
        assert!(presence_due(own, addr, now).is_none(), "nothing changed");
        assert_eq!(
            presence_due(Vec::new(), addr, now).unwrap()[0]["title"],
            "A"
        );
    }

    #[test]
    fn presence_is_cut_to_what_the_ps4_keeps() {
        let many: Vec<Value> = (0..16)
            .map(|i| json!({"kind": "upload", "title": format!("{i}{}", "x".repeat(150))}))
            .collect();
        let v = presence_due(many, "192.0.2.201", Instant::now()).unwrap();
        assert!(v.to_string().len() <= PRESENCE_MAX && !v.as_array().unwrap().is_empty());
    }

    #[test]
    fn other_devices_work_is_told_and_nothing_else() {
        let v = busy_in(&json!({"you": "aa", "devices": [
            {"id": "aa", "online": true, "name": "Me", "activity": [{"kind": "Upload"}]},
            {"id": "bb", "online": true, "name": "Mac", "nick": "Desk", "kind": "desktop",
             "activity": [{"kind": "Upload", "title": "A"}, {"kind": "browsers", "count": 2}]},
            {"id": "cc", "online": false, "name": "Gone", "activity": [{"kind": "Upload"}]},
            {"id": "dd", "online": true, "name": "Idle", "activity": []},
        ]}));
        assert_eq!(
            v,
            vec![json!({"id": "bb", "name": "Desk", "kind": "desktop",
                        "items": [{"kind": "Upload", "title": "A"}]})]
        );
        assert!(busy_in(&json!({})).is_empty());
    }
}
