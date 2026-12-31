//! Minion's screens. Each GET draws a page from the engine's API (called in-process); each
//! change is a POST form carrying the session's token, and what removes or replaces something
//! (uninstall, putting saves back, power, sending a payload) has a page that asks first.
//!
//! What a page can name is held to what Minion offers: packages on saved network sources, in the
//! Library folders the app set, made by this engine, or at an http(s) link; save backups in the
//! engine's backup folder; payloads downloaded from a payload source.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde_json::{json, Value};

use super::html::{bar, enc, esc, link_button, note, percent, post_button, size_text, Frame, Nav};
use super::strings::{self, LANGUAGES};
use super::{call, call_json, cookie, Ctx, Fail, Minion};

const SID: &str = "minion_sid";
const LANG: &str = "minion_lang";
/// Rows a list shows at most.
const LIST_MAX: usize = 300;

type Q = Query<HashMap<String, String>>;
type F = Form<HashMap<String, String>>;

/// Every page, at `root` (`<prefix>/minion`).
pub(super) fn routes(root: &str) -> Router<Ctx> {
    let p = |s: &str| format!("{root}{s}");
    Router::new()
        .route(&p(""), get(home))
        .route(&p("/"), get(home))
        .route(&p("/minion.js"), get(script))
        .route(&p("/minion.svg"), get(page_icon))
        .route(&p("/helper"), post(helper))
        .route(&p("/install"), get(install))
        .route(&p("/install/browse"), get(browse))
        .route(&p("/install/library"), get(library))
        .route(&p("/install/pkg"), get(package))
        .route(&p("/install/add"), post(install_add))
        .route(&p("/queue"), get(queue_page))
        .route(&p("/queue.json"), get(queue_json))
        .route(&p("/queue/act"), post(queue_act))
        .route(&p("/queue/reinstall"), get(reinstall_ask).post(reinstall))
        .route(&p("/queue/clear"), post(queue_clear))
        .route(&p("/uploads/stop"), post(upload_stop))
        .route(&p("/collection"), get(collection))
        .route(&p("/collection/install"), post(collection_install))
        .route(&p("/icon/cover"), get(icon_cover))
        .route(&p("/games"), get(games))
        .route(&p("/games/uninstall"), get(uninstall_ask).post(uninstall))
        .route(&p("/icon/game"), get(icon_game))
        .route(&p("/icon/pkg"), get(icon_pkg))
        .route(&p("/cheats"), get(cheats))
        .route(&p("/cheats/add"), post(cheats_add))
        .route(
            &p("/cheats/remove"),
            get(cheats_remove_ask).post(cheats_remove),
        )
        .route(&p("/payloads"), get(payloads))
        .route(&p("/payloads/get"), post(payload_get))
        .route(&p("/payloads/send"), get(payload_ask).post(payload_send))
        .route(&p("/saves"), get(saves))
        .route(&p("/saves/backup"), post(saves_backup))
        .route(&p("/saves/restore"), get(restore_ask).post(restore))
        .route(&p("/power"), get(power))
        .route(&p("/power/confirm"), get(power_ask))
        .route(&p("/power/do"), post(power_do))
        .route(&p("/power/fan"), get(fan_ask).post(fan_set))
        .route(&p("/power/eject"), get(eject_ask).post(eject))
        .route(&p("/cleanup"), get(cleanup))
        .route(&p("/cleanup/scan"), post(cleanup_scan))
        .route(&p("/cleanup/delete"), get(cleanup_ask).post(cleanup_delete))
        .route(&p("/queue/stop"), get(stop_ask).post(stop_install))
        .route(&p("/language"), get(language).post(language_set))
}

// ---------------------------------------------------------------------------------------------
// One request's page

pub(super) struct Pg {
    pub lang: &'static str,
    pub root: String,
    sid: String,
    new_sid: bool,
    pub console: Option<String>,
    m: Arc<Minion>,
    api: Option<axum::Router>,
}

impl Pg {
    fn new(ctx: &Ctx, peer: SocketAddr, headers: &HeaderMap) -> Pg {
        let m = ctx.minion.clone();
        let settings = m.settings();
        let lang = cookie(headers, LANG)
            .and_then(|c| strings::known(&c))
            .or_else(|| strings::known(&settings.lang))
            .or_else(|| {
                headers
                    .get(header::ACCEPT_LANGUAGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(strings::from_accept_language)
            })
            .unwrap_or("en");
        let (sid, new_sid) = match cookie(headers, SID)
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            Some(s) => (s, false),
            None => (Minion::new_sid(), true),
        };
        Pg {
            lang,
            root: format!("{}{}", m.base(), super::PREFIX),
            sid,
            new_sid,
            console: m.console_for(peer.ip()),
            api: m.api(),
            m,
        }
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            lang: self.lang,
            root: &self.root,
        }
    }

    fn t(&self, key: &str) -> String {
        self.frame().t(key)
    }

    fn tf(&self, key: &str, vars: &[(&str, &str)]) -> String {
        self.frame().tf(key, vars)
    }

    fn href(&self, path: &str) -> String {
        self.frame().href(path)
    }

    /// The raw (unescaped) address of a page, for a form's action.
    fn action(&self, path: &str) -> String {
        format!("{}{path}", self.root)
    }

    fn token(&self) -> String {
        self.m.token(&self.sid)
    }

    fn cookie_path(&self) -> String {
        self.root.clone()
    }

    fn html(&self, status: StatusCode, text: String) -> Response {
        let mut r = (
            status,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            text,
        )
            .into_response();
        if self.new_sid {
            let c = format!(
                "{SID}={}; Path={}; HttpOnly; SameSite=Strict",
                self.sid,
                self.cookie_path()
            );
            if let Ok(v) = HeaderValue::from_str(&c) {
                r.headers_mut().append(header::SET_COOKIE, v);
            }
        }
        r
    }

    fn page(&self, nav: Nav, title: &str, body: &str) -> Response {
        self.html(StatusCode::OK, self.frame().page(nav, title, body, None))
    }

    fn page_polled(&self, nav: Nav, title: &str, body: &str, sig: &str) -> Response {
        self.html(
            StatusCode::OK,
            self.frame()
                .page(nav, title, body, Some(("/queue.json", sig))),
        )
    }

    /// A page with one message and a way back.
    fn result(&self, nav: Nav, kind: &str, text: &str, back: &str) -> Response {
        let body = format!(
            "{}{}",
            note(kind, text),
            link_button(&self.href(back), &strings::tr(self.lang, "minion_back"), "")
        );
        self.page(nav, &strings::tr(self.lang, nav.key()), &body)
    }

    fn failed(&self, nav: Nav, f: &Fail, back: &str) -> Response {
        self.result(nav, "bad", &self.fail_text(f), back)
    }

    fn fail_text(&self, f: &Fail) -> String {
        self.tf("minion_error", &[("error", &f.message)])
    }

    fn no_console(&self, nav: Nav) -> Response {
        let body = note("warn", &self.t("minion_no_console"));
        self.page(nav, &strings::tr(self.lang, nav.key()), &body)
    }

    /// A POST carries the session's token: else the page that sent it is out of date (or not
    /// ours), and nothing is done.
    fn check(&self, form: &HashMap<String, String>) -> Result<(), Box<Response>> {
        let t = form.get("t").map(String::as_str).unwrap_or("");
        if !self.new_sid && self.m.token_ok(&self.sid, t) {
            return Ok(());
        }
        ps4upload_core::clog!(
            Warn,
            "minion",
            "a form without its page's token was refused"
        );
        let body = format!(
            "{}{}",
            note("bad", &self.t("minion_stale")),
            link_button(&self.href(""), &strings::tr(self.lang, "minion_back"), "")
        );
        Err(Box::new(self.html(
            StatusCode::FORBIDDEN,
            self.frame().page(
                Nav::Home,
                &strings::tr(self.lang, "minion_title"),
                &body,
                None,
            ),
        )))
    }

    fn get(
        &self,
        uri: impl Into<String>,
    ) -> impl std::future::Future<Output = Result<Value, Fail>> + '_ {
        let uri = uri.into();
        async move {
            match &self.api {
                Some(api) => call_json(api, Method::GET, &uri, None).await,
                None => Err(not_ready()),
            }
        }
    }

    fn post(
        &self,
        uri: impl Into<String>,
        body: Value,
    ) -> impl std::future::Future<Output = Result<Value, Fail>> + '_ {
        let uri = uri.into();
        async move {
            match &self.api {
                Some(api) => call_json(api, Method::POST, &uri, Some(&body)).await,
                None => Err(not_ready()),
            }
        }
    }

    fn redirect(&self, path: &str) -> Response {
        let mut r = (StatusCode::SEE_OTHER, [(header::CACHE_CONTROL, "no-store")]).into_response();
        if let Ok(v) = HeaderValue::from_str(&self.action(path)) {
            r.headers_mut().insert(header::LOCATION, v);
        }
        r
    }

    /// Whether `src` is something Minion may install or read: a package on a saved network
    /// source, at an http(s) link, in a Library folder, or made by this engine.
    async fn src_ok(&self, src: &str) -> bool {
        let src = src.trim();
        if src.is_empty() || src.contains('\0') {
            return false;
        }
        if crate::link::is_link(src) {
            return true;
        }
        if crate::sources::path::is_remote(src) {
            // (A package in parts is put together only on a drive of this computer.)
            return src.to_ascii_lowercase().ends_with(".pkg")
                && !src.split('/').any(|s| s == "..");
        }
        if !crate::split_pkg::is_package_name(src) {
            return false;
        }
        if self.in_library(src).await {
            return true;
        }
        self.made_here()
            .await
            .iter()
            .any(|(out, _)| Path::new(out) == Path::new(src))
    }

    /// `path` is one of the Library folders or inside one (never through `..`).
    async fn in_library(&self, path: &str) -> bool {
        let p = Path::new(path);
        if !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        self.library_folders()
            .await
            .iter()
            .filter(|l| Path::new(l).is_absolute())
            .any(|l| p.starts_with(l))
    }

    /// The app's Library folders and the folders the Collection watches, each once.
    async fn library_folders(&self) -> Vec<String> {
        let mut out = self.m.settings().library;
        if let Ok(v) = self.get("/api/collection/settings").await {
            for f in arr(&v["folders"]) {
                if let Some(f) = f.as_str() {
                    if !out.iter().any(|x| x == f) {
                        out.push(f.to_string());
                    }
                }
            }
        }
        out
    }

    /// Packages this engine made: (output path, title).
    async fn made_here(&self) -> Vec<(String, String)> {
        let Ok(v) = self.get("/api/fpkg/builds").await else {
            return Vec::new();
        };
        arr(&v["builds"])
            .iter()
            .filter(|b| s(b, "state") == "done" && !s(b, "output").is_empty())
            .map(|b| (s(b, "output"), s(b, "title")))
            .collect()
    }

    /// The installed games, by title ID (empty when the PS4 cannot be read).
    async fn game_names(&self, console: &str) -> HashMap<String, String> {
        match self
            .get(&format!("/api/ps4/games?addr={}", enc(console)))
            .await
        {
            Ok(v) => arr(&v["games"])
                .iter()
                .map(|g| (s(g, "title_id"), s(g, "name")))
                .collect(),
            Err(_) => HashMap::new(),
        }
    }
}

/// `r`, noted for the app's Activity.
fn noted<T>(
    pg: &Pg,
    kind: &'static str,
    label: &str,
    addr: &str,
    r: Result<T, Fail>,
) -> Result<T, Fail> {
    pg.m.note(
        kind,
        label,
        addr,
        r.as_ref().err().map(|f| f.message.as_str()),
    );
    r
}

fn not_ready() -> Fail {
    Fail {
        reason: "internal".into(),
        message: "the engine is not ready".into(),
    }
}

fn arr(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// A field as text (a number too); "" when absent.
fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn n(v: &Value, k: &str) -> u64 {
    match v.get(k) {
        Some(Value::Number(x)) => x.as_u64().unwrap_or(0),
        Some(Value::String(x)) => x.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn file_name(p: &str) -> String {
    p.trim_end_matches('/')
        .rsplit(['/', '\\'])
        .next()
        .map(crate::sources::path::decode_rel)
        .unwrap_or_default()
}

fn field<'a>(m: &'a HashMap<String, String>, k: &str) -> &'a str {
    m.get(k).map(String::as_str).unwrap_or("").trim()
}

macro_rules! pg {
    ($ctx:expr, $peer:expr, $headers:expr) => {
        Pg::new(&$ctx, $peer, &$headers)
    };
}

macro_rules! need_console {
    ($pg:expr, $nav:expr) => {
        match $pg.console.clone() {
            Some(c) => c,
            None => return $pg.no_console($nav),
        }
    };
}

macro_rules! checked {
    ($pg:expr, $form:expr) => {
        if let Err(r) = $pg.check(&$form) {
            return *r;
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Home and the helper

async fn script() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        super::html::JS,
    )
        .into_response()
}

async fn page_icon() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        super::html::ICON,
    )
        .into_response()
}

/// A button of a row: (form action path, fields, label key, class).
pub(super) type RowAction = (
    &'static str,
    Vec<(&'static str, String)>,
    &'static str,
    &'static str,
);

/// One line of what is going on: an item of the engine's queue (`q-<id>`) or an upload given to
/// the engine directly (`t-<id>`).
pub(super) struct Activity {
    pub id: String,
    pub name: String,
    pub text: String,
    pub percent: u64,
    pub active: bool,
    pub progress: bool,
    /// The buttons it offers: (form action path, fields, label key, class).
    pub actions: Vec<RowAction>,
}

fn queue_text(pg: &Pg, i: &Value) -> (String, u64, bool) {
    let lang = pg.lang;
    let p = &i["progress"];
    let status = s(i, "status");
    let phase = s(i, "phase");
    let pct = if phase == "uploading" {
        percent(n(p, "bytes_done"), n(p, "bytes_total"))
    } else {
        percent(n(p, "transferred"), n(p, "length"))
    };
    let pc = pct.to_string();
    let install = s(i, "kind") != "upload" && s(i, "kind") != "archive";
    let text = match (status.as_str(), phase.as_str()) {
        ("queued", _) => strings::tr(lang, "minion_queue_waiting"),
        ("running", "uploading") => {
            strings::trf(lang, "minion_queue_uploading", &[("percent", &pc)])
        }
        ("running", "uninstalling") => strings::tr(lang, "minion_queue_uninstalling"),
        ("running", "installing") => {
            strings::trf(lang, "minion_queue_installing", &[("percent", &pc)])
        }
        ("running", _) => strings::tr(lang, "minion_queue_starting"),
        ("paused", _) => strings::tr(lang, "minion_queue_paused"),
        ("done", _) if install => strings::tr(lang, "minion_queue_done"),
        ("done", _) => strings::tr(lang, "minion_upload_done"),
        ("cancelled", _) => strings::tr(lang, "minion_queue_cancelled"),
        ("interrupted", _) => strings::tr(lang, "minion_queue_interrupted"),
        _ if s(i, "code") == "already_installed" => strings::tr(lang, "minion_queue_already"),
        _ => strings::trf(lang, "minion_queue_failed", &[("error", &s(i, "error"))]),
    };
    let bar = status == "running" && matches!(phase.as_str(), "uploading" | "installing");
    (text, pct, bar)
}

/// The buttons of a queue item, as the app offers them.
fn queue_actions(i: &Value) -> Vec<RowAction> {
    let id = s(i, "id");
    let op = |o: &str| vec![("id", id.clone()), ("op", o.to_string())];
    let upload = matches!(s(i, "kind").as_str(), "upload" | "archive");
    let mut out = Vec::new();
    match s(i, "status").as_str() {
        "queued" => {
            out.push(("/queue/act", op("pause"), "minion_queue_pause", "alt"));
            if i.get("position").and_then(Value::as_u64).unwrap_or(0) > 0 {
                out.push(("/queue/act", op("up"), "minion_queue_up", "alt"));
            }
            out.push(("/queue/act", op("down"), "minion_queue_down", "alt"));
            out.push(("/queue/act", op("remove"), "minion_queue_remove", "alt"));
        }
        "running" if upload => out.push(("/queue/act", op("pause"), "minion_queue_pause", "alt")),
        "running" if stoppable(i) => out.push((
            "/queue/stop",
            vec![("id", id.clone())],
            "install_cancel",
            "bad",
        )),
        "running" => {}
        "paused" => {
            out.push(("/queue/act", op("resume"), "minion_queue_resume", ""));
            out.push(("/queue/act", op("remove"), "minion_queue_remove", "alt"));
        }
        "done" => out.push(("/queue/act", op("remove"), "minion_queue_remove", "alt")),
        _ => {
            if s(i, "code") == "already_installed" {
                out.push((
                    "/queue/reinstall",
                    vec![("id", id.clone())],
                    "minion_queue_reinstall",
                    "bad",
                ));
            } else {
                out.push(("/queue/act", op("resume"), "minion_queue_resume", ""));
            }
            let label = if matches!(s(i, "status").as_str(), "failed" | "interrupted") {
                "dismiss"
            } else {
                "minion_queue_remove"
            };
            out.push(("/queue/act", op("remove"), label, "alt"));
        }
    }
    out
}

/// The PS4's line of the engine's queue: its items and whether it waits for the PS4.
async fn queue_of(pg: &Pg, console: &str) -> (Vec<Value>, bool) {
    match pg.get(format!("/api/queue?console={}", enc(console))).await {
        Ok(v) => {
            let waits = arr(&v["consoles"])
                .iter()
                .any(|c| s(c, "waiting_for") == "console");
            (arr(&v["items"]), waits)
        }
        Err(_) => (Vec::new(), false),
    }
}

/// The queue's items and the uploads given to the engine directly for `console`, and a signature
/// that changes when a row comes, goes or changes state (the script then reloads the page).
async fn activity(pg: &Pg, console: &str) -> (Vec<Activity>, String, bool) {
    let mut out = Vec::new();
    let mut sig = String::new();
    let ((items, waits), transfers) = tokio::join!(queue_of(pg, console), pg.get("/api/transfers"));
    let mut jobs = Vec::new();
    for i in &items {
        let status = s(i, "status");
        sig.push_str(&format!("q{}{}{};", s(i, "id"), status, s(i, "phase")));
        // An upload's job is its transfer (listed once, here); an install's is a PS4 task.
        if matches!(s(i, "kind").as_str(), "upload" | "archive") {
            jobs.push(s(i, "job"));
        }
        let (text, pct, progress) = queue_text(pg, i);
        let label = s(i, "label");
        out.push(Activity {
            id: format!("q-{}", s(i, "id")),
            name: if matches!(s(i, "kind").as_str(), "upload" | "archive") {
                strings::trf(pg.lang, "minion_queue_upload", &[("name", &label)])
            } else {
                label
            },
            text,
            percent: pct,
            active: matches!(status.as_str(), "queued" | "running"),
            progress,
            actions: queue_actions(i),
        });
    }
    if let Ok(v) = transfers {
        for t in arr(&v["transfers"])
            .iter()
            .filter(|t| s(t, "addr") == console && !jobs.contains(&s(t, "id")))
        {
            let state = s(t, "state");
            let pct = percent(n(t, "bytes_done"), n(t, "bytes_total"));
            let word = match state.as_str() {
                "queued" | "paused" => strings::tr(pg.lang, "minion_upload_queued"),
                "running" => strings::trf(
                    pg.lang,
                    "minion_upload_running",
                    &[("percent", &pct.to_string())],
                ),
                "done" => strings::tr(pg.lang, "minion_upload_done"),
                "cancelled" => strings::tr(pg.lang, "minion_upload_cancelled"),
                _ => strings::tr(pg.lang, "minion_upload_failed"),
            };
            let active = matches!(state.as_str(), "queued" | "running" | "paused");
            sig.push_str(&format!("t{}{};", s(t, "id"), state));
            out.push(Activity {
                id: format!("t-{}", s(t, "id")),
                name: file_name(&s(t, "src")),
                text: strings::trf(
                    pg.lang,
                    "minion_upload_line",
                    &[("dest", &s(t, "dest")), ("state", &word)],
                ),
                percent: pct,
                active,
                progress: state == "running",
                actions: if active {
                    vec![(
                        "/uploads/stop",
                        vec![("id", s(t, "id"))],
                        "minion_upload_stop",
                        "alt",
                    )]
                } else {
                    Vec::new()
                },
            });
        }
    }
    (out, sig, waits)
}

/// How long a failed install shows whatever the PS4 has: a failed Reinstall leaves the old copy
/// there, and its error must still be seen.
const FAILED_SHOWN_MS: u64 = 10 * 60 * 1000;
/// Failed installs looked up per page, and how long that may hold the page up.
const SETTLED_MAX: usize = 10;
const SETTLED_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether the PS4 has `p` (a package as the library reads it, compared with the PS4) or newer.
fn on_console(p: &Value) -> bool {
    match s(p, "kind").as_str() {
        "addon" => s(p, "on_ps4") == "installed",
        "game" | "update" => same_version(p) || newer_there(p),
        _ => false,
    }
}

fn newer_there(p: &Value) -> bool {
    crate::library::cmp_version(&s(p, "installed_version"), &s(p, "version"))
        == Some(std::cmp::Ordering::Greater)
}

/// The exact version of this game or update is on the PS4, or this add-on is.
fn same_version(p: &Value) -> bool {
    if s(p, "kind") == "addon" {
        return s(p, "on_ps4") == "installed";
    }
    matches!(s(p, "kind").as_str(), "game" | "update")
        && crate::library::cmp_version(&s(p, "installed_version"), &s(p, "version"))
            == Some(std::cmp::Ordering::Equal)
}

/// Takes out the failed installs that no longer matter: the same package installed after all, or
/// the PS4 has that version (or a newer one) now. They stay in the queue, for the app.
async fn hide_settled(pg: &Pg, console: &str, acts: &mut Vec<Activity>) {
    let items = queue_of(pg, console).await.0;
    let src = |i: &Value| s(&i["request"], "src");
    let ended = |i: &Value| n(i, "finished_at_ms");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut gone = Vec::new();
    let mut ask = Vec::new();
    for i in &items {
        // "Already installed" is no error, and its row offers to install it again.
        if s(i, "kind") != "install"
            || !matches!(s(i, "status").as_str(), "failed" | "interrupted")
            || s(i, "code") == "already_installed"
            || src(i).is_empty()
        {
            continue;
        }
        let again = items
            .iter()
            .any(|d| s(d, "status") == "done" && src(d) == src(i) && ended(d) >= ended(i));
        if again {
            gone.push(format!("q-{}", s(i, "id")));
        } else if now.saturating_sub(ended(i)) > FAILED_SHOWN_MS && ask.len() < SETTLED_MAX {
            ask.push(i);
        }
    }
    let look = async {
        for i in ask {
            let p = pg
                .get(&format!(
                    "/api/library/package?path={}&addr={}",
                    enc(&src(i)),
                    enc(console)
                ))
                .await;
            if p.is_ok_and(|p| on_console(&p)) {
                gone.push(format!("q-{}", s(i, "id")));
            }
        }
    };
    // A package on a server that is away must not hold the page up.
    let _ = tokio::time::timeout(SETTLED_WAIT, look).await;
    acts.retain(|a| !gone.contains(&a.id));
}

fn activity_row(pg: &Pg, a: &Activity, buttons: bool) -> String {
    let mut row = format!(
        "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\" id=\"s-{}\">{}</div>{}</div>",
        esc(&a.name),
        esc(&a.id),
        esc(&a.text),
        if a.progress { bar(&a.id, a.percent) } else { String::new() }
    );
    if buttons {
        let token = pg.token();
        for (path, fields, label, class) in &a.actions {
            let f: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
            if *path == "/queue/reinstall" || *path == "/queue/stop" {
                row.push_str(&link_button(
                    &pg.href(&format!("{path}?id={}", enc(&fields[0].1))),
                    &strings::tr(pg.lang, label),
                    class,
                ));
            } else {
                row.push_str(&post_button(
                    &pg.action(path),
                    &token,
                    &f,
                    &strings::tr(pg.lang, label),
                    class,
                ));
            }
        }
    }
    row.push_str("</div>");
    row
}

async fn home(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Home);
    let a = enc(&c);
    let (status, vols, temps, (mut acts, sig, _)) = tokio::join!(
        pg.get(&format!("/api/ps4/status?addr={a}")),
        pg.get(&format!("/api/ps4/volumes?addr={a}")),
        pg.get(&format!("/api/ps4/temps?addr={a}")),
        activity(&pg, &c),
    );
    hide_settled(&pg, &c, &mut acts).await;
    let name = match pg.m.cached_name(&c) {
        Some(n) => n,
        None => {
            let found = pg
                .get("/api/consoles/discover?timeout_ms=800")
                .await
                .ok()
                .and_then(|v| {
                    arr(&v["consoles"])
                        .into_iter()
                        .find(|x| s(x, "addr") == c)
                        .map(|x| s(&x, "name"))
                })
                .unwrap_or_default();
            pg.m.keep_name(&c, &found);
            found
        }
    };

    let mut b = String::new();
    // The PS4.
    b.push_str("<div class=\"card\">");
    b.push_str(&format!(
        "<h2>{}</h2><p>{}</p>",
        if name.is_empty() {
            pg.t("minion_home_ps4")
        } else {
            esc(&name)
        },
        pg.tf("minion_home_address", &[("addr", &c)])
    ));
    match &status {
        Ok(st) => {
            let fw = s(st, "firmware");
            if !fw.is_empty() {
                b.push_str(&format!(
                    "<p>{}</p>",
                    pg.tf("minion_home_firmware", &[("firmware", &fw)])
                ));
            }
            b.push_str(&format!(
                "<p class=\"state-ok\">{}</p>",
                pg.tf("minion_home_helper_ok", &[("version", &s(st, "version"))])
            ));
        }
        Err(_) => {
            b.push_str(&note("warn", &pg.t("minion_home_helper_down")));
            b.push_str(&post_button(
                &pg.action("/helper"),
                &pg.token(),
                &[],
                &strings::tr(pg.lang, "minion_home_send_helper"),
                "",
            ));
        }
    }
    b.push_str("</div>");
    // Drives.
    if let Ok(v) = &vols {
        let list = arr(&v["volumes"]);
        if !list.is_empty() {
            b.push_str(&format!("<h2>{}</h2>", pg.t("minion_home_drives")));
            for d in list {
                let (free, total) = (n(&d, "free"), n(&d, "total"));
                b.push_str(&format!(
                    "<div class=\"card\"><div class=\"name\">{}</div><div class=\"muted\">{}</div>{}</div>",
                    esc(&s(&d, "path")),
                    pg.tf(
                        "minion_home_drive_free",
                        &[("free", &size_text(free)), ("total", &size_text(total))]
                    ),
                    bar("", percent(total.saturating_sub(free), total))
                ));
            }
        }
    }
    // Temperatures.
    if let Ok(t) = &temps {
        let mut parts = Vec::new();
        for (k, key) in [
            ("cpu", "minion_home_temp_cpu"),
            ("soc", "minion_home_temp_soc"),
        ] {
            if let Some(d) = t.get(k).and_then(Value::as_i64) {
                parts.push(pg.tf(key, &[("degrees", &d.to_string())]));
            }
        }
        if !parts.is_empty() {
            b.push_str(&format!(
                "<h2>{}</h2><div class=\"card\">{}</div>",
                pg.t("minion_home_temps"),
                parts.join(" · ")
            ));
        }
    }
    // What runs, and what finished.
    b.push_str(&format!("<h2>{}</h2>", pg.t("minion_home_jobs")));
    let running: Vec<&Activity> = acts.iter().filter(|a| a.active).collect();
    if running.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_home_no_jobs")
        ));
    }
    for a in running {
        b.push_str(&activity_row(&pg, a, false));
    }
    b.push_str(&format!("<h2>{}</h2>", pg.t("minion_home_recent")));
    let done: Vec<&Activity> = acts.iter().filter(|a| !a.active).rev().take(6).collect();
    if done.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_home_no_recent")
        ));
    }
    for a in done {
        b.push_str(&activity_row(&pg, a, false));
    }
    let title = strings::tr(pg.lang, "minion_title");
    pg.page_polled(Nav::Home, &title, &b, &sig)
}

async fn helper(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Home);
    let r = match &pg.api {
        Some(api) => {
            let r = call(
                api,
                Method::POST,
                &format!("/api/payload/send?host={}", enc(&c)),
                None,
            )
            .await;
            if r.status.is_success() {
                Ok(())
            } else {
                Err(r.json()["error"].as_str().unwrap_or("").to_string())
            }
        }
        None => Err(not_ready().message),
    };
    pg.m.note(
        "helper",
        "PS4Upload helper",
        &c,
        r.as_ref().err().map(String::as_str),
    );
    match r {
        Ok(()) => pg.result(Nav::Home, "ok", &pg.t("minion_home_helper_sent"), ""),
        Err(e) => pg.result(
            Nav::Home,
            "bad",
            &pg.tf("minion_error", &[("error", &e)]),
            "",
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// Install

async fn install(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Install);
    let mut b = format!("<p>{}</p>", pg.t("minion_install_intro"));

    b.push_str(&format!("<h2>{}</h2>", pg.t("minion_install_sources")));
    match pg.get("/api/sources").await {
        Ok(v) if !arr(&v["sources"]).is_empty() => {
            for src in arr(&v["sources"]) {
                let id = s(&src, "id");
                // A cloud drive has no address: its service's name says where it is.
                let cloud = crate::sources::cloud::Service::ALL
                    .into_iter()
                    .find(|c| c.id() == s(&src, "protocol"));
                let where_ = match cloud {
                    Some(service) => service.name().to_string(),
                    None => format!("{}://{}", s(&src, "protocol"), s(&src, "host")),
                };
                b.push_str(&format!(
                    "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{}</div></div>{}</div>",
                    esc(&s(&src, "name")),
                    esc(&where_),
                    link_button(
                        &pg.href(&format!("/install/browse?path={}", enc(&format!("remote://{id}/")))),
                        &strings::tr(pg.lang, "minion_install_open"),
                        ""
                    )
                ));
            }
        }
        Ok(_) => b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_install_no_sources")
        )),
        Err(f) => b.push_str(&note("bad", &pg.fail_text(&f))),
    }

    b.push_str(&format!("<h2>{}</h2>", pg.t("minion_install_library")));
    let lib = pg.library_folders().await;
    if lib.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_install_no_library")
        ));
    }
    for dir in &lib {
        b.push_str(&format!(
            "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div></div>{}</div>",
            esc(dir),
            link_button(
                &pg.href(&format!("/install/library?dir={}", enc(dir))),
                &strings::tr(pg.lang, "minion_install_open"),
                ""
            )
        ));
    }

    let made = pg.made_here().await;
    if !made.is_empty() {
        b.push_str(&format!("<h2>{}</h2>", pg.t("minion_install_made")));
        for (out, title) in made.iter().take(LIST_MAX) {
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{}</div></div>{}</div>",
                esc(if title.is_empty() { out } else { title }),
                esc(&file_name(out)),
                link_button(
                    &pg.href(&format!("/install/pkg?src={}", enc(out))),
                    &strings::tr(pg.lang, "minion_install_details"),
                    ""
                )
            ));
        }
    }

    b.push_str(&format!(
        "<h2>{}</h2><div class=\"card\"><p class=\"muted\">{}</p><form class=\"block\" method=\"get\" action=\"{}\"><input type=\"hidden\" name=\"t\" value=\"{}\"><label>{}<input type=\"url\" name=\"src\" placeholder=\"https://\"></label><button type=\"submit\">{}</button></form></div>",
        pg.t("minion_install_link"),
        pg.t("minion_install_link_hint"),
        esc(&pg.action("/install/pkg")),
        esc(&pg.token()),
        pg.t("minion_install_link_label"),
        pg.t("minion_install_link_go"),
    ));
    let title = strings::tr(pg.lang, "minion_nav_install");
    pg.page(Nav::Install, &title, &b)
}

fn kind_key(kind: &str) -> &'static str {
    match kind {
        "game" => "minion_pkg_kind_game",
        "update" => "minion_pkg_kind_update",
        "addon" => "minion_pkg_kind_addon",
        _ => "minion_pkg_kind_other",
    }
}

async fn browse(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Install);
    let path = field(&q, "path").to_string();
    if !crate::sources::path::is_remote(&path) || path.split('/').any(|x| x == "..") {
        return pg.result(
            Nav::Install,
            "bad",
            &pg.tf("minion_error", &[("error", "not a network server folder")]),
            "/install",
        );
    }
    let mut body = json!({ "path": path });
    if !field(&q, "cursor").is_empty() {
        body["cursor"] = json!(field(&q, "cursor"));
    }
    let v = match pg.post("/api/sources/browse", body).await {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Install, &f, "/install"),
    };
    let base = path.trim_end_matches('/').to_string();
    // The folder above: one segment less, never above the server's own root.
    let rest = base.strip_prefix("remote://").unwrap_or("");
    let mut b = format!(
        "<p class=\"muted\">{}</p>",
        esc(&crate::sources::path::decode_rel(rest))
    );
    let up = if rest.contains('/') {
        let parent = &base[..base.rfind('/').unwrap_or(base.len())];
        let parent = if parent.matches('/').count() <= 2 {
            format!("{parent}/")
        } else {
            parent.to_string()
        };
        format!("/install/browse?path={}", enc(&parent))
    } else {
        "/install".to_string()
    };
    b.push_str(&link_button(
        &pg.href(&up),
        &strings::tr(pg.lang, "minion_install_up"),
        "alt",
    ));
    let entries = arr(&v["entries"]);
    let mut shown = 0;
    for e in entries.iter().take(LIST_MAX) {
        let name = s(e, "name");
        let child = format!("{base}/{}", crate::sources::path::encode_segment(&name));
        let is_dir = e.get("is_dir").and_then(Value::as_bool).unwrap_or(false);
        if is_dir {
            shown += 1;
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}/</div></div>{}</div>",
                esc(&name),
                link_button(&pg.href(&format!("/install/browse?path={}", enc(&child))), &strings::tr(pg.lang, "minion_install_open"), "")
            ));
        } else if name.to_ascii_lowercase().ends_with(".pkg") {
            shown += 1;
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{}</div></div>{}</div>",
                esc(&name),
                esc(&size_text(n(e, "size"))),
                link_button(&pg.href(&format!("/install/pkg?src={}", enc(&child))), &strings::tr(pg.lang, "minion_install_details"), "")
            ));
        }
    }
    if shown == 0 {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_install_empty")
        ));
    }
    let next = s(&v, "next_cursor");
    if !next.is_empty() {
        b.push_str(&link_button(
            &pg.href(&format!(
                "/install/browse?path={}&cursor={}",
                enc(&path),
                enc(&next)
            )),
            &strings::tr(pg.lang, "minion_install_open"),
            "alt",
        ));
    }
    let title = file_name(&base);
    pg.page(
        Nav::Install,
        if title.is_empty() { "/" } else { &title },
        &b,
    )
}

async fn library(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Install);
    let dir = field(&q, "dir").to_string();
    let listed = pg.library_folders().await.contains(&dir);
    if !(listed || pg.in_library(&dir).await) {
        return pg.result(
            Nav::Install,
            "bad",
            &pg.tf("minion_error", &[("error", "not a game folder")]),
            "/install",
        );
    }
    let v = match pg
        .get(&format!(
            "/api/library/scan?dir={}&addr={}",
            enc(&dir),
            enc(&c)
        ))
        .await
    {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Install, &f, "/install"),
    };
    let mut b = link_button(
        &pg.href("/install"),
        &strings::tr(pg.lang, "minion_back"),
        "alt",
    );
    let pkgs = arr(&v["packages"]);
    if pkgs.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_install_empty")
        ));
    }
    for p in pkgs.iter().take(LIST_MAX) {
        b.push_str(&package_row(&pg, p));
    }
    if pkgs.len() > LIST_MAX || v.get("truncated").and_then(Value::as_bool).unwrap_or(false) {
        b.push_str(&note(
            "warn",
            &pg.tf(
                "minion_install_truncated",
                &[("count", &LIST_MAX.min(pkgs.len()).to_string())],
            ),
        ));
    }
    pg.page(Nav::Install, &dir, &b)
}

fn package_row(pg: &Pg, p: &Value) -> String {
    let path = s(p, "path");
    let icon = if p.get("has_icon").and_then(Value::as_bool).unwrap_or(false) {
        format!(
            "<img class=\"icon\" alt=\"\" src=\"{}\">",
            pg.href(&format!("/icon/pkg?src={}", enc(&path)))
        )
    } else {
        "<div class=\"icon\"></div>".to_string()
    };
    let title = s(p, "title");
    let mut facts = vec![strings::tr(pg.lang, kind_key(&s(p, "kind")))];
    if !s(p, "version").is_empty() {
        facts.push(strings::trf(
            pg.lang,
            "minion_pkg_version",
            &[("version", &s(p, "version"))],
        ));
    }
    facts.push(size_text(n(p, "size")));
    format!(
        "<div class=\"row\">{icon}<div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{}</div></div>{}</div>",
        esc(if title.is_empty() { &path } else { &title }),
        esc(&facts.join(" · ")),
        link_button(&pg.href(&format!("/install/pkg?src={}", enc(&path))), &strings::tr(pg.lang, "minion_install_details"), "")
    )
}

fn check_line(pg: &Pg, c: &Value, why: &str) -> String {
    let name = s(c, "check");
    let state = s(c, "state");
    let key = match name.as_str() {
        "package" => "minion_check_package",
        "space" => "minion_check_space",
        "firmware" => "minion_check_firmware",
        "installed" => "minion_check_installed",
        "base_game" => "minion_check_base_game",
        _ => "minion_unknown",
    };
    let state_word = match state.as_str() {
        "ok" => pg.t("minion_check_ok"),
        "warn" => pg.t("minion_check_warn"),
        _ => pg.t("minion_check_unknown"),
    };
    let detail = match (name.as_str(), state.as_str()) {
        ("package", "warn") if !why.is_empty() => {
            pg.tf("minion_check_bad_package", &[("why", why)])
        }
        ("space", _) if c.get("free").is_some() => pg.tf(
            "minion_check_space_line",
            &[
                ("need", &size_text(n(c, "need_total"))),
                ("free", &size_text(n(c, "free"))),
            ],
        ),
        ("firmware", _) if !s(c, "required").is_empty() && !s(c, "firmware").is_empty() => pg.tf(
            "minion_check_firmware_line",
            &[
                ("required", &s(c, "required")),
                ("firmware", &s(c, "firmware")),
            ],
        ),
        ("installed", "warn") => pg.tf(
            "minion_check_installed_line",
            &[("version", &s(c, "installed_version"))],
        ),
        ("base_game", "warn") => pg.t("minion_check_base_missing"),
        _ => String::new(),
    };
    let cls = match state.as_str() {
        "ok" => "state-ok",
        "warn" => "state-warn",
        _ => "state-unknown",
    };
    format!(
        "<li><span class=\"{cls}\">{}</span>: {}{}</li>",
        state_word,
        pg.t(key),
        if detail.is_empty() {
            String::new()
        } else {
            format!(" ({detail})")
        }
    )
}

async fn package(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Install);
    let src = field(&q, "src").to_string();
    if !pg.src_ok(&src).await {
        return pg.result(
            Nav::Install,
            "bad",
            &pg.tf(
                "minion_error",
                &[("error", "Minion can't install this file")],
            ),
            "/install",
        );
    }
    // Looking at a link makes this computer ask that address: only for the form on the Install
    // page (which carries the session's token), never for an address another site's page put in
    // an image or a link, which could name a device on this network.
    let link = crate::link::is_link(&src);
    if link {
        checked!(pg, q);
    }
    let (info, pre) = tokio::join!(
        pg.get(&format!(
            "/api/library/package?path={}&addr={}",
            enc(&src),
            enc(&c)
        )),
        pg.post(
            "/api/ps4/install/preflight",
            json!({ "addr": c, "paths": [src] })
        ),
    );
    let p = match info {
        Ok(p) => p,
        Err(f) => return pg.failed(Nav::Install, &f, "/install"),
    };
    let title = s(&p, "title");
    let mut b = String::new();
    b.push_str("<div class=\"row\">");
    if p.get("has_icon").and_then(Value::as_bool).unwrap_or(false) {
        let t = if link {
            format!("&t={}", enc(&pg.token()))
        } else {
            String::new()
        };
        b.push_str(&format!(
            "<img class=\"icon\" alt=\"\" src=\"{}\">",
            pg.href(&format!("/icon/pkg?src={}{t}", enc(&src)))
        ));
    }
    let mut facts = vec![strings::tr(pg.lang, kind_key(&s(&p, "kind")))];
    if !s(&p, "version").is_empty() {
        facts.push(strings::trf(
            pg.lang,
            "minion_pkg_version",
            &[("version", &s(&p, "version"))],
        ));
    }
    facts.push(strings::trf(
        pg.lang,
        "minion_pkg_size",
        &[("size", &size_text(n(&p, "size")))],
    ));
    let installed = s(&p, "installed_version");
    let on_ps4 = if installed.is_empty() {
        pg.t("minion_pkg_not_installed")
    } else {
        pg.tf("minion_pkg_installed", &[("version", &installed)])
    };
    b.push_str(&format!(
        "<div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div><div class=\"muted\">{}</div><div class=\"muted\">{on_ps4}</div></div></div>",
        esc(&title),
        esc(&s(&p, "title_id")),
        esc(&facts.join(" · ")),
        esc(&file_name(&src)),
    ));
    b.push_str(&format!("<h2>{}</h2>", pg.t("minion_preflight")));
    match pre {
        Ok(v) => {
            let item = arr(&v["items"]).into_iter().next().unwrap_or(Value::Null);
            let why = s(&item, "why");
            b.push_str("<div class=\"card\"><ul class=\"list\">");
            for c in arr(&item["checks"]) {
                b.push_str(&check_line(&pg, &c, &why));
            }
            b.push_str("</ul></div>");
            if !item.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                b.push_str(&note("warn", &pg.t("minion_preflight_warn")));
            }
        }
        Err(f) => b.push_str(&note("bad", &pg.fail_text(&f))),
    }
    let name = if title.is_empty() {
        file_name(&src)
    } else {
        title.clone()
    };
    b.push_str(&post_button(
        &pg.action("/install/add"),
        &pg.token(),
        &[("src", &src), ("name", &name)],
        // Already there in this very version: said on the button (the PS4 then asks to remove
        // the old copy first, on the queue page).
        &strings::tr(
            pg.lang,
            if same_version(&p) {
                "minion_pkg_reinstall"
            } else {
                "minion_install_button"
            },
        ),
        "",
    ));
    b.push_str(&link_button(
        &pg.href("/install"),
        &strings::tr(pg.lang, "minion_back"),
        "alt",
    ));
    pg.page(
        Nav::Install,
        if title.is_empty() { &src } else { &title },
        &b,
    )
}

/// Puts an install on the engine's queue for `console`: the same queue the app shows.
async fn enqueue_install(pg: &Pg, console: &str, src: &str, label: &str) -> Result<Value, Fail> {
    pg.post(
        "/api/queue",
        json!({ "addr": console, "kind": "install", "request": { "src": src }, "label": label }),
    )
    .await
}

async fn install_add(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Install);
    let src = field(&f, "src");
    if !pg.src_ok(src).await {
        return pg.result(
            Nav::Install,
            "bad",
            &pg.tf(
                "minion_error",
                &[("error", "Minion can't install this file")],
            ),
            "/install",
        );
    }
    let name = match field(&f, "name") {
        "" => file_name(src),
        n => n.chars().take(200).collect(),
    };
    match enqueue_install(&pg, &c, src, &name).await {
        Ok(_) => pg.redirect("/queue"),
        Err(e) => pg.failed(Nav::Install, &e, "/install"),
    }
}

// ---------------------------------------------------------------------------------------------
// Queue: the engine's, shared with the app

async fn queue_page(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Queue);
    let (mut acts, sig, waits) = activity(&pg, &c).await;
    hide_settled(&pg, &c, &mut acts).await;
    let mut b = format!(
        "<p class=\"muted\">{} {}</p>",
        pg.t("minion_queue_intro"),
        pg.t("minion_queue_shared")
    );
    if waits {
        b.push_str(&note("warn", &pg.t("minion_queue_wait_ps4")));
    }
    let queued: Vec<&Activity> = acts.iter().filter(|a| a.id.starts_with("q-")).collect();
    let uploads: Vec<&Activity> = acts.iter().filter(|a| a.id.starts_with("t-")).collect();
    if queued.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_queue_empty")
        ));
    }
    for a in &queued {
        b.push_str(&activity_row(&pg, a, true));
    }
    if queued.iter().any(|a| a.active && a.actions.is_empty()) {
        b.push_str(&note("", &pg.t("minion_queue_no_cancel")));
    }
    if queued.iter().any(|a| !a.active) {
        b.push_str(&post_button(
            &pg.action("/queue/clear"),
            &pg.token(),
            &[],
            &strings::tr(pg.lang, "minion_queue_clear"),
            "alt",
        ));
    }
    if !uploads.is_empty() {
        b.push_str(&format!("<h2>{}</h2>", pg.t("minion_queue_uploads")));
        for a in uploads.iter().rev().take(20) {
            b.push_str(&activity_row(&pg, a, true));
        }
    }
    let title = strings::tr(pg.lang, "minion_queue_title");
    pg.page_polled(Nav::Queue, &title, &b, &sig)
}

/// `{sig, items:[{id, text, percent}]}`: what the pages' script polls.
async fn queue_json(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let Some(c) = pg.console.clone() else {
        return axum::Json(json!({ "sig": "", "items": [] })).into_response();
    };
    let (acts, sig, _) = activity(&pg, &c).await;
    let items: Vec<Value> = acts
        .iter()
        .map(|a| json!({ "id": a.id, "text": a.text, "percent": a.percent }))
        .collect();
    (
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(json!({ "sig": sig, "items": items })),
    )
        .into_response()
}

/// A queue id as the engine makes them, safe in a route's path.
fn queue_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The queue item `id`, when it is this PS4's.
async fn queue_item(pg: &Pg, console: &str, id: &str) -> Option<Value> {
    if !queue_id_ok(id) {
        return None;
    }
    queue_of(pg, console)
        .await
        .0
        .into_iter()
        .find(|i| s(i, "id") == id)
}

async fn queue_act(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Queue);
    let id = field(&f, "id").to_string();
    let Some(item) = queue_item(&pg, &c, &id).await else {
        return pg.redirect("/queue");
    };
    let pos = item.get("position").and_then(Value::as_u64).unwrap_or(0);
    let r = match field(&f, "op") {
        "pause" => pg.post(format!("/api/queue/{id}/pause"), json!({})).await,
        "resume" => pg.post(format!("/api/queue/{id}/resume"), json!({})).await,
        "remove" => {
            pg.post(format!("/api/queue/{id}/remove"), json!({ "cancel": true }))
                .await
        }
        "up" => {
            pg.post(
                format!("/api/queue/{id}/move"),
                json!({ "position": pos.saturating_sub(1) }),
            )
            .await
        }
        "down" => {
            pg.post(
                format!("/api/queue/{id}/move"),
                json!({ "position": pos + 1 }),
            )
            .await
        }
        _ => return pg.redirect("/queue"),
    };
    match r {
        Ok(_) => pg.redirect("/queue"),
        Err(e) => pg.failed(Nav::Queue, &e, "/queue"),
    }
}

/// "Uninstall and install again" for an install the PS4 refused as already there: asks first.
async fn reinstall_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Queue);
    let id = field(&q, "id").to_string();
    let Some(item) = queue_item(&pg, &c, &id).await else {
        return pg.redirect("/queue");
    };
    let name = s(&item, "label");
    let b = format!(
        "{}{}{}",
        note(
            "warn",
            &pg.tf("minion_reinstall_confirm", &[("name", &name)])
        ),
        post_button(
            &pg.action("/queue/reinstall"),
            &pg.token(),
            &[("id", &id)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/queue"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(Nav::Queue, &name, &b)
}

async fn reinstall(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Queue);
    let id = field(&f, "id").to_string();
    if queue_item(&pg, &c, &id).await.is_none() {
        return pg.redirect("/queue");
    }
    match pg
        .post(
            format!("/api/queue/{id}/resume"),
            json!({ "reinstall": true }),
        )
        .await
    {
        Ok(_) => pg.redirect("/queue"),
        Err(e) => pg.failed(Nav::Queue, &e, "/queue"),
    }
}

/// Drops this PS4's finished items from the queue (done, or taken off).
async fn queue_clear(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Queue);
    for i in queue_of(&pg, &c).await.0 {
        let id = s(&i, "id");
        if matches!(s(&i, "status").as_str(), "done" | "cancelled") && queue_id_ok(&id) {
            let _ = pg.post(format!("/api/queue/{id}/remove"), json!({})).await;
        }
    }
    pg.redirect("/queue")
}

async fn upload_stop(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Queue);
    let id = field(&f, "id");
    // Only an upload to this PS4, named as the list names it.
    let ours = pg
        .get("/api/transfers")
        .await
        .map(|v| {
            arr(&v["transfers"])
                .iter()
                .any(|t| s(t, "id") == id && s(t, "addr") == c)
        })
        .unwrap_or(false);
    if ours && queue_id_ok(id) {
        if let Err(e) = pg
            .post(format!("/api/transfers/{id}/cancel"), json!({}))
            .await
        {
            return pg.failed(Nav::Queue, &e, "/queue");
        }
    }
    pg.redirect("/queue")
}

// ---------------------------------------------------------------------------------------------
// Collection: every game you have, and what to install next

fn coll_state_key(state: &str) -> &'static str {
    match state {
        "up_to_date" => "minion_coll_up_to_date",
        "update_available" => "minion_coll_update",
        "not_installed" => "minion_coll_not_installed",
        "needs_game" => "minion_coll_needs_game",
        "on_ps4_only" => "minion_coll_on_ps4_only",
        _ => "minion_unknown",
    }
}

async fn collection(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Collection);
    let v = match pg
        .get(format!("/api/collection/library?addr={}", enc(&c)))
        .await
    {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Collection, &f, ""),
    };
    let mut b = format!("<p class=\"muted\">{}</p>", pg.t("minion_coll_intro"));
    let ps4_error = s(&v, "ps4_error");
    if !ps4_error.is_empty() {
        b.push_str(&note(
            "warn",
            &pg.tf("minion_coll_ps4_error", &[("error", &ps4_error)]),
        ));
    }
    let mut titles = arr(&v["titles"]);
    // Games only: there is nothing to install for an app.
    titles.retain(|t| t["kind"] != "app");
    if titles.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_coll_empty")
        ));
    }
    // What has a next step first; the rest in the collection's order.
    titles.sort_by_key(|t| arr(&t["install_next"]).is_empty());
    let token = pg.token();
    for t in titles.iter().take(LIST_MAX) {
        let tid = s(t, "title_id");
        let mut facts = vec![strings::tr(pg.lang, coll_state_key(&s(t, "state")))];
        let installed = s(&t["installed"], "version");
        if !installed.is_empty() {
            facts.push(strings::trf(
                pg.lang,
                "minion_pkg_installed",
                &[("version", &installed)],
            ));
        }
        let newest = s(t, "newest_version");
        if !newest.is_empty() && newest != installed {
            facts.push(strings::trf(
                pg.lang,
                "minion_coll_newest",
                &[("version", &newest)],
            ));
        }
        let next = arr(&t["install_next"]);
        let action = if next.is_empty() || !crate::games::title_id_ok(&tid) {
            String::new()
        } else {
            post_button(
                &pg.action("/collection/install"),
                &token,
                &[("title_id", &tid)],
                &strings::trf(
                    pg.lang,
                    "minion_coll_install_next",
                    &[
                        ("count", &next.len().to_string()),
                        ("size", &size_text(n(t, "install_next_size"))),
                    ],
                ),
                "",
            )
        };
        b.push_str(&format!(
            "<div class=\"row\"><img class=\"icon\" alt=\"\" src=\"{}\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div></div>{action}</div>",
            pg.href(&format!("/icon/cover?title_id={}", enc(&tid))),
            esc(&s(t, "name")),
            esc(&tid),
            esc(&facts.join(" · ")),
        ));
    }
    if titles.len() > LIST_MAX {
        b.push_str(&note(
            "warn",
            &pg.tf(
                "minion_install_truncated",
                &[("count", &LIST_MAX.to_string())],
            ),
        ));
    }
    let title = strings::tr(pg.lang, "minion_nav_collection");
    pg.page(Nav::Collection, &title, &b)
}

/// Install next: what the collection says the PS4 lacks of a game, onto the queue in its order.
/// Only the collection's own list is used, never a path from the form.
async fn collection_install(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Collection);
    let tid = field(&f, "title_id").to_string();
    if !crate::games::title_id_ok(&tid) {
        return pg.result(
            Nav::Collection,
            "bad",
            &pg.tf("minion_error", &[("error", "not a title ID")]),
            "/collection",
        );
    }
    let t = match pg
        .get(format!("/api/collection/games/{tid}?addr={}", enc(&c)))
        .await
    {
        Ok(t) => t,
        Err(e) => return pg.failed(Nav::Collection, &e, "/collection"),
    };
    let name = s(&t, "name");
    let next: Vec<String> = arr(&t["install_next"])
        .iter()
        .filter_map(|p| p.as_str().map(str::to_string))
        .collect();
    for path in &next {
        if let Err(e) = enqueue_install(&pg, &c, path, &file_name(path)).await {
            return pg.failed(Nav::Collection, &e, "/collection");
        }
    }
    pg.result(
        Nav::Collection,
        "ok",
        &pg.tf(
            "minion_coll_added",
            &[("name", &name), ("count", &next.len().to_string())],
        ),
        "/queue",
    )
}

async fn icon_cover(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let (Some(c), Some(api)) = (pg.console.clone(), pg.api.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tid = field(&q, "title_id");
    if !crate::games::title_id_ok(tid) {
        return StatusCode::NOT_FOUND.into_response();
    }
    image(
        call(
            &api,
            Method::GET,
            &format!("/api/collection/games/{tid}/cover?addr={}", enc(&c)),
            None,
        )
        .await,
    )
}

// ---------------------------------------------------------------------------------------------
// Games

async fn games(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Games);
    let v = match pg.get(&format!("/api/ps4/games?addr={}", enc(&c))).await {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Games, &f, ""),
    };
    let list = arr(&v["games"]);
    let mut b = format!(
        "<p class=\"muted\">{}</p>",
        pg.tf("minion_games_count", &[("count", &list.len().to_string())])
    );
    if list.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_games_empty")
        ));
    }
    for g in list.iter().take(LIST_MAX) {
        let tid = s(g, "title_id");
        b.push_str(&format!(
            "<div class=\"row\"><img class=\"icon\" alt=\"\" src=\"{}\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {} · {}</div></div>{}</div>",
            pg.href(&format!("/icon/game?title_id={}", enc(&tid))),
            esc(&s(g, "name")),
            esc(&tid),
            pg.tf("minion_game_version", &[("version", &s(g, "version"))]),
            esc(&size_text(n(g, "size"))),
            link_button(&pg.href(&format!("/games/uninstall?title_id={}", enc(&tid))), &strings::tr(pg.lang, "minion_game_uninstall"), "bad")
        ));
    }
    let title = strings::tr(pg.lang, "minion_games_title");
    pg.page(Nav::Games, &title, &b)
}

async fn uninstall_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Games);
    let tid = field(&q, "title_id").to_string();
    if !crate::games::title_id_ok(&tid) {
        return pg.result(
            Nav::Games,
            "bad",
            &pg.tf("minion_error", &[("error", "not a title ID")]),
            "/games",
        );
    }
    let names = pg.game_names(&c).await;
    let name = names
        .get(&tid)
        .cloned()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tid.clone());
    let b = format!(
        "{}{}{}",
        note(
            "warn",
            &pg.tf("minion_uninstall_confirm", &[("name", &name)])
        ),
        post_button(
            &pg.action("/games/uninstall"),
            &pg.token(),
            &[("title_id", &tid)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/games"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(Nav::Games, &name, &b)
}

async fn uninstall(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Games);
    let tid = field(&f, "title_id").to_string();
    if !crate::games::title_id_ok(&tid) {
        return pg.result(
            Nav::Games,
            "bad",
            &pg.tf("minion_error", &[("error", "not a title ID")]),
            "/games",
        );
    }
    let name = pg
        .game_names(&c)
        .await
        .get(&tid)
        .cloned()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tid.clone());
    let r = pg
        .post(
            "/api/ps4/uninstall",
            json!({ "addr": c, "title_id": tid, "what": "game" }),
        )
        .await;
    match noted(&pg, "uninstall", &name, &c, r) {
        Ok(_) => pg.result(
            Nav::Games,
            "ok",
            &pg.tf("minion_uninstalled", &[("name", &name)]),
            "/games",
        ),
        Err(e) => pg.failed(Nav::Games, &e, "/games"),
    }
}

fn image(r: super::Reply) -> Response {
    if !r.status.is_success() || !r.content_type.starts_with("image/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    (
        [
            (header::CONTENT_TYPE, r.content_type.clone()),
            (header::CACHE_CONTROL, "private, max-age=600".to_string()),
        ],
        r.body,
    )
        .into_response()
}

async fn icon_game(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let (Some(c), Some(api)) = (pg.console.clone(), pg.api.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tid = field(&q, "title_id");
    if !crate::games::title_id_ok(tid) {
        return StatusCode::NOT_FOUND.into_response();
    }
    image(
        call(
            &api,
            Method::GET,
            &format!("/api/ps4/games/icon?addr={}&title_id={tid}", enc(&c)),
            None,
        )
        .await,
    )
}

async fn icon_pkg(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let src = field(&q, "src");
    let Some(api) = pg.api.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !pg.src_ok(src).await {
        return StatusCode::NOT_FOUND.into_response();
    }
    // A link is read only for the page that asked with the session's token ([`package`]).
    if crate::link::is_link(src) && pg.check(&q).is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    image(
        call(
            &api,
            Method::GET,
            &format!("/api/library/package/icon?path={}", enc(src)),
            None,
        )
        .await,
    )
}

// ---------------------------------------------------------------------------------------------
// Cheats

async fn cheats(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Cheats);
    let a = enc(&c);
    let (on, avail) = tokio::join!(
        pg.get(&format!("/api/ps4/cheats?addr={a}")),
        pg.get(&format!("/api/ps4/cheats/available?addr={a}")),
    );
    let mut b = format!("<p class=\"muted\">{}</p>", pg.t("minion_cheats_intro"));
    let on = match on {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Cheats, &f, ""),
    };
    let avail = match avail {
        Ok(v) => v,
        Err(f) => {
            b.push_str(&note("bad", &pg.fail_text(&f)));
            Value::Null
        }
    };
    let failed: Vec<String> = arr(&avail["failed"])
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| s(x, "name"))
        })
        .collect();
    if !failed.is_empty() {
        b.push_str(&note(
            "warn",
            &pg.tf("minion_cheats_failed", &[("names", &failed.join(", "))]),
        ));
    }
    // Games in either list, in the order the PS4 lists them.
    let mut order: Vec<(String, String, String)> = Vec::new();
    for g in arr(&on["games"]).iter().chain(arr(&avail["games"]).iter()) {
        let tid = s(g, "title_id");
        if !order.iter().any(|(t, _, _)| *t == tid) {
            order.push((tid, s(g, "name"), s(g, "version")));
        }
    }
    if order.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_cheats_no_games")
        ));
    }
    let token = pg.token();
    for (tid, name, version) in order.iter().take(LIST_MAX) {
        let added: Vec<Value> = arr(&on["games"])
            .into_iter()
            .filter(|g| s(g, "title_id") == *tid)
            .flat_map(|g| arr(&g["cheats"]))
            .collect();
        let files: Vec<Value> = arr(&avail["games"])
            .into_iter()
            .filter(|g| s(g, "title_id") == *tid)
            .flat_map(|g| arr(&g["entries"]))
            .collect();
        b.push_str(&format!(
            "<div class=\"card\"><div class=\"row\"><img class=\"icon\" alt=\"\" src=\"{}\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div></div></div>",
            pg.href(&format!("/icon/game?title_id={}", enc(tid))),
            esc(name),
            esc(tid),
            pg.tf("minion_game_version", &[("version", version)]),
        ));
        b.push_str(&format!("<p><b>{}</b></p>", pg.t("minion_cheats_added")));
        if added.is_empty() {
            b.push_str(&format!(
                "<p class=\"muted\">{}</p>",
                pg.t("minion_cheats_none_added")
            ));
        } else {
            for x in &added {
                let file = s(x, "file");
                b.push_str(&format!(
                    "<div class=\"row\"><div class=\"grow\" dir=\"ltr\">{}</div>{}</div>",
                    esc(&file),
                    link_button(
                        &pg.href(&format!(
                            "/cheats/remove?title_id={}&file={}",
                            enc(tid),
                            enc(&file)
                        )),
                        &strings::tr(pg.lang, "remove"),
                        "alt"
                    )
                ));
            }
        }
        b.push_str(&format!(
            "<p><b>{}</b></p>",
            pg.t("minion_cheats_available")
        ));
        if files.is_empty() {
            b.push_str(&format!(
                "<p class=\"muted\">{}</p>",
                pg.t("minion_cheats_none_available")
            ));
        }
        for e in files.iter().take(40) {
            let file = s(e, "filename");
            let matches = e.get("matches").and_then(Value::as_bool).unwrap_or(false);
            let which = if matches {
                pg.t("minion_cheats_matches")
            } else {
                pg.tf(
                    "minion_cheats_other_version",
                    &[("version", &s(e, "game_version"))],
                )
            };
            let already = added.iter().any(|x| s(x, "file") == file);
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div></div>{}</div>",
                esc(&file),
                esc(&s(e, "repo_id")),
                which,
                if already {
                    format!("<span class=\"state-ok\">{}</span>", pg.t("minion_cheats_added"))
                } else {
                    post_button(&pg.action("/cheats/add"), &token, &[("repo_id", &s(e, "repo_id")), ("filename", &file)], &strings::tr(pg.lang, "minion_cheats_add"), "")
                }
            ));
        }
        b.push_str("</div>");
    }
    let title = strings::tr(pg.lang, "minion_nav_cheats");
    pg.page(Nav::Cheats, &title, &b)
}

async fn cheats_add(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Cheats);
    let file = field(&f, "filename").to_string();
    let r = pg
        .post(
            "/api/ps4/cheats/download",
            json!({ "addr": c, "repo_id": field(&f, "repo_id"), "filename": file }),
        )
        .await;
    match noted(&pg, "cheat_download", &file, &c, r) {
        Ok(_) => pg.result(
            Nav::Cheats,
            "ok",
            &pg.tf("minion_cheats_add_done", &[("file", &file)]),
            "/cheats",
        ),
        Err(e) => pg.failed(Nav::Cheats, &e, "/cheats"),
    }
}

/// The cheat file a page or form names: its game's title ID and its own name.
fn cheat_file(f: &HashMap<String, String>) -> Option<(String, String)> {
    let (tid, file) = (field(f, "title_id"), field(f, "file"));
    crate::cheats::parse_name(file)
        .filter(|p| p.title_id == tid && p.format != "xml")
        .map(|_| (tid.to_string(), file.to_string()))
}

async fn cheats_remove_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    need_console!(pg, Nav::Cheats);
    let Some((tid, file)) = cheat_file(&q) else {
        return pg.result(
            Nav::Cheats,
            "bad",
            &pg.tf("minion_error", &[("error", "no such cheat file")]),
            "/cheats",
        );
    };
    let b = format!(
        "{}{}{}",
        note("warn", &pg.t("cheats_file_remove_body")),
        post_button(
            &pg.action("/cheats/remove"),
            &pg.token(),
            &[("title_id", &tid), ("file", &file)],
            &strings::tr(pg.lang, "remove"),
            "bad"
        ),
        link_button(
            &pg.href("/cheats"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    let title = strings::trf(pg.lang, "cheats_file_remove_title", &[("name", &file)]);
    pg.page(Nav::Cheats, &title, &b)
}

async fn cheats_remove(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Cheats);
    // Without a file's name the engine would take all of the game's.
    let Some((tid, file)) = cheat_file(&f) else {
        return pg.result(
            Nav::Cheats,
            "bad",
            &pg.tf("minion_error", &[("error", "no such cheat file")]),
            "/cheats",
        );
    };
    let body = json!({ "addr": c, "title_id": tid, "file": file });
    match pg.post("/api/ps4/cheats/remove", body).await {
        Ok(_) => pg.redirect("/cheats"),
        Err(e) if e.reason == "cheats_on" => pg.result(
            Nav::Cheats,
            "warn",
            &pg.tf("cheats_err_file_on", &[("name", &file)]),
            "/cheats",
        ),
        Err(e) => pg.failed(Nav::Cheats, &e, "/cheats"),
    }
}

// ---------------------------------------------------------------------------------------------
// Payloads

fn warnings(pg: &Pg) -> String {
    format!(
        "<div class=\"card\"><b>{}</b><ul class=\"list\"><li>{}</li><li>{}</li><li>{}</li><li>{}</li></ul></div>",
        pg.t("payloads_warn_title"),
        pg.t("payloads_warn_one"),
        pg.t("payloads_warn_9090"),
        pg.t("payloads_warn_bin"),
        pg.t("payloads_warn_trust"),
    )
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

async fn payloads(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Payloads);
    let (sources, catalog) = tokio::join!(
        pg.get("/api/payloads/sources"),
        pg.get("/api/payloads/catalog")
    );
    let mut b = format!(
        "<p class=\"muted\">{}</p>{}",
        pg.t("minion_payloads_intro"),
        warnings(&pg)
    );
    let sources = match sources {
        Ok(v) => arr(&v["sources"]),
        Err(f) => return pg.failed(Nav::Payloads, &f, ""),
    };
    let ready: Vec<&Value> = sources
        .iter()
        .filter(|x| x["current"].is_object())
        .collect();
    if ready.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_payloads_none")
        ));
    }
    for x in ready {
        let cur = &x["current"];
        b.push_str(&format!(
            "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div></div>{}</div>",
            esc(&s(x, "name")),
            esc(&s(cur, "tag")),
            esc(&size_text(n(cur, "size"))),
            link_button(&pg.href(&format!("/payloads/send?id={}", enc(&s(x, "id")))), &strings::tr(pg.lang, "minion_payloads_send"), "")
        ));
    }
    if let Ok(cat) = catalog {
        let token = pg.token();
        b.push_str(&format!("<h2>{}</h2>", pg.t("minion_payloads_catalog")));
        for e in arr(&cat["payloads"]) {
            let added = sources.iter().any(|x| {
                s(x, "owner") == s(&e, "owner")
                    && s(x, "repo") == s(&e, "repo")
                    && s(x, "host") == s(&e, "host")
            });
            let action = if added {
                String::new()
            } else if s(&e, "asset_hint").is_empty() {
                format!(
                    "<span class=\"muted\">{}</span>",
                    pg.t("minion_payloads_page_only")
                )
            } else {
                post_button(
                    &pg.action("/payloads/get"),
                    &token,
                    &[("catalog_id", &s(&e, "id"))],
                    &strings::tr(pg.lang, "minion_payloads_get"),
                    "alt",
                )
            };
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{}/{}</div></div>{action}</div>",
                esc(&s(&e, "name")),
                esc(&s(&e, "owner")),
                esc(&s(&e, "repo")),
            ));
        }
    }
    let title = strings::tr(pg.lang, "minion_nav_payloads");
    pg.page(Nav::Payloads, &title, &b)
}

async fn payload_get(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let cid = field(&f, "catalog_id").to_string();
    if !id_ok(&cid) {
        return pg.result(
            Nav::Payloads,
            "bad",
            &pg.tf("minion_error", &[("error", "not a known payload")]),
            "/payloads",
        );
    }
    let src = match pg
        .post("/api/payloads/sources", json!({ "catalog_id": cid }))
        .await
    {
        Ok(v) => v,
        Err(e) => return pg.failed(Nav::Payloads, &e, "/payloads"),
    };
    let id = s(&src, "id");
    if !id_ok(&id) {
        return pg.result(
            Nav::Payloads,
            "bad",
            &pg.tf("minion_error", &[("error", "the payload source has no id")]),
            "/payloads",
        );
    }
    let r = pg
        .post(format!("/api/payloads/sources/{id}/download"), json!({}))
        .await;
    match noted(&pg, "payload_download", &s(&src, "name"), "", r) {
        Ok(_) => pg.result(
            Nav::Payloads,
            "ok",
            &pg.tf("minion_payloads_got", &[("name", &s(&src, "name"))]),
            "/payloads",
        ),
        Err(e) => pg.failed(Nav::Payloads, &e, "/payloads"),
    }
}

/// The downloaded payload of source `id`: (name, path, size).
async fn payload_of(pg: &Pg, id: &str) -> Option<(String, String, u64)> {
    let v = pg.get("/api/payloads/sources").await.ok()?;
    arr(&v["sources"])
        .into_iter()
        .find(|x| s(x, "id") == id && x["current"].is_object())
        .map(|x| {
            (
                s(&x, "name"),
                s(&x["current"], "path"),
                n(&x["current"], "size"),
            )
        })
        .filter(|(_, p, _)| !p.is_empty())
}

fn port_of(raw: &str) -> u16 {
    if raw.trim() == "9090" {
        9090
    } else {
        ps4upload_core::LOADER_PORT
    }
}

async fn payload_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Payloads);
    let id = field(&q, "id").to_string();
    let Some((name, _, _)) = payload_of(&pg, &id).await else {
        return pg.result(
            Nav::Payloads,
            "bad",
            &pg.tf("minion_error", &[("error", "no such payload")]),
            "/payloads",
        );
    };
    let port = ps4upload_core::LOADER_PORT.to_string();
    let b = format!(
        "{}<form class=\"block\" method=\"post\" action=\"{}\"><input type=\"hidden\" name=\"t\" value=\"{}\"><input type=\"hidden\" name=\"id\" value=\"{}\">\
         <div class=\"card\"><b>{}</b><label><input type=\"radio\" name=\"port\" value=\"9021\" checked> {}</label><label><input type=\"radio\" name=\"port\" value=\"9090\"> {}</label></div>\
         {}<button type=\"submit\">{}</button></form>{}",
        warnings(&pg),
        esc(&pg.action("/payloads/send")),
        esc(&pg.token()),
        esc(&id),
        pg.t("payloads_port"),
        pg.t("payloads_port_9021"),
        pg.t("payloads_port_9090"),
        note("warn", &pg.tf("minion_payloads_confirm", &[("name", &name), ("port", &port)])),
        pg.t("minion_yes"),
        link_button(&pg.href("/payloads"), &strings::tr(pg.lang, "minion_no"), "alt"),
    );
    pg.page(Nav::Payloads, &name, &b)
}

async fn payload_send(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Payloads);
    let Some((name, path, _)) = payload_of(&pg, field(&f, "id")).await else {
        return pg.result(
            Nav::Payloads,
            "bad",
            &pg.tf("minion_error", &[("error", "no such payload")]),
            "/payloads",
        );
    };
    let port = port_of(field(&f, "port"));
    let r = pg
        .post(
            "/api/ps4/payloads/send",
            json!({ "addr": c, "path": path, "port": port }),
        )
        .await;
    match noted(&pg, "payload", &name, &c, r) {
        Ok(v) => pg.result(
            Nav::Payloads,
            "ok",
            &pg.tf(
                "minion_payloads_sent",
                &[
                    ("size", &size_text(n(&v, "bytes"))),
                    ("port", &port.to_string()),
                ],
            ),
            "/payloads",
        ),
        Err(e) => pg.failed(Nav::Payloads, &e, "/payloads"),
    }
}

// ---------------------------------------------------------------------------------------------
// Saves

/// "YYYYMMDD-HHMMSS", as backups are named.
fn stamp_ok(st: &str) -> bool {
    let b = st.as_bytes();
    b.len() == 15
        && b[8] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 8 || c.is_ascii_digit())
}

/// "2026-12-08 14:03:59" for a backup's name.
fn stamp_words(st: &str) -> String {
    if !stamp_ok(st) {
        return st.to_string();
    }
    format!(
        "{}-{}-{} {}:{}:{}",
        &st[..4],
        &st[4..6],
        &st[6..8],
        &st[9..11],
        &st[11..13],
        &st[13..15]
    )
}

/// The backups of `tid` in the engine's backup folder, newest first.
pub(super) fn backups_of(root: &Path, tid: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join(tid))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| stamp_ok(n))
        .collect();
    v.sort();
    v.reverse();
    v
}

fn backup_folder(root: &Path, tid: &str, stamp: &str) -> Option<PathBuf> {
    (crate::games::title_id_ok(tid) && stamp_ok(stamp))
        .then(|| root.join(tid).join(stamp))
        .filter(|p| p.is_dir())
}

async fn saves(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Saves);
    let (v, names) = tokio::join!(
        pg.get(&format!("/api/ps4/saves?addr={}", enc(&c))),
        pg.game_names(&c)
    );
    let v = match v {
        Ok(v) => v,
        Err(f) => return pg.failed(Nav::Saves, &f, ""),
    };
    let mut titles: Vec<(String, u64)> = Vec::new();
    for t in arr(&v["titles"]) {
        let tid = s(&t, "title_id");
        match titles.iter_mut().find(|(x, _)| *x == tid) {
            Some((_, size)) => *size += n(&t, "size"),
            None => titles.push((tid, n(&t, "size"))),
        }
    }
    let mut b = format!("<p class=\"muted\">{}</p>", pg.t("minion_saves_intro"));
    if titles.is_empty() {
        b.push_str(&format!(
            "<p class=\"muted\">{}</p>",
            pg.t("minion_saves_none")
        ));
    }
    let token = pg.token();
    for (tid, size) in titles.iter().take(LIST_MAX) {
        let name = names
            .get(tid)
            .cloned()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| tid.clone());
        b.push_str(&format!(
            "<div class=\"card\"><div class=\"row\"><img class=\"icon\" alt=\"\" src=\"{}\"><div class=\"grow\"><div class=\"name\">{}</div><div class=\"muted\">{} · {}</div></div>{}</div>",
            pg.href(&format!("/icon/game?title_id={}", enc(tid))),
            esc(&name),
            esc(tid),
            esc(&size_text(*size)),
            post_button(&pg.action("/saves/backup"), &token, &[("title_id", tid)], &strings::tr(pg.lang, "minion_saves_backup"), ""),
        ));
        let list = backups_of(&pg.m.backups, tid);
        b.push_str(&format!("<p><b>{}</b></p>", pg.t("minion_saves_backups")));
        if list.is_empty() {
            b.push_str(&format!(
                "<p class=\"muted\">{}</p>",
                pg.t("minion_saves_no_backups")
            ));
        }
        for st in list.iter().take(5) {
            b.push_str(&format!(
                "<div class=\"row\"><div class=\"grow\">{}</div>{}</div>",
                esc(&stamp_words(st)),
                link_button(
                    &pg.href(&format!(
                        "/saves/restore?title_id={}&backup={}",
                        enc(tid),
                        enc(st)
                    )),
                    &strings::tr(pg.lang, "minion_saves_restore"),
                    "alt"
                )
            ));
        }
        b.push_str("</div>");
    }
    let title = strings::tr(pg.lang, "minion_nav_saves");
    pg.page(Nav::Saves, &title, &b)
}

async fn saves_backup(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Saves);
    let tid = field(&f, "title_id");
    if !crate::games::title_id_ok(tid) {
        return pg.result(
            Nav::Saves,
            "bad",
            &pg.tf("minion_error", &[("error", "not a title ID")]),
            "/saves",
        );
    }
    let body = json!({ "addr": c, "title_id": tid, "dest": pg.m.backups.display().to_string() });
    let name = pg
        .game_names(&c)
        .await
        .get(tid)
        .cloned()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tid.to_string());
    match noted(
        &pg,
        "save_backup",
        &name,
        &c,
        pg.post("/api/ps4/saves/backup", body).await,
    ) {
        Ok(v) => pg.result(
            Nav::Saves,
            "ok",
            &pg.tf(
                "minion_saves_backed_up",
                &[
                    ("files", &s(&v, "files")),
                    ("size", &size_text(n(&v, "bytes"))),
                ],
            ),
            "/saves",
        ),
        Err(e) => pg.failed(Nav::Saves, &e, "/saves"),
    }
}

async fn restore_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Saves);
    let (tid, st) = (
        field(&q, "title_id").to_string(),
        field(&q, "backup").to_string(),
    );
    if backup_folder(&pg.m.backups, &tid, &st).is_none() {
        return pg.result(
            Nav::Saves,
            "bad",
            &pg.tf("minion_error", &[("error", "no such backup")]),
            "/saves",
        );
    }
    let name = pg
        .game_names(&c)
        .await
        .get(&tid)
        .cloned()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tid.clone());
    let b = format!(
        "{}{}{}",
        note(
            "warn",
            &pg.tf(
                "minion_restore_confirm",
                &[("name", &name), ("when", &stamp_words(&st))]
            )
        ),
        post_button(
            &pg.action("/saves/restore"),
            &pg.token(),
            &[("title_id", &tid), ("backup", &st)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/saves"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(Nav::Saves, &name, &b)
}

async fn restore(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Saves);
    let tid = field(&f, "title_id");
    let Some(folder) = backup_folder(&pg.m.backups, tid, field(&f, "backup")) else {
        return pg.result(
            Nav::Saves,
            "bad",
            &pg.tf("minion_error", &[("error", "no such backup")]),
            "/saves",
        );
    };
    let body = json!({ "addr": c, "title_id": tid, "folder": folder.display().to_string() });
    let name = pg
        .game_names(&c)
        .await
        .get(tid)
        .cloned()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tid.to_string());
    match noted(
        &pg,
        "save_restore",
        &name,
        &c,
        pg.post("/api/ps4/saves/restore", body).await,
    ) {
        Ok(_) => pg.result(Nav::Saves, "ok", &pg.t("minion_restore_started"), "/saves"),
        Err(e) if e.reason == "game_running" => pg.result(
            Nav::Saves,
            "warn",
            &pg.t("minion_restore_close_game"),
            "/saves",
        ),
        Err(e) => pg.failed(Nav::Saves, &e, "/saves"),
    }
}

// ---------------------------------------------------------------------------------------------
// Power

async fn power(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Power);
    let a = enc(&c);
    let (fan, vols) = tokio::join!(
        pg.get(format!("/api/ps4/fan?addr={a}")),
        pg.get(format!("/api/ps4/volumes?addr={a}")),
    );
    let mut b = format!(
        "<p>{}</p>{}{}",
        pg.t("minion_power_intro"),
        link_button(
            &pg.href("/power/confirm?op=rest"),
            &strings::tr(pg.lang, "minion_power_rest"),
            ""
        ),
        link_button(
            &pg.href("/power/confirm?op=reboot"),
            &strings::tr(pg.lang, "minion_power_restart"),
            "bad"
        ),
    );
    // The fan: the temperature at which it speeds up, 60 to 79 °C (as the app's Hardware).
    if let Ok(f) = fan {
        let (min, max) = (n(&f, "min").max(60), n(&f, "max").clamp(60, 79));
        let default = n(&f, "default").clamp(min, max);
        let saved = f.get("saved").and_then(Value::as_u64);
        let now = saved.unwrap_or(default);
        let ps4 = f.get("ps4").and_then(Value::as_u64);
        b.push_str(&format!(
            "<h2>{}</h2><div class=\"card\"><p>{}</p>",
            pg.t("fan_title"),
            pg.t("fan_warning")
        ));
        b.push_str(&format!(
            "<p>{}</p>",
            match saved {
                Some(s) => pg.tf("fan_saved", &[("c", &s.to_string())]),
                // What the PS4 itself says, not a number assumed to be its own.
                None => pg.tf(
                    "fan_none_saved",
                    &[("c", &ps4.unwrap_or(default).to_string())]
                ),
            }
        ));
        if let Some(p) = ps4.filter(|_| saved.is_some()) {
            b.push_str(&format!(
                "<p class=\"muted\">{}</p>",
                pg.tf("fan_ps4_says", &[("c", &p.to_string())])
            ));
        }
        let mut opts = String::new();
        for t in min..=max {
            opts.push_str(&format!(
                "<option value=\"{t}\"{}>{}</option>",
                if t == now { " selected" } else { "" },
                pg.tf("fan_slider", &[("c", &t.to_string())])
            ));
        }
        b.push_str(&format!(
            "<form class=\"block\" method=\"get\" action=\"{}\"><select name=\"c\">{opts}</select><button type=\"submit\">{}</button></form>",
            esc(&pg.action("/power/fan")),
            pg.t("fan_apply"),
        ));
        if saved.is_some() {
            b.push_str(&post_button(
                &pg.action("/power/fan"),
                &pg.token(),
                &[("reset", "1")],
                &strings::trf(pg.lang, "fan_reset", &[("c", &default.to_string())]),
                "alt",
            ));
        }
        b.push_str(&format!(
            "<p class=\"muted\">{}</p></div>",
            pg.t("fan_reapply_hint"),
        ));
    }
    // USB drives, to pull out safely.
    if let Ok(v) = vols {
        let usb: Vec<String> = arr(&v["volumes"])
            .iter()
            .map(|d| s(d, "path"))
            .filter(|p| usb_mount_ok(p))
            .collect();
        if !usb.is_empty() {
            b.push_str("<h2>USB</h2><div class=\"card\">");
            for p in &usb {
                b.push_str(&link_button(
                    &pg.href(&format!("/power/eject?mount={}", enc(p))),
                    &strings::trf(pg.lang, "usb_eject_name", &[("name", p)]),
                    "alt",
                ));
            }
            b.push_str("</div>");
        }
    }
    // Leftovers that take up the PS4's space.
    b.push_str(&format!(
        "<h2>{}</h2><div class=\"card\"><p>{}</p>{}</div>",
        pg.t("nav_cleanup"),
        pg.t("cleanup_intro"),
        link_button(
            &pg.href("/cleanup"),
            &strings::tr(pg.lang, "nav_cleanup"),
            ""
        )
    ));
    let title = strings::tr(pg.lang, "minion_nav_power");
    pg.page(Nav::Power, &title, &b)
}

// ---------------------------------------------------------------------------------------------
// Cleanup: the app's scan of /data, and deleting what it found

/// What a leftover is, as the scan says, with the words for it.
const LEFTOVERS: [(&str, &str, &str); 3] = [
    (
        "package",
        "cleanup_kind_package",
        "cleanup_kind_package_hint",
    ),
    (
        "partial",
        "cleanup_kind_partial",
        "cleanup_kind_partial_hint",
    ),
    (
        "empty_folder",
        "cleanup_kind_empty_folder",
        "cleanup_kind_empty_folder_hint",
    ),
];

impl Pg {
    async fn cleanup_found(&self, id: &str) -> Result<Value, Fail> {
        self.get(format!("/api/ps4/cleanup/scan/{}", enc(id))).await
    }
}

/// The leftovers a form or link names: one by its path, or every one of a kind. Only ever those
/// the scan found.
fn cleanup_picked(found: &Value, f: &HashMap<String, String>) -> Vec<Value> {
    let (path, kind) = (field(f, "p"), field(f, "kind"));
    arr(&found["items"])
        .into_iter()
        .filter(|i| {
            (!path.is_empty() && s(i, "path") == path) || (!kind.is_empty() && s(i, "kind") == kind)
        })
        .collect()
}

async fn cleanup(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Power);
    let title = strings::tr(pg.lang, "nav_cleanup");
    let id = field(&q, "id").to_string();
    let look = |key: &str| {
        post_button(
            &pg.action("/cleanup/scan"),
            &pg.token(),
            &[],
            &strings::tr(pg.lang, key),
            "",
        )
    };
    if id.is_empty() {
        let b = format!("<p>{}</p>{}", pg.t("cleanup_hint"), look("cleanup_look"));
        return pg.page(Nav::Power, &title, &b);
    }
    let found = match pg.cleanup_found(&id).await {
        Ok(v) => v,
        // Scanned long ago, or before the engine started again.
        Err(_) => return pg.redirect("/cleanup"),
    };
    if s(&found, "state") == "running" {
        let b = format!(
            "<meta http-equiv=\"refresh\" content=\"3\"><p>{}</p>",
            pg.tf(
                "cleanup_looking",
                &[
                    ("dirs", &n(&found, "dirs_scanned").to_string()),
                    ("files", &n(&found, "files").to_string()),
                ]
            )
        );
        return pg.page(Nav::Power, &title, &b);
    }
    let mut b = String::new();
    let error = s(&found, "error");
    if !error.is_empty() {
        b.push_str(&note("bad", &pg.tf("minion_error", &[("error", &error)])));
    }
    let items = arr(&found["items"]);
    if items.is_empty() && error.is_empty() {
        b.push_str(&note("ok", &pg.t("cleanup_nothing")));
    }
    for (kind, name, hint) in LEFTOVERS {
        let of: Vec<&Value> = items.iter().filter(|i| s(i, "kind") == kind).collect();
        if of.is_empty() {
            continue;
        }
        b.push_str(&format!(
            "<h2>{}</h2><p class=\"muted\">{}</p>",
            pg.t(name),
            pg.t(hint)
        ));
        // Packages one at a time: the ones not installed yet are for the person to know.
        if kind != "package" && of.len() > 1 {
            let total: u64 = of.iter().map(|i| n(i, "size")).sum();
            b.push_str(&link_button(
                &pg.href(&format!("/cleanup/delete?id={}&kind={kind}", enc(&id))),
                &strings::trf(
                    pg.lang,
                    "cleanup_delete_picked",
                    &[("n", &of.len().to_string()), ("size", &size_text(total))],
                ),
                "bad",
            ));
        }
        for i in of.iter().take(LIST_MAX) {
            let (path, size) = (s(i, "path"), n(i, "size"));
            b.push_str(&format!(
                "<div class=\"card\"><p><bdi>{}</bdi>{}</p>{}</div>",
                esc(&path),
                if size > 0 {
                    format!(" <span class=\"muted\">{}</span>", esc(&size_text(size)))
                } else {
                    String::new()
                },
                link_button(
                    &pg.href(&format!("/cleanup/delete?id={}&p={}", enc(&id), enc(&path))),
                    &strings::tr(pg.lang, "delete"),
                    "bad",
                )
            ));
        }
    }
    b.push_str(&look("cleanup_look_again"));
    pg.page(Nav::Power, &title, &b)
}

async fn cleanup_scan(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Power);
    match pg.post("/api/ps4/cleanup/scan", json!({ "addr": c })).await {
        Ok(v) => pg.redirect(&format!("/cleanup?id={}", enc(&s(&v, "id")))),
        Err(e) => pg.failed(Nav::Power, &e, "/cleanup"),
    }
}

/// "Delete N items?": asks first, as the app does, and names them.
async fn cleanup_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Power);
    let id = field(&q, "id").to_string();
    let picked = match pg.cleanup_found(&id).await {
        Ok(v) => cleanup_picked(&v, &q),
        Err(_) => Vec::new(),
    };
    if picked.is_empty() {
        return pg.redirect("/cleanup");
    }
    let count = picked.len().to_string();
    let size = size_text(picked.iter().map(|i| n(i, "size")).sum());
    let mut paths = String::new();
    for i in picked.iter().take(LIST_MAX) {
        paths.push_str(&format!("<p><bdi>{}</bdi></p>", esc(&s(i, "path"))));
    }
    let b = format!(
        "{}<div class=\"card\">{paths}</div>{}{}",
        note(
            "warn",
            &pg.tf("cleanup_confirm", &[("n", &count), ("size", &size)])
        ),
        post_button(
            &pg.action("/cleanup/delete"),
            &pg.token(),
            &[
                ("id", &id),
                ("p", field(&q, "p")),
                ("kind", field(&q, "kind"))
            ],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href(&format!("/cleanup?id={}", enc(&id))),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(
        Nav::Power,
        &strings::trf(pg.lang, "cleanup_confirm_title", &[("n", &count)]),
        &b,
    )
}

async fn cleanup_delete(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Power);
    let picked = match pg.cleanup_found(field(&f, "id")).await {
        Ok(v) => cleanup_picked(&v, &f),
        Err(e) => return pg.failed(Nav::Power, &e, "/cleanup"),
    };
    if picked.is_empty() {
        return pg.redirect("/cleanup");
    }
    let paths: Vec<String> = picked.iter().map(|i| s(i, "path")).collect();
    let label = match paths.as_slice() {
        [one] => file_name(one),
        many => strings::trf(
            "en",
            "cleanup_activity_label",
            &[("n", &many.len().to_string())],
        ),
    };
    let r = pg
        .post(
            "/api/ps4/cleanup/delete",
            json!({ "addr": c, "paths": paths }),
        )
        .await;
    let v = match noted(&pg, "delete", &label, &c, r) {
        Ok(v) => v,
        Err(e) => return pg.failed(Nav::Power, &e, "/cleanup"),
    };
    let gone: Vec<String> = arr(&v["jobs"]).iter().map(|j| s(j, "path")).collect();
    let freed: u64 = picked
        .iter()
        .filter(|i| gone.contains(&s(i, "path")))
        .map(|i| n(i, "size"))
        .sum();
    let mut b = String::new();
    if !gone.is_empty() {
        b.push_str(&note(
            "ok",
            &pg.tf(
                "cleanup_removed",
                &[("n", &gone.len().to_string()), ("size", &size_text(freed))],
            ),
        ));
    }
    for r in arr(&v["refused"]) {
        let name = s(&r, "path");
        b.push_str(&note(
            "bad",
            &pg.tf("cleanup_delete_failed_name", &[("name", &name)]),
        ));
    }
    b.push_str(&post_button(
        &pg.action("/cleanup/scan"),
        &pg.token(),
        &[],
        &strings::tr(pg.lang, "cleanup_look_again"),
        "",
    ));
    b.push_str(&link_button(
        &pg.href("/power"),
        &strings::tr(pg.lang, "minion_back"),
        "alt",
    ));
    pg.page(Nav::Power, &strings::tr(pg.lang, "nav_cleanup"), &b)
}

/// `/mnt/usb0` to `/mnt/usb7`: what the eject route takes.
fn usb_mount_ok(p: &str) -> bool {
    p.strip_prefix("/mnt/usb")
        .is_some_and(|d| d.len() == 1 && (b'0'..=b'7').contains(&d.as_bytes()[0]))
}

/// The fan setting asked for: 60 to 79 °C.
fn fan_c(raw: &str) -> Option<u64> {
    raw.trim()
        .parse::<u64>()
        .ok()
        .filter(|c| (60..=79).contains(c))
}

/// "Speed up the fan at N °C?": asks first, as the app does.
async fn fan_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Power);
    let Some(c) = fan_c(field(&q, "c")) else {
        return pg.redirect("/power");
    };
    let cs = c.to_string();
    let b = format!(
        "{}{}{}",
        note("warn", &pg.t("fan_warning")),
        post_button(
            &pg.action("/power/fan"),
            &pg.token(),
            &[("c", &cs)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/power"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(
        Nav::Power,
        &strings::trf(pg.lang, "fan_confirm_title", &[("c", &cs)]),
        &b,
    )
}

async fn fan_set(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Power);
    if field(&f, "reset") == "1" {
        return match pg.post("/api/ps4/fan/default", json!({ "addr": c })).await {
            Ok(v) => {
                let c = v.get("celsius").and_then(Value::as_u64).unwrap_or(79);
                let done = pg.tf("fan_reset_done", &[("c", &c.to_string())]);
                pg.result(Nav::Power, "ok", &done, "/power")
            }
            Err(e) => pg.failed(Nav::Power, &e, "/power"),
        };
    }
    let Some(t) = fan_c(field(&f, "c")) else {
        return pg.redirect("/power");
    };
    match pg
        .post("/api/ps4/fan", json!({ "addr": c, "celsius": t }))
        .await
    {
        Ok(_) => pg.result(
            Nav::Power,
            "ok",
            &pg.tf("fan_applied", &[("c", &t.to_string())]),
            "/power",
        ),
        Err(e) if e.reason == "unsupported" => {
            pg.result(Nav::Power, "warn", &pg.t("fan_unsupported"), "/power")
        }
        Err(e) => pg.failed(Nav::Power, &e, "/power"),
    }
}

async fn eject_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Power);
    let m = field(&q, "mount").to_string();
    if !usb_mount_ok(&m) {
        return pg.redirect("/power");
    }
    let b = format!(
        "{}{}{}",
        note("warn", &pg.t("usb_eject_confirm")),
        post_button(
            &pg.action("/power/eject"),
            &pg.token(),
            &[("mount", &m)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/power"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(
        Nav::Power,
        &strings::trf(pg.lang, "usb_eject_title", &[("name", &m)]),
        &b,
    )
}

async fn eject(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Power);
    let m = field(&f, "mount").to_string();
    if !usb_mount_ok(&m) {
        return pg.redirect("/power");
    }
    let r = pg
        .post("/api/ps4/usb/eject", json!({ "addr": c, "mount_point": m }))
        .await;
    match noted(&pg, "eject", &m, &c, r) {
        Ok(_) => pg.result(
            Nav::Power,
            "ok",
            &pg.tf("usb_ejected", &[("name", &m)]),
            "/power",
        ),
        Err(e) => pg.failed(Nav::Power, &e, "/power"),
    }
}

/// "Stop install" for a queued install the PS4 accepted: asks first.
async fn stop_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let c = need_console!(pg, Nav::Queue);
    let id = field(&q, "id").to_string();
    let Some(item) = queue_item(&pg, &c, &id).await.filter(stoppable) else {
        return pg.redirect("/queue");
    };
    let name = s(&item, "label");
    let b = format!(
        "{}{}{}",
        note("warn", &pg.t("install_cancel_confirm")),
        post_button(
            &pg.action("/queue/stop"),
            &pg.token(),
            &[("id", &id)],
            &strings::tr(pg.lang, "minion_yes"),
            "bad"
        ),
        link_button(
            &pg.href("/queue"),
            &strings::tr(pg.lang, "minion_no"),
            "alt"
        ),
    );
    pg.page(
        Nav::Queue,
        &strings::trf(pg.lang, "install_cancel_title", &[("name", &name)]),
        &b,
    )
}

/// An install the PS4 accepted and is running: it has a task number on the PS4.
fn stoppable(i: &Value) -> bool {
    s(i, "kind") == "install"
        && s(i, "status") == "running"
        && s(i, "phase") == "installing"
        && s(i, "job").parse::<u32>().is_ok()
}

async fn stop_install(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Queue);
    let Some(item) = queue_item(&pg, &c, field(&f, "id")).await.filter(stoppable) else {
        return pg.redirect("/queue");
    };
    let task: u32 = s(&item, "job").parse().unwrap_or(0);
    let r = pg
        .post(
            "/api/ps4/install/cancel",
            json!({ "addr": c, "task": task }),
        )
        .await;
    match noted(&pg, "install_cancel", &s(&item, "label"), &c, r) {
        Ok(v) => {
            let key = if v
                .get("unregistered")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "install_cancelled"
            } else {
                "install_cancel_still_listed"
            };
            pg.result(Nav::Queue, "ok", &pg.t(key), "/queue")
        }
        Err(e) if e.reason == "not_found" => pg.result(
            Nav::Queue,
            "warn",
            &pg.t("install_cancel_unknown"),
            "/queue",
        ),
        Err(e) => pg.failed(Nav::Queue, &e, "/queue"),
    }
}

fn power_op(raw: &str) -> Option<&'static str> {
    match raw {
        "rest" => Some("rest"),
        "reboot" => Some("reboot"),
        _ => None,
    }
}

async fn power_ask(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let _ = need_console!(pg, Nav::Power);
    let Some(op) = power_op(field(&q, "op")) else {
        return pg.redirect("/power");
    };
    let (ask, label) = if op == "rest" {
        ("minion_power_rest_confirm", "minion_power_rest")
    } else {
        ("minion_power_restart_confirm", "minion_power_restart")
    };
    let mut b = note("warn", &pg.t(ask));
    if op == "reboot" {
        b.push_str(&note("", &pg.t("minion_power_restart_untested")));
    }
    b.push_str(&post_button(
        &pg.action("/power/do"),
        &pg.token(),
        &[("op", op)],
        &strings::tr(pg.lang, "minion_yes"),
        "bad",
    ));
    b.push_str(&link_button(
        &pg.href("/power"),
        &strings::tr(pg.lang, "minion_no"),
        "alt",
    ));
    pg.page(Nav::Power, &strings::tr(pg.lang, label), &b)
}

async fn power_do(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let c = need_console!(pg, Nav::Power);
    let Some(op) = power_op(field(&f, "op")) else {
        return pg.redirect("/power");
    };
    match pg
        .post("/api/ps4/power", json!({ "addr": c, "op": op }))
        .await
    {
        Ok(_) => pg.result(Nav::Power, "ok", &pg.t("minion_power_sent"), "/power"),
        Err(e) => pg.failed(Nav::Power, &e, "/power"),
    }
}

// ---------------------------------------------------------------------------------------------
// Language

async fn language(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Query(q): Q,
) -> Response {
    let pg = pg!(ctx, peer, h);
    let picked = cookie(&h, LANG).and_then(|c| strings::known(&c));
    let token = pg.token();
    let mut b = String::new();
    if q.contains_key("saved") {
        b.push_str(&note("ok", &pg.t("minion_language_saved")));
    }
    b.push_str(&format!(
        "<p class=\"muted\">{}</p>",
        pg.t("minion_language_intro")
    ));
    let mut opts = vec![("", strings::tr(pg.lang, "minion_language_app"))];
    opts.extend(LANGUAGES.iter().map(|(c, l)| (*c, l.to_string())));
    b.push_str("<div class=\"card\">");
    for (code, label) in opts {
        let on = picked.unwrap_or("") == code;
        b.push_str(&post_button(
            &pg.action("/language"),
            &token,
            &[("lang", code)],
            &label,
            if on { "" } else { "alt" },
        ));
    }
    b.push_str("</div>");
    let title = strings::tr(pg.lang, "minion_nav_language");
    pg.page(Nav::Language, &title, &b)
}

async fn language_set(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Form(f): F,
) -> Response {
    let pg = pg!(ctx, peer, h);
    checked!(pg, f);
    let mut r = pg.redirect("/language?saved=1");
    let c = match strings::known(field(&f, "lang")) {
        Some(code) => format!(
            "{LANG}={code}; Path={}; Max-Age=31536000; SameSite=Strict",
            pg.cookie_path()
        ),
        None => format!(
            "{LANG}=; Path={}; Max-Age=0; SameSite=Strict",
            pg.cookie_path()
        ),
    };
    if let Ok(v) = HeaderValue::from_str(&c) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
    r
}
