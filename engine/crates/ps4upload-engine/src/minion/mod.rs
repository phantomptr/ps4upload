//! PS4Upload Minion: pages made for the controller, opened in the PS4's own Internet Browser at
//! `http://<engine host>:19310/minion`. The engine serves them, so they can use everything it
//! has: network sources, the package library, Stream & install, cheat repositories, payload
//! sources, save backups.
//!
//! * Off by default. The owner turns it on in the app (Settings › This app › Minion), which
//!   names the PS4 that may open the pages: `PUT /api/settings/minion` (kept in `minion.json`
//!   in the data folder). Like the experimental switches, the route is mounted outside what the
//!   MCP server calls, and the MCP server refuses its path: an agent cannot open the engine to
//!   a device.
//! * Who may open the pages: this computer, `PS4UPLOAD_ALLOW_IP`, and with Minion on, its PS4
//!   (and any `allow` entries). The PS4 is let into the pages only, never into the API: the
//!   pages have their own gate ([`gate`]) and call the API in-process.
//! * Where: on a self-hosted engine (listening on the network, the Docker images) on the
//!   engine's own address. The app's engine listens on loopback only, so with Minion on it also
//!   listens on this computer's address toward the PS4 (the same port, else [`FALLBACK_PORT`]),
//!   serving the pages and nothing else.
//! * Every change is a POST form with the session's token (a cookie the page gets and a hidden
//!   field derived from it), and anything that removes or replaces something asks first on a page
//!   of its own. Passwords of network sources are never shown (the API never gives them out).
//! * The PS4Upload Minion app (apps/minion) opens the helper's own Minion on the PS4
//!   (http://127.0.0.1:9133/, payload/src/minion_server.h) when the helper answers; else these
//!   pages, at the address the engine keeps on Minion's PS4 through the helper ([`app_file`]).
//!   The helper's pages link here too, for what only this computer has.

pub mod app_file;
mod html;
mod pages;
pub mod strings;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt as _;

use crate::net::{AllowRule, NetConfig};

/// The owner's switch, as it is mounted.
pub const ROUTE: &str = "/api/settings/minion";
/// Where the pages are, below the engine's URL prefix.
pub const PREFIX: &str = "/minion";
/// The pages' own port on the app's engine when the engine's port is taken on that address.
pub const FALLBACK_PORT: u16 = 19313;
const FILE: &str = "minion.json";
/// The longest an in-process call may take before the page says so.
const CALL_WAIT: Duration = Duration::from_secs(60);
const REPLY_MAX: usize = 32 << 20;

/// What the owner set.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
pub struct MinionSettings {
    /// The pages answer (off: nobody, 404).
    #[serde(default)]
    pub enabled: bool,
    /// The PS4 the pages act on, and that may open them: an IP address.
    #[serde(default)]
    pub console: String,
    /// More devices that may open the pages (addresses or ranges), beside the PS4.
    #[serde(default)]
    pub allow: Vec<String>,
    /// The app's language ("" for the browser's): the pages' language unless the PS4 picked one.
    #[serde(default)]
    pub lang: String,
    /// The app's Library folders on the engine's computer: what Install offers from there.
    #[serde(default)]
    pub library: Vec<String>,
}

/// Events kept for the app at most (the oldest go first).
const EVENTS_KEPT: usize = 100;

/// One thing done from the pages, as the app's Activity shows it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Event {
    /// Counts up from 1 while the engine runs.
    pub id: u64,
    pub at_ms: u64,
    /// The app's Activity kind: `uninstall`, `payload`, `payload_download`, `cheat_download`,
    /// `save_backup`, `save_restore`, `helper`, `install_cancel`, `eject`, `delete`.
    pub kind: &'static str,
    /// What it was about: a game, a file, a payload.
    pub label: String,
    /// The PS4's address.
    pub addr: String,
    pub ok: bool,
    /// What went wrong (the engine's words).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

#[derive(Default)]
struct Events {
    next: u64,
    list: std::collections::VecDeque<Event>,
}

/// The extra listener of the app's engine.
struct Extra {
    addr: SocketAddr,
    task: tokio::task::AbortHandle,
}

/// Minion's state, one per engine.
pub struct Minion {
    settings: RwLock<MinionSettings>,
    /// Where the settings are kept (`None`: in memory).
    file: Option<PathBuf>,
    write: Mutex<()>,
    /// The key the pages' tokens are made with; new each start.
    secret: [u8; 32],
    /// Where save backups go (the engine's default: `<data folder>/save-backups`).
    pub(crate) backups: PathBuf,
    /// What was done from the pages, for the app's Activity (`GET /api/minion/activity`).
    events: Mutex<Events>,
    /// The engine's own listening address.
    main_addr: Mutex<Option<SocketAddr>>,
    /// The engine's URL prefix ("" or `/ps4`).
    base: Mutex<String>,
    /// The pages with their gate, as the extra listener serves them.
    pages: OnceLock<Router>,
    /// The engine's API, which the pages call in-process.
    api: OnceLock<Router>,
    extra: Mutex<Option<Extra>>,
    /// The PS4's name from discovery, kept a while.
    names: Mutex<HashMap<String, (String, Instant)>>,
    /// The engine's AVA1 side, which writes the app's address file on the PS4.
    client: OnceLock<std::sync::Arc<ps4upload_ava1::Client>>,
    /// The last thing done with the app's address file ([`app_file`]).
    app_file: Mutex<app_file::AppFile>,
}

impl Default for Minion {
    fn default() -> Self {
        Self::load(None)
    }
}

fn random_32() -> [u8; 32] {
    let mut k = [0u8; 32];
    if getrandom::fill(&mut k).is_err() {
        // Never a fixed key: mix the time and an address in when the OS has no randomness.
        let seed = format!(
            "{:?}{:p}{}",
            std::time::SystemTime::now(),
            &k,
            std::process::id()
        );
        k.copy_from_slice(&Sha256::digest(seed.as_bytes()));
    }
    k
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Minion {
    /// The engine's: as saved in `data_dir` (none: in memory only, off).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let file = data_dir.map(|d| d.join(FILE));
        let saved: MinionSettings = file
            .as_deref()
            .and_then(|f| crate::settings_store::read(f, &crate::settings_store::MINION).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if saved.enabled {
            ps4upload_core::clog!(Info, "minion", "Minion is on for {}", saved.console);
        }
        Self {
            settings: RwLock::new(saved),
            file,
            write: Mutex::new(()),
            secret: random_32(),
            backups: data_dir
                .map(Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir)
                .join("save-backups"),
            events: Mutex::new(Events::default()),
            main_addr: Mutex::new(None),
            base: Mutex::new(String::new()),
            pages: OnceLock::new(),
            api: OnceLock::new(),
            extra: Mutex::new(None),
            names: Mutex::new(HashMap::new()),
            client: OnceLock::new(),
            app_file: Mutex::new(app_file::AppFile::default()),
        }
    }

    /// The engine's AVA1 side, for the app's address file (none: the file is never written).
    pub(crate) fn attach_client(&self, c: Option<Arc<ps4upload_ava1::Client>>) {
        if let Some(c) = c {
            let _ = self.client.set(c);
        }
    }

    /// The PS4 and address the app's file should hold now: None while off or not known.
    fn app_want(&self) -> Option<(String, String)> {
        let s = self.settings();
        if !s.enabled || s.console.trim().is_empty() {
            return None;
        }
        self.url().map(|u| (s.console.trim().to_string(), u))
    }

    /// The app's address file is gone from the PS4 (its folder was deleted): written again when
    /// it is next due.
    pub(crate) fn forget_app_file(&self) {
        *self.app_file.lock().unwrap_or_else(|e| e.into_inner()) = app_file::AppFile::default();
    }

    /// The app's address file, as `GET /api/settings/minion` shows it.
    pub(crate) fn app_file_json(&self) -> Value {
        self.app_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .json()
    }

    /// Brings the app's address file in line with the settings, in the background: `before` is
    /// the PS4 Minion was on for before a change (its file goes when that PS4 is no longer the
    /// one). Without a change (`before` None) only a write that is due happens.
    pub(crate) fn sync_app_file(self: &Arc<Self>, before: Option<String>) {
        let Some(c) = self.client.get().cloned() else {
            return;
        };
        let want = self.app_want();
        let steps = {
            let mut f = self.app_file.lock().unwrap_or_else(|e| e.into_inner());
            let mut steps = app_file::plan(
                before.as_deref(),
                want.as_ref().map(|(c, u)| (c.as_str(), u.as_str())),
            );
            if before.is_none() && !f.due(&want, Instant::now()) {
                steps.retain(|s| !matches!(s, app_file::Step::Write { .. }));
            }
            if steps.is_empty() {
                return;
            }
            f.want = want.clone();
            f.state = "pending";
            f.error.clear();
            f.tried = Some(Instant::now());
            steps
        };
        let me = self.clone();
        tokio::spawn(async move {
            let mut result: (&'static str, String) = ("removed", String::new());
            for step in steps {
                match step {
                    app_file::Step::Remove { console } => {
                        if let Err(e) = app_file::remove(&c, &console).await {
                            ps4upload_core::clog!(
                                Warn,
                                "minion",
                                "could not remove the app's address on {console}: {e}"
                            );
                        }
                    }
                    app_file::Step::Write { console, url } => {
                        result = match app_file::write(&c, &console, &url).await {
                            Ok(()) => {
                                ps4upload_core::clog!(
                                    Info,
                                    "minion",
                                    "the app's address {url} written on {console}"
                                );
                                ("written", String::new())
                            }
                            Err(e) => {
                                ps4upload_core::clog!(
                                    Warn,
                                    "minion",
                                    "could not write the app's address on {console}: {e}"
                                );
                                ("failed", e)
                            }
                        };
                    }
                }
            }
            let mut f = me.app_file.lock().unwrap_or_else(|e| e.into_inner());
            // A newer change may have started meanwhile: its result is the one to show.
            if f.want == want && f.state == "pending" {
                f.state = result.0;
                f.error = result.1;
            }
        });
    }

    pub fn settings(&self) -> MinionSettings {
        self.settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The devices Minion lets in besides this computer and `PS4UPLOAD_ALLOW_IP`: none when off.
    pub fn rules(&self) -> Vec<AllowRule> {
        let s = self.settings();
        if !s.enabled {
            return Vec::new();
        }
        std::iter::once(&s.console)
            .chain(s.allow.iter())
            .filter_map(|r| AllowRule::parse(r))
            .collect()
    }

    pub fn peer_allowed(&self, ip: IpAddr) -> bool {
        self.rules().iter().any(|r| r.contains(ip))
    }

    /// The PS4 a request from `peer` acts on: the peer itself when Minion names it as a single
    /// address (a PS4 opened the page), else the PS4 in the settings.
    pub fn console_for(&self, peer: IpAddr) -> Option<String> {
        let peer = match peer {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(peer),
            v4 => v4,
        };
        let s = self.settings();
        if s.enabled && !peer.is_loopback() {
            let single = std::iter::once(&s.console)
                .chain(s.allow.iter())
                .filter_map(|r| r.trim().parse::<IpAddr>().ok())
                .any(|ip| ip == peer);
            if single {
                return Some(peer.to_string());
            }
        }
        Some(s.console.trim().to_string()).filter(|c| !c.is_empty())
    }

    /// The token forms of session `sid` carry.
    pub fn token(&self, sid: &str) -> String {
        let mut h = Sha256::new();
        h.update(self.secret);
        h.update(b"minion-form");
        h.update(sid.as_bytes());
        hex(&h.finalize()[..16])
    }

    /// `token` is the one of session `sid` (compared in full, whatever differs first).
    pub fn token_ok(&self, sid: &str, token: &str) -> bool {
        if sid.len() < 16 {
            return false;
        }
        let want = self.token(sid);
        want.len() == token.len()
            && want
                .bytes()
                .zip(token.bytes())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0
    }

    pub fn new_sid() -> String {
        hex(&random_32()[..16])
    }

    fn save(&self, next: &MinionSettings) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(next).map_err(std::io::Error::other)?;
        crate::settings_store::write(file, &crate::settings_store::MINION, &bytes)
    }

    /// Changes and keeps the settings; in force at once.
    pub fn set(&self, next: MinionSettings) -> Result<(), String> {
        let _g = self.write.lock().unwrap_or_else(|e| e.into_inner());
        self.save(&next).map_err(|e| {
            format!(
                "Could not keep the setting in {}: {e}",
                self.file
                    .as_deref()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default()
            )
        })?;
        ps4upload_core::clog!(
            Info,
            "minion",
            "Minion is {}{}",
            if next.enabled { "on for " } else { "off" },
            if next.enabled {
                next.console.as_str()
            } else {
                ""
            }
        );
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = next;
        Ok(())
    }

    pub(crate) fn set_main_addr(&self, a: SocketAddr) {
        *self.main_addr.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
    }

    fn main_addr(&self) -> Option<SocketAddr> {
        *self.main_addr.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn base(&self) -> String {
        self.base.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn api(&self) -> Option<Router> {
        self.api.get().cloned()
    }

    /// The address the PS4 types: `http://<host>:<port><prefix>/minion`, when it can be told.
    pub fn url(&self) -> Option<String> {
        let base = self.base();
        if let Some(e) = self
            .extra
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            return Some(format!("http://{}{base}{PREFIX}", e.addr));
        }
        let main = self.main_addr()?;
        if main.ip().is_loopback() {
            return None;
        }
        let ip = if main.ip().is_unspecified() {
            lan_ip(&self.settings().console)?
        } else {
            main.ip()
        };
        Some(format!(
            "http://{}{base}{PREFIX}",
            SocketAddr::new(ip, main.port())
        ))
    }

    /// Starts, moves or stops the pages' own listener to match the settings. Only the app's
    /// engine (listening on loopback) has one; a self-hosted engine serves the pages itself.
    pub(crate) async fn apply(&self) {
        let want = match (self.main_addr(), self.settings()) {
            (Some(main), s) if s.enabled && main.ip().is_loopback() => {
                lan_ip(&s.console).map(|ip| (ip, main.port()))
            }
            _ => None,
        };
        let mut extra = self.extra.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(e), Some((ip, _))) = (extra.as_ref(), want) {
            if e.addr.ip() == ip {
                return;
            }
        }
        if let Some(e) = extra.take() {
            e.task.abort();
            ps4upload_core::clog!(Info, "minion", "stopped listening on {}", e.addr);
        }
        let (Some((ip, port)), Some(pages)) = (want, self.pages.get().cloned()) else {
            return;
        };
        let listener = match std::net::TcpListener::bind((ip, port))
            .or_else(|_| std::net::TcpListener::bind((ip, FALLBACK_PORT)))
            .and_then(|l| l.set_nonblocking(true).map(|()| l))
            .and_then(tokio::net::TcpListener::from_std)
        {
            Ok(l) => l,
            Err(e) => {
                ps4upload_core::clog!(Warn, "minion", "cannot listen on {ip}: {e}");
                return;
            }
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                pages.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        ps4upload_core::clog!(Info, "minion", "Minion pages on http://{addr}{PREFIX}");
        *extra = Some(Extra {
            addr,
            task: task.abort_handle(),
        });
    }

    /// Notes something done from the pages for the app's Activity.
    pub(crate) fn note(&self, kind: &'static str, label: &str, addr: &str, error: Option<&str>) {
        let mut e = self.events.lock().unwrap_or_else(|e| e.into_inner());
        e.next += 1;
        let ev = Event {
            id: e.next,
            at_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            kind,
            label: label.to_string(),
            addr: addr.to_string(),
            ok: error.is_none(),
            error: error.unwrap_or("").to_string(),
        };
        e.list.push_back(ev);
        while e.list.len() > EVENTS_KEPT {
            e.list.pop_front();
        }
    }

    /// The events after `after` (an `id`), oldest first.
    pub fn events_after(&self, after: u64) -> Vec<Event> {
        let e = self.events.lock().unwrap_or_else(|e| e.into_inner());
        e.list.iter().filter(|x| x.id > after).cloned().collect()
    }

    /// The PS4's name as it answers discovery, kept for 10 minutes.
    pub(crate) fn cached_name(&self, console: &str) -> Option<String> {
        let names = self.names.lock().unwrap_or_else(|e| e.into_inner());
        names
            .get(console)
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(600))
            .map(|(n, _)| n.clone())
    }

    pub(crate) fn keep_name(&self, console: &str, name: &str) {
        self.names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(console.to_string(), (name.to_string(), Instant::now()));
    }
}

/// This computer's address toward `console` (no packet is sent); toward the default route when
/// there is no PS4 address.
fn lan_ip(console: &str) -> Option<IpAddr> {
    let console = console.trim();
    if !console.is_empty() {
        if let Ok(ip) = crate::pkg_host::lan_ip_for(console) {
            return Some(ip);
        }
    }
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect((Ipv4Addr::new(192, 168, 0, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

// ---------------------------------------------------------------------------------------------
// The owner's switch: GET/PUT /api/settings/minion

/// The switch's route, merged beside the API in `router` (lib.rs).
pub fn router(m: Arc<Minion>) -> Router {
    Router::new()
        .route(
            "/api/settings/minion",
            axum::routing::get(get_settings).put(put_settings),
        )
        .route("/api/minion/activity", axum::routing::get(get_activity))
        // Mounted beside the API, so outside its audit log: turning Minion on, and for which
        // device, goes in it too.
        .layer(axum::middleware::from_fn(crate::audit::record))
        .with_state(m)
}

fn settings_json(m: &Minion) -> Value {
    let s = m.settings();
    json!({
        "enabled": s.enabled,
        "console": s.console,
        "allow": s.allow,
        "lang": s.lang,
        "library": s.library,
        "url": if s.enabled { m.url() } else { None },
        "app_file": m.app_file_json(),
    })
}

/// `GET /api/settings/minion` → `{enabled, console, allow, lang, library, url, app_file}`: `url`
/// is what to type on the PS4 (null while off or when it cannot be told); `app_file` is the
/// address file the PS4Upload Minion app reads on the PS4, `{state, path, error?}` (`state`
/// `pending`, `written`, `removed` or `failed`; null before anything was tried). A write that
/// failed or never happened is tried again now, in the background (at most every 30 s).
pub async fn get_settings(State(m): State<Arc<Minion>>) -> Json<Value> {
    m.sync_app_file(None);
    Json(settings_json(&m))
}

#[derive(Deserialize)]
pub struct ActivityQuery {
    /// The last event `id` already seen (0 or left out: all that are kept).
    after: Option<u64>,
}

/// `GET /api/minion/activity?after=<id>` → `{"events":[{id, at_ms, kind, label, addr, ok,
/// error?}]}`: what was done from the Minion pages since event `after`, oldest first, for the
/// app's Activity (the last 100, in memory only). Installs and uploads are the queue's and are
/// not repeated here.
pub async fn get_activity(
    State(m): State<Arc<Minion>>,
    axum::extract::Query(q): axum::extract::Query<ActivityQuery>,
) -> Json<Value> {
    Json(json!({ "events": m.events_after(q.after.unwrap_or(0)) }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinionChange {
    /// Minion on or off.
    enabled: Option<bool>,
    /// The PS4: its IP address (a name is looked up once, here).
    console: Option<String>,
    /// More devices that may open the pages: addresses or ranges.
    allow: Option<Vec<String>>,
    /// The pages' language ("" for the browser's).
    lang: Option<String>,
    /// The Library folders on this computer.
    library: Option<Vec<String>>,
}

fn resolve_console(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    if let Ok(ip) = raw.parse::<IpAddr>() {
        return Ok(ip.to_string());
    }
    std::net::ToSocketAddrs::to_socket_addrs(&(raw, 0))
        .ok()
        .and_then(|mut a| a.find(SocketAddr::is_ipv4))
        .map(|a| a.ip().to_string())
        .ok_or_else(|| format!("{raw} is not an address on this network"))
}

/// `PUT /api/settings/minion` `{enabled?, console?, allow?, lang?, library?}`: the app's switch;
/// what is left out stays. The same answer as GET, after the change.
pub async fn put_settings(
    State(m): State<Arc<Minion>>,
    Json(change): Json<MinionChange>,
) -> Response {
    let bad = |msg: String| crate::api_err(StatusCode::BAD_REQUEST, "bad_request", msg);
    let mut next = m.settings();
    let on_for = |s: &MinionSettings| s.enabled.then(|| s.console.trim().to_string());
    let before = on_for(&next);
    if let Some(c) = change.console {
        match tokio::task::spawn_blocking(move || resolve_console(&c)).await {
            Ok(Ok(c)) => next.console = c,
            Ok(Err(e)) => return bad(e),
            Err(e) => return bad(e.to_string()),
        }
    }
    if let Some(a) = change.allow {
        let a: Vec<String> = a
            .into_iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect();
        if let Some(wrong) = a.iter().find(|x| AllowRule::parse(x).is_none()) {
            return bad(format!(
                "{wrong} is not an address or a range (192.168.1.0/24)"
            ));
        }
        next.allow = a;
    }
    if let Some(l) = change.lang {
        let l = l.trim();
        if !l.is_empty() && strings::known(l).is_none() {
            return bad(format!("{l} is not one of the app's languages"));
        }
        next.lang = strings::known(l).unwrap_or("").to_string();
    }
    if let Some(lib) = change.library {
        next.library = lib
            .into_iter()
            .map(|x| x.trim().to_string())
            .filter(|x| Path::new(x).is_absolute() || crate::sources::path::is_remote(x))
            .collect();
    }
    if let Some(e) = change.enabled {
        next.enabled = e;
    }
    if next.enabled && next.console.is_empty() {
        return bad("pick the PS4 that may open Minion first".into());
    }
    // The PS4 Minion was on for, when that changes (on, off, another PS4): its app's address
    // file goes. Otherwise only a new or unwritten address is written.
    let moved = before.clone().filter(|_| before != on_for(&next));
    let mm = m.clone();
    match tokio::task::spawn_blocking(move || mm.set(next)).await {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => return crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", msg),
        Err(e) => {
            return crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
        }
    }
    m.apply().await;
    m.sync_app_file(moved);
    Json(settings_json(&m)).into_response()
}

// ---------------------------------------------------------------------------------------------
// The pages: their gate, and calls of the engine's API

/// What the pages' handlers share.
#[derive(Clone)]
pub(crate) struct Ctx {
    pub minion: Arc<Minion>,
    pub net: NetConfig,
}

/// One answer of the engine's API.
pub(crate) struct Reply {
    pub status: StatusCode,
    pub content_type: String,
    pub body: Bytes,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// A call that did not succeed: the engine's own words and reason.
#[derive(Debug, Clone)]
pub(crate) struct Fail {
    pub reason: String,
    pub message: String,
}

/// One call of `api`, in-process, as this computer.
pub(crate) async fn call(api: &Router, method: Method, uri: &str, body: Option<&Value>) -> Reply {
    let mut b = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1")
        // The audit log says who asked: the PS4's browser page, not the app.
        .header(crate::audit::VIA_HEADER, "minion");
    let body = match body {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let mut req = match b.body(body) {
        Ok(r) => r,
        Err(e) => {
            return Reply {
                status: StatusCode::BAD_REQUEST,
                content_type: "application/json".into(),
                body: Bytes::from(
                    json!({ "error": e.to_string(), "reason": "bad_request" }).to_string(),
                ),
            }
        }
    };
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))));
    let run = async {
        let resp = api
            .clone()
            .oneshot(req)
            .await
            .unwrap_or_else(|never| match never {});
        let (parts, body) = resp.into_parts();
        let content_type = parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        Reply {
            status: parts.status,
            content_type,
            body: to_bytes(body, REPLY_MAX).await.unwrap_or_default(),
        }
    };
    match tokio::time::timeout(CALL_WAIT, run).await {
        Ok(r) => r,
        Err(_) => Reply {
            status: StatusCode::GATEWAY_TIMEOUT,
            content_type: "application/json".into(),
            body: Bytes::from(
                json!({ "error": "the PS4 took too long to answer", "reason": "unreachable" })
                    .to_string(),
            ),
        },
    }
}

/// A JSON call: the answer, or why it failed.
pub(crate) async fn call_json(
    api: &Router,
    method: Method,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Fail> {
    let r = call(api, method, uri, body).await;
    let v = r.json();
    if r.status.is_success() {
        return Ok(v);
    }
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Err(Fail {
        reason: text("reason"),
        message: {
            let m = text("error");
            if m.is_empty() {
                format!("HTTP {}", r.status.as_u16())
            } else {
                m
            }
        },
    })
}

/// The gate in front of the pages (404 while Minion is off): this computer, `PS4UPLOAD_ALLOW_IP`, and Minion's PS4; and
/// no page from another site.
pub(crate) async fn gate(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    if !ctx.minion.settings().enabled {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Minion is off. In the PS4Upload app, open Settings, turn Minion on and pick this PS4.",
        )
            .into_response();
    }
    // Who asks, as the API's guard sees it: behind a proxy, not the proxy.
    let Some(ip) = crate::net::client_ip(peer.ip(), req.headers(), &ctx.net.trusted) else {
        return crate::net::unknown_client(req.uri().path());
    };
    // The pages read it too: which PS4 they act on ([`Minion::console_for`]).
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(ip, peer.port())));
    if !(ctx.net.peer_allowed(ip) || ctx.minion.peer_allowed(ip)) {
        ps4upload_core::clog!(
            Warn,
            "minion",
            "refused {} from {ip}: Minion does not let it in",
            req.uri().path()
        );
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            format!(
                "PS4Upload Minion does not let {ip} in. In the PS4Upload app, open Settings, turn \
                 Minion on and pick this PS4."
            ),
        )
            .into_response();
    }
    // The same name check as the API's guard: Minion's PS4 opens the pages by the computer's
    // address, which passes; a page that re-pointed its own name at this computer does not.
    if let Some(name) = ctx.net.refused_host(peer.ip(), req.uri(), req.headers()) {
        ps4upload_core::clog!(
            Warn,
            "minion",
            "refused {} for the name {name}: not in {}",
            req.uri().path(),
            crate::net::ALLOW_HOST_ENV
        );
        return crate::net::host_refusal(&name);
    }
    if !ctx.net.origin_ok(peer.ip(), req.headers()) {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "a page on another site may not use Minion",
        )
            .into_response();
    }
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    for (k, v) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; img-src 'self'; style-src 'self' 'unsafe-inline'; \
             script-src 'self'; form-action 'self'; frame-ancestors 'none'",
        ),
    ] {
        if let Ok(v) = v.parse() {
            h.insert(k, v);
        }
    }
    resp
}

/// The pages, with their gate, at `<prefix>/minion`. `api` is the engine's API router, which
/// they call in-process. Also kept for the extra listener ([`Minion::apply`]).
pub(crate) fn pages(api: Router, minion: Arc<Minion>, net: &NetConfig) -> Router {
    *minion.base.lock().unwrap_or_else(|e| e.into_inner()) = net.base.clone();
    let _ = minion.api.set(api);
    let ctx = Ctx {
        minion: minion.clone(),
        net: net.clone(),
    };
    let r = pages::routes(&format!("{}{PREFIX}", net.base))
        .with_state(ctx.clone())
        .layer(axum::middleware::from_fn_with_state(ctx, gate));
    let _ = minion.pages.set(r.clone());
    r
}

/// `headers`' cookie `name`.
pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim().to_string())
}
