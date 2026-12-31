//! Minion's pages against a stand-in engine API (canned answers, every call recorded): who may
//! open them, the forms' tokens, what each page shows, its language, and the script's syntax.
//! Nothing here reaches a console or the network.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::{ConnectInfo, Request};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt as _;

use super::*;
use crate::net::{parse_allow_ips, NetConfig};

const PS4: &str = "192.168.1.50";
const LOCAL: &str = "127.0.0.1";

type Log = Arc<Mutex<Vec<String>>>;

/// The engine's API as Minion sees it: canned answers; each call is logged as
/// "METHOD /path?query body".
fn stub(log: Log) -> Router {
    Router::new().fallback(move |req: Request| {
        let log = log.clone();
        async move {
            let method = req.method().clone();
            let uri = req.uri().to_string();
            let path = req.uri().path().to_string();
            let body = to_bytes(req.into_body(), 1 << 20).await.unwrap_or_default();
            log.lock()
                .unwrap()
                .push(format!("{method} {uri} {}", String::from_utf8_lossy(&body)));
            answer(&method, &path, &String::from_utf8_lossy(&body))
        }
    })
}

fn answer(method: &Method, path: &str, body: &str) -> Response {
    let j = |v: Value| axum::Json(v).into_response();
    match (method.as_str(), path) {
        ("GET", "/api/ps4/status") => j(json!({ "version": "0.0.2", "firmware": "9.00" })),
        ("GET", "/api/ps4/volumes") => j(json!({ "volumes": [
            { "path": "/data", "total": 1_000_000_000u64, "free": 250_000_000u64 },
            { "path": "/mnt/usb0", "total": 64_000_000_000u64, "free": 32_000_000_000u64 } ] })),
        ("GET", "/api/ps4/temps") => j(json!({ "cpu": 54, "soc": 53 })),
        ("GET", "/api/transfers") => j(json!({ "transfers": [
            { "id": "7", "addr": PS4, "src": "/x/upload.bin", "dest": "/data/pkg", "state": "running",
              "bytes_done": 50, "bytes_total": 100 },
            { "id": "8", "addr": "10.0.0.9", "src": "/x/other.bin", "dest": "/data", "state": "running" } ] })),
        ("GET", "/api/consoles/discover") => {
            j(json!({ "consoles": [ { "addr": PS4, "name": "Living room PS4" } ] }))
        }
        ("GET", "/api/sources") => j(json!({ "sources": [
            { "id": "nas1", "name": "My NAS", "protocol": "smb", "host": "nas.local", "has_secret": true },
            { "id": "drive1", "name": "My drive", "protocol": "gdrive", "host": "", "has_secret": true } ] })),
        ("GET", "/api/fpkg/builds") => j(json!({ "builds": [
            { "state": "done", "output": "/made/Made.pkg", "title": "Made Game" },
            { "state": "running", "output": "/made/Busy.pkg", "title": "Busy" } ] })),
        ("POST", "/api/sources/browse") => j(json!({ "entries": [
            { "name": "Games", "is_dir": true },
            { "name": "Zeta.pkg", "is_dir": false, "size": 4_971_429_888u64 },
            { "name": "notes.txt", "is_dir": false, "size": 3 } ], "next_cursor": null })),
        ("GET", "/api/library/scan") => j(json!({ "packages": [
            { "path": "/lib/a.pkg", "title": "Alpha", "kind": "game", "version": "01.00",
              "size": 10, "has_icon": true } ], "truncated": false })),
        ("GET", "/api/library/package") => j(json!({
            "title": "Alpha", "title_id": "CUSA00001", "kind": "game", "version": "01.00",
            "size": 10, "has_icon": false, "installed_version": "" })),
        ("POST", "/api/ps4/install/preflight") => j(json!({ "ok": false, "items": [ { "ok": false,
            "checks": [
                { "check": "package", "state": "ok" },
                { "check": "space", "state": "warn", "need": 10, "need_total": 10, "free": 5 },
                { "check": "firmware", "state": "ok", "required": "5.05", "firmware": "9.00" } ] } ] })),
        ("GET", "/api/ps4/games") => j(json!({ "games": [
            { "title_id": "CUSA00001", "name": "<b>Alpha</b>", "version": "01.00", "size": 100 } ] })),
        ("POST", "/api/ps4/uninstall") => j(json!({ "ok": true })),
        ("GET", "/api/ps4/cheats") => j(json!({ "games": [ { "title_id": "CUSA00001",
            "name": "Alpha", "version": "01.00", "cheats": [ { "file": "CUSA00001_01.00.json" } ] } ] })),
        ("GET", "/api/ps4/cheats/available") => j(json!({ "games": [ { "title_id": "CUSA00001",
            "name": "Alpha", "version": "01.00", "entries": [
                { "filename": "CUSA00001_01.00.json", "repo_id": "r1", "matches": true },
                { "filename": "CUSA00001_01.01.shn", "repo_id": "r1", "matches": false,
                  "game_version": "01.01" } ] } ], "failed": [] })),
        ("POST", "/api/ps4/cheats/download") => j(json!({ "id": "1" })),
        ("POST", "/api/ps4/cheats/remove") if body.contains("_2.json") => crate::api_err(
            StatusCode::CONFLICT,
            "cheats_on",
            "Cheats of CUSA00001_01.00_2.json are on.",
        ),
        ("POST", "/api/ps4/cheats/remove") => j(json!({ "ok": true, "removed": [] })),
        ("GET", "/api/payloads/sources") => j(json!({ "sources": [
            { "id": "elfldr", "name": "elfldr", "owner": "o", "repo": "r", "host": "github.com",
              "current": { "tag": "v1", "path": "/p/elfldr.elf", "size": 2048 } } ] })),
        ("GET", "/api/payloads/catalog") => j(json!({ "payloads": [
            { "id": "goldhen", "name": "GoldHEN", "owner": "g", "repo": "h", "host": "github.com", "asset_hint": "" },
            { "id": "ftpsrv", "name": "ftpsrv", "owner": "f", "repo": "s", "host": "github.com", "asset_hint": "ftp" },
            { "id": "elfldr", "name": "elfldr", "owner": "o", "repo": "r", "host": "github.com", "asset_hint": "elf" } ] })),
        ("POST", "/api/ps4/payloads/send") => j(json!({ "ok": true, "bytes": 2048 })),
        ("GET", "/api/ps4/saves") => j(json!({ "titles": [
            { "user": "1", "title_id": "CUSA00001", "size": 500, "saves": [] },
            { "user": "2", "title_id": "CUSA00001", "size": 500, "saves": [] } ] })),
        ("POST", "/api/ps4/saves/backup") => j(json!({ "ok": true, "files": 4, "bytes": 2048 })),
        ("POST", "/api/ps4/saves/restore") => j(json!({ "ok": true })),
        ("POST", "/api/ps4/cleanup/scan") => j(json!({ "id": "s1", "state": "running" })),
        ("GET", "/api/ps4/cleanup/scan/s1") => j(json!({ "id": "s1", "state": "done", "items": [
            { "path": "/data/pkg/Old & new.pkg", "kind": "package", "size": 2_000_000_000u64 },
            { "path": "/data/a.ava-part", "kind": "partial", "size": 10 },
            { "path": "/data/b.ava-part", "kind": "partial", "size": 20 } ] })),
        ("GET", "/api/ps4/cleanup/scan/s2") => j(json!({ "id": "s2", "state": "running",
            "dirs_scanned": 12, "files": 340 })),
        ("POST", "/api/ps4/cleanup/delete") => j(json!({
            "jobs": [ { "path": "/data/a.ava-part", "job": "1" } ],
            "refused": [ { "path": "/data/b.ava-part", "reason": "busy" } ] })),
        ("POST", "/api/ps4/power") => j(json!({ "ok": true })),
        ("POST", "/api/ps4/install/stream") => j(json!({ "ok": true, "task": 7 })),
        ("GET", "/api/ps4/install/status") => {
            j(json!({ "transferred": "100", "length": "100", "error": "0x00000000" }))
        }
        ("GET", "/api/queue") => j(json!({ "items": [
            { "id": "q1", "kind": "install", "label": "Alpha", "status": "running", "phase": "installing",
              "job": "7", "progress": { "transferred": 3_200_000_000u64, "length": 4_971_429_888u64 } },
            { "id": "q2", "kind": "install", "label": "Beta Update", "status": "queued", "position": 0 },
            { "id": "q3", "kind": "install", "label": "Gamma", "status": "queued", "position": 1 },
            { "id": "q4", "kind": "upload", "label": "big.bin", "status": "paused", "position": 2 },
            { "id": "q5", "kind": "install", "label": "Delta", "status": "failed", "code": "already_installed" },
            { "id": "q6", "kind": "install", "label": "Epsilon", "status": "done" } ],
            "consoles": [ { "console": PS4, "state": "running", "waiting_for": null } ] })),
        ("POST", "/api/queue") => {
            (StatusCode::CREATED, axum::Json(json!({ "id": "q9" }))).into_response()
        }
        ("POST", p) if p.starts_with("/api/queue/") => j(json!({ "id": "q2" })),
        ("GET", "/api/collection/settings") => j(json!({ "folders": ["/coll"] })),
        ("GET", "/api/collection/library") => j(json!({ "ps4_error": null, "titles": [
            { "title_id": "CUSA00002", "name": "Bravo", "state": "up_to_date",
              "installed": { "version": "01.00" }, "newest_version": "01.00", "install_next": [] },
            { "title_id": "CUSA00001", "name": "Alpha", "state": "update_available",
              "installed": { "version": "01.00" }, "newest_version": "01.05",
              "install_next": ["/coll/a-upd.pkg"], "install_next_size": 2048 } ] })),
        ("GET", "/api/collection/games/CUSA00001") => {
            j(json!({ "title_id": "CUSA00001", "name": "Alpha",
            "install_next": ["/coll/a.pkg", "/coll/a-upd.pkg"] }))
        }
        ("GET", "/api/collection/games/CUSA00001/cover") => {
            ([(header::CONTENT_TYPE, "image/jpeg")], b"\xff\xd8".to_vec()).into_response()
        }
        ("GET", "/api/ps4/fan") => {
            j(json!({ "saved": 70, "ps4": 70, "min": 60, "max": 79, "default": 79 }))
        }
        ("POST", "/api/ps4/fan") | ("POST", "/api/ps4/fan/default") => j(json!({ "ok": true })),
        ("POST", "/api/ps4/usb/eject") => j(json!({ "ok": true })),
        ("POST", "/api/ps4/install/cancel") => j(json!({ "ok": true, "unregistered": true })),
        ("GET", "/api/ps4/games/icon") => {
            ([(header::CONTENT_TYPE, "image/png")], b"\x89PNG".to_vec()).into_response()
        }
        _ => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({ "error": "no such route", "reason": "not_found" })),
        )
            .into_response(),
    }
}

struct T {
    app: Router,
    m: Arc<Minion>,
    log: Log,
}

fn minion_on(console: &str) -> Minion {
    let m = Minion::load(None);
    m.set(MinionSettings {
        enabled: true,
        console: console.into(),
        allow: Vec::new(),
        lang: String::new(),
        library: vec!["/lib".into()],
    })
    .unwrap();
    m
}

fn setup(m: Minion, net: NetConfig) -> T {
    let log: Log = Arc::default();
    let m = Arc::new(m);
    let app = pages(stub(log.clone()), m.clone(), &net);
    T { app, m, log }
}

fn on() -> T {
    setup(minion_on(PS4), NetConfig::default())
}

struct Got {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    text: String,
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    peer: &str,
    headers: &[(&str, &str)],
    form: Option<&str>,
) -> Got {
    let mut b = axum::http::Request::builder().method(method).uri(uri);
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        b = b.header(header::HOST, "127.0.0.1:19310");
    }
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let body = match form {
        Some(f) => {
            b = b.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            Body::from(f.to_string())
        }
        None => Body::empty(),
    };
    let mut req = b.body(body).unwrap();
    let ip: IpAddr = peer.parse().unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(ip, 40000)));
    let r = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = r.into_parts();
    Got {
        status: parts.status,
        headers: parts.headers,
        text: String::from_utf8_lossy(&to_bytes(body, 8 << 20).await.unwrap()).into_owned(),
    }
}

async fn get(t: &T, uri: &str) -> Got {
    send(&t.app, Method::GET, uri, PS4, &[], None).await
}

/// A session: its cookie header and its token.
fn session(t: &T) -> (String, String) {
    let sid = "0123456789abcdef0123456789abcdef".to_string();
    (format!("minion_sid={sid}"), t.m.token(&sid))
}

async fn post(t: &T, uri: &str, form: &str) -> Got {
    let (cookie, token) = session(t);
    let body = if form.is_empty() {
        format!("t={token}")
    } else {
        format!("t={token}&{form}")
    };
    send(
        &t.app,
        Method::POST,
        uri,
        PS4,
        &[("cookie", &cookie)],
        Some(&body),
    )
    .await
}

fn calls(t: &T, prefix: &str) -> Vec<String> {
    t.log
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.starts_with(prefix))
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Who may open the pages

#[tokio::test]
async fn nobody_until_minion_is_on() {
    let lan = || NetConfig {
        allow: parse_allow_ips("192.168.1.0/24").into(),
        ..Default::default()
    };
    // Off, whatever it was set to before: no pages, for this computer either.
    let m = minion_on(PS4);
    m.set(MinionSettings {
        enabled: false,
        ..m.settings()
    })
    .unwrap();
    let off = setup(m, lan());
    for peer in [PS4, LOCAL, "192.168.1.51"] {
        let r = send(&off.app, Method::GET, "/minion", peer, &[], None).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{peer}");
    }
    let r = send(
        &off.app,
        Method::POST,
        "/minion/power/do",
        LOCAL,
        &[],
        Some("op=off"),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    let t = on();
    assert_eq!(get(&t, "/minion").await.status, StatusCode::OK);
    let local = send(&t.app, Method::GET, "/minion", LOCAL, &[], None).await;
    assert_eq!(local.status, StatusCode::OK);
    let stranger = send(&t.app, Method::GET, "/minion", "192.168.1.51", &[], None).await;
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);
    assert!(stranger.text.contains("192.168.1.51"));
    // Without a PS4 set, the page says how to set one.
    let none = send(
        &setup(minion_on(""), NetConfig::default()).app,
        Method::GET,
        "/minion",
        LOCAL,
        &[],
        None,
    )
    .await;
    assert!(none.text.contains("No PS4 is set for Minion"));
    // A device let in with PS4UPLOAD_ALLOW_IP may open them too.
    let ok = send(
        &setup(minion_on(PS4), lan()).app,
        Method::GET,
        "/minion/power",
        "192.168.1.51",
        &[],
        None,
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
}

#[tokio::test]
async fn behind_a_proxy_the_pages_ask_who_the_proxy_speaks_for() {
    // The proxy is on this computer, or on another one that PS4UPLOAD_ALLOW_IP lists.
    for proxy in [LOCAL, "192.168.1.2"] {
        let t = setup(
            minion_on(PS4),
            NetConfig {
                allow: parse_allow_ips("192.168.1.2").into(),
                trusted: parse_allow_ips("127.0.0.1, 192.168.1.2").into(),
                ..Default::default()
            },
        );
        let from = |client: &'static str| {
            let app = t.app.clone();
            async move {
                send(
                    &app,
                    Method::GET,
                    "/minion/language",
                    proxy,
                    &[("x-forwarded-for", client)],
                    None,
                )
                .await
                .status
            }
        };
        assert_eq!(from("203.0.113.9").await, StatusCode::FORBIDDEN, "{proxy}");
        assert_eq!(from("127.0.0.1").await, StatusCode::FORBIDDEN, "{proxy}");
        assert_eq!(from(PS4).await, StatusCode::OK, "{proxy}");
    }
}

#[tokio::test]
async fn behind_a_proxy_the_pages_act_on_the_ps4_that_asked() {
    let t = setup(
        {
            let m = minion_on("192.168.1.60");
            m.set(MinionSettings {
                allow: vec![PS4.into()],
                ..m.settings()
            })
            .unwrap();
            m
        },
        NetConfig {
            trusted: parse_allow_ips("127.0.0.1").into(),
            ..Default::default()
        },
    );
    let (cookie, token) = session(&t);
    send(
        &t.app,
        Method::POST,
        "/minion/power/do",
        LOCAL,
        &[("cookie", &cookie), ("x-forwarded-for", PS4)],
        Some(&format!("t={token}&op=rest")),
    )
    .await;
    let asked = calls(&t, "POST /api/ps4/power");
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains(PS4), "{asked:?}");
}

#[tokio::test]
async fn a_page_on_another_site_is_refused() {
    let t = on();
    let r = send(
        &t.app,
        Method::GET,
        "/minion",
        PS4,
        &[("origin", "https://evil.example")],
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_page_that_re_pointed_its_name_here_is_refused() {
    let t = on();
    // Minion's PS4 opens the pages by the computer's address.
    let ps4 = send(
        &t.app,
        Method::GET,
        "/minion",
        PS4,
        &[("host", "192.168.1.10:19310")],
        None,
    )
    .await;
    assert_eq!(ps4.status, StatusCode::OK);
    // A page on this computer whose own name now points here.
    let rebound = send(
        &t.app,
        Method::POST,
        "/minion/power/confirm",
        LOCAL,
        &[
            ("host", "evil.example:19310"),
            ("origin", "http://evil.example:19310"),
        ],
        Some("op=rest"),
    )
    .await;
    assert_eq!(rebound.status, StatusCode::FORBIDDEN);
    assert!(
        rebound.text.contains("PS4UPLOAD_ALLOW_HOST"),
        "{}",
        rebound.text
    );
}

#[tokio::test]
async fn minions_ps4_reaches_the_pages_and_never_the_api() {
    let mut st = crate::tests::state(None);
    st.minion = Arc::new(minion_on(PS4));
    let app = crate::app(st, &NetConfig::default());
    let api = send(&app, Method::GET, "/api/version", PS4, &[], None).await;
    assert_eq!(api.status, StatusCode::FORBIDDEN);
    let mcp = send(&app, Method::POST, "/mcp", PS4, &[], None).await;
    assert_eq!(mcp.status, StatusCode::FORBIDDEN);
    let page = send(&app, Method::GET, "/minion/language", PS4, &[], None).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.text.contains("PS4Upload Minion"));
    // This computer still has both.
    let local = send(&app, Method::GET, "/api/version", LOCAL, &[], None).await;
    assert_eq!(local.status, StatusCode::OK);
}

#[tokio::test]
async fn pages_follow_the_url_prefix() {
    let t = setup(
        minion_on(PS4),
        NetConfig {
            allow: Vec::new().into(),
            base: "/ps4".into(),
            ..Default::default()
        },
    );
    let r = get(&t, "/ps4/minion/power").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r
        .text
        .contains("href=\"/ps4/minion/power/confirm?op=rest\""));
    assert!(r.text.contains("src=\"/ps4/minion/minion.js\""));
    assert_eq!(get(&t, "/minion/power").await.status, StatusCode::NOT_FOUND);
}

#[test]
fn the_ps4_that_opened_the_page_is_the_one_it_acts_on() {
    let m = minion_on(PS4);
    assert_eq!(m.console_for(PS4.parse().unwrap()).as_deref(), Some(PS4));
    assert_eq!(m.console_for(LOCAL.parse().unwrap()).as_deref(), Some(PS4));
    assert!(m.peer_allowed("::ffff:192.168.1.50".parse().unwrap()));
    assert!(!m.peer_allowed("192.168.1.51".parse().unwrap()));
    let off = Minion::load(None);
    assert!(off.rules().is_empty());
    assert_eq!(off.console_for(PS4.parse().unwrap()), None);
}

// ---------------------------------------------------------------------------------------------
// Forms and their tokens

#[tokio::test]
async fn a_form_needs_the_sessions_token() {
    let t = on();
    // No session cookie: refused, nothing sent to the PS4.
    let r = send(
        &t.app,
        Method::POST,
        "/minion/power/do",
        PS4,
        &[],
        Some("op=rest&t=x"),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert!(r.text.contains("out of date"));
    // A cookie with another session's token.
    let (cookie, _) = session(&t);
    let other = t.m.token("ffffffffffffffffffffffffffffffff");
    let r = send(
        &t.app,
        Method::POST,
        "/minion/power/do",
        PS4,
        &[("cookie", &cookie)],
        Some(&format!("op=rest&t={other}")),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert!(calls(&t, "POST /api/ps4/power").is_empty());
    // The right one.
    let r = post(&t, "/minion/power/do", "op=rest").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.text.contains("Sent."));
    let c = calls(&t, "POST /api/ps4/power");
    assert_eq!(c.len(), 1);
    assert!(c[0].contains("\"op\":\"rest\"") && c[0].contains(PS4));
}

#[tokio::test]
async fn a_page_gives_a_new_device_its_session_and_the_token_in_each_form() {
    let t = on();
    let r = get(&t, "/minion/power/confirm?op=rest").await;
    let set = r
        .headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        set.starts_with("minion_sid=")
            && set.contains("HttpOnly")
            && set.contains("SameSite=Strict")
    );
    let sid = set["minion_sid=".len()..].split(';').next().unwrap();
    assert!(r
        .text
        .contains(&format!("name=\"t\" value=\"{}\"", t.m.token(sid))));
    assert!(t.m.token_ok(sid, &t.m.token(sid)));
    assert!(!t.m.token_ok(sid, "0"));
    assert!(!t.m.token_ok("", &t.m.token("")));
    // The pages may not be framed, and scripts come from the engine only.
    assert_eq!(r.headers.get(header::X_FRAME_OPTIONS).unwrap(), "DENY");
    assert!(r
        .headers
        .get(header::CONTENT_SECURITY_POLICY)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("script-src 'self'"));
}

#[tokio::test]
async fn power_and_uninstall_ask_first() {
    let t = on();
    let ask = get(&t, "/minion/power/confirm?op=reboot").await;
    assert!(ask.text.contains("A restart ends the jailbreak"));
    assert!(ask
        .text
        .contains("Restart has not been tried on a PS4 yet."));
    assert!(ask.text.contains("action=\"/minion/power/do\""));
    assert!(calls(&t, "POST /api/ps4/power").is_empty());

    let ask = get(&t, "/minion/games/uninstall?title_id=CUSA00001").await;
    assert!(ask.text.contains("Uninstall &lt;b&gt;Alpha&lt;/b&gt;?"));
    assert!(calls(&t, "POST /api/ps4/uninstall").is_empty());
    let done = post(&t, "/minion/games/uninstall", "title_id=CUSA00001").await;
    assert!(done.text.contains("was uninstalled"));
    assert_eq!(calls(&t, "POST /api/ps4/uninstall").len(), 1);
    // Not a title ID: nothing is asked of the PS4.
    let bad = post(&t, "/minion/games/uninstall", "title_id=..%2Fx").await;
    assert!(bad.text.contains("not a title ID"));
    assert_eq!(calls(&t, "POST /api/ps4/uninstall").len(), 1);
}

// ---------------------------------------------------------------------------------------------
// What each page shows

#[tokio::test]
async fn home_shows_the_ps4_its_drives_temperatures_and_what_runs() {
    let t = on();
    let r = get(&t, "/minion").await;
    assert_eq!(r.status, StatusCode::OK);
    for want in [
        "Living room PS4",
        "Address 192.168.1.50",
        "Firmware 9.00",
        "Helper running (version 0.0.2)",
        "/data",
        "238 MiB free of 954 MiB",
        "CPU 54 °C",
        "Chip 53 °C",
        "upload.bin",
        "Upload to /data/pkg: 50%",
        "data-poll=\"/minion/queue.json\"",
    ] {
        assert!(r.text.contains(want), "{want} missing");
    }
    // Another PS4's upload is not this one's.
    assert!(!r.text.contains("other.bin"));
}

#[tokio::test]
async fn install_lists_sources_library_folders_made_packages_and_a_link_form() {
    let t = on();
    let r = get(&t, "/minion/install").await;
    for want in [
        "My NAS",
        "My drive",
        ">Google Drive<",
        "smb://nas.local",
        "/minion/install/browse?path=remote%3A%2F%2Fnas1%2F",
        "/minion/install/library?dir=%2Flib",
        "Made Game",
        "/minion/install/pkg?src=%2Fmade%2FMade.pkg",
        "name=\"src\"",
        "name=\"t\"",
    ] {
        assert!(r.text.contains(want), "{want} missing");
    }
    assert!(!r.text.contains("Busy"));
    // Never a password: the page shows only name, protocol and server.
    assert!(!r.text.contains("has_secret"));

    let r = get(&t, "/minion/install/browse?path=remote%3A%2F%2Fnas1%2F").await;
    assert!(r.text.contains("Games/"));
    assert!(r.text.contains("Zeta.pkg") && r.text.contains("4.63 GiB"));
    assert!(!r.text.contains("notes.txt"));
    assert!(r.text.contains("src=remote%3A%2F%2Fnas1%2FZeta.pkg"));

    let r = get(&t, "/minion/install/library?dir=%2Flib").await;
    assert!(r.text.contains("Alpha") && r.text.contains("/minion/icon/pkg?src=%2Flib%2Fa.pkg"));
    // Only the game folders the app set.
    let r = get(&t, "/minion/install/library?dir=%2Fetc").await;
    assert!(r.text.contains("not a game folder"));
    assert!(calls(&t, "GET /api/library/scan?dir=%2Fetc").is_empty());
}

#[tokio::test]
async fn a_package_page_shows_the_checks_and_installs_through_the_engines_queue() {
    let t = on();
    let r = get(&t, "/minion/install/pkg?src=%2Flib%2Fa.pkg").await;
    for want in [
        "Alpha",
        "CUSA00001",
        "Not installed on the PS4",
        "Before installing",
        "Needs 10 B, 5 B free",
        "Needs firmware 5.05, the PS4 has 9.00",
        "You can still try to install it.",
        "Install on the PS4",
    ] {
        assert!(r.text.contains(want), "{want} missing");
    }
    // Anything outside what Minion offers is refused before the engine reads it.
    for bad in [
        "%2Fetc%2Fpasswd",
        "%2Flib%2F..%2Fetc%2Fx.pkg",
        "%2Fother%2Fx.pkg",
    ] {
        let r = get(&t, &format!("/minion/install/pkg?src={bad}")).await;
        assert!(
            r.text.contains("Minion can&#39;t install this file"),
            "{bad}"
        );
    }
    assert_eq!(calls(&t, "GET /api/library/package").len(), 1);
    // A link is fine from the Install page's form, which carries the session's token; and so is
    // a folder the Collection watches.
    let (cookie, token) = session(&t);
    let link = "/minion/install/pkg?src=https%3A%2F%2Fexample.com%2Fg.pkg";
    let r = send(
        &t.app,
        Method::GET,
        &format!("{link}&t={token}"),
        PS4,
        &[("cookie", &cookie)],
        None,
    )
    .await;
    assert!(r.text.contains("Install on the PS4"));
    // The same address from anywhere else (an image on another site's page, opened on the PS4)
    // is refused before this computer asks the link's server anything.
    let asked = calls(&t, "GET /api/library/package").len();
    let checked = calls(&t, "POST /api/ps4/install/preflight").len();
    for uri in [
        link.to_string(),
        format!("{link}&t=0123"),
        "/minion/icon/pkg?src=https%3A%2F%2Fexample.com%2Fg.pkg".to_string(),
    ] {
        let r = send(&t.app, Method::GET, &uri, PS4, &[("cookie", &cookie)], None).await;
        assert!(!r.status.is_success(), "{uri}");
    }
    assert_eq!(calls(&t, "GET /api/library/package").len(), asked);
    assert_eq!(calls(&t, "POST /api/ps4/install/preflight").len(), checked);
    let r = get(&t, "/minion/install/pkg?src=%2Fcoll%2Fz.pkg").await;
    assert!(r.text.contains("Install on the PS4"));

    let r = post(&t, "/minion/install/add", "src=%2Flib%2Fa.pkg&name=Alpha").await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.headers.get(header::LOCATION).unwrap(), "/minion/queue");
    let added = calls(&t, "POST /api/queue ");
    assert_eq!(added.len(), 1);
    for want in [
        "\"kind\":\"install\"",
        "\"src\":\"/lib/a.pkg\"",
        "\"label\":\"Alpha\"",
        PS4,
    ] {
        assert!(added[0].contains(want), "{want}");
    }
}

#[tokio::test]
async fn the_queue_page_is_the_engines_queue_with_the_apps_controls() {
    let t = on();
    let q = get(&t, "/minion/queue").await;
    for want in [
        "Installing: 64%",
        "Beta Update",
        "Upload: big.bin",
        "Paused",
        "Already installed",
        "Uninstall and install again",
        "Installed",
        "Clear finished",
        "the app and Minion see the same one",
    ] {
        assert!(q.text.contains(want), "{want} missing");
    }
    // Waiting items move; the first cannot go up.
    let up = |id: &str| {
        format!("name=\"id\" value=\"{id}\"><input type=\"hidden\" name=\"op\" value=\"up\"")
    };
    assert!(q.text.contains(&up("q3")));
    assert!(!q.text.contains(&up("q2")));
    // A running install has no button.
    assert!(!q.text.contains("value=\"q1\""));

    post(&t, "/minion/queue/act", "id=q2&op=down").await;
    let moved = calls(&t, "POST /api/queue/q2/move");
    assert!(moved[0].contains("\"position\":1"));
    post(&t, "/minion/queue/act", "id=q4&op=resume").await;
    assert_eq!(calls(&t, "POST /api/queue/q4/resume").len(), 1);
    // Not an item of this PS4's line: nothing is asked.
    post(&t, "/minion/queue/act", "id=zz&op=remove").await;
    assert!(calls(&t, "POST /api/queue/zz").is_empty());

    let ask = get(&t, "/minion/queue/reinstall?id=q5").await;
    assert!(ask.text.contains("Uninstall Delta from the PS4"));
    assert!(calls(&t, "POST /api/queue/q5").is_empty());
    post(&t, "/minion/queue/reinstall", "id=q5").await;
    assert!(calls(&t, "POST /api/queue/q5/resume")[0].contains("\"reinstall\":true"));

    post(&t, "/minion/queue/clear", "").await;
    assert_eq!(calls(&t, "POST /api/queue/q6/remove").len(), 1);
    assert!(calls(&t, "POST /api/queue/q5/remove").is_empty());

    let j: Value = serde_json::from_str(&get(&t, "/minion/queue.json").await.text).unwrap();
    assert!(j["sig"].as_str().unwrap().contains("q1running"));
    assert!(j["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["text"] == "Installing: 64%"));
}

/// Pages over `queue` as the engine's queue and `pkg` as any package it reads.
fn with_queue(queue: Value, pkg: Value) -> T {
    let log: Log = Arc::default();
    let inner = stub(log.clone());
    let api = Router::new().fallback(move |req: Request| {
        let (inner, queue, pkg) = (inner.clone(), queue.clone(), pkg.clone());
        async move {
            match (req.method().as_str(), req.uri().path()) {
                ("GET", "/api/queue") => {
                    axum::Json(json!({ "items": queue, "consoles": [] })).into_response()
                }
                ("GET", "/api/library/package") => axum::Json(pkg).into_response(),
                _ => inner.oneshot(req).await.unwrap(),
            }
        }
    });
    let m = Arc::new(minion_on(PS4));
    let app = pages(api, m.clone(), &NetConfig::default());
    T { app, m, log }
}

fn failed(id: &str, src: &str, ended: u64) -> Value {
    json!({ "id": id, "kind": "install", "label": format!("Pkg {id}"), "status": "failed",
            "code": "install_failed", "error": "broke", "finished_at_ms": ended,
            "request": { "src": src } })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn update_at(installed: &str) -> Value {
    json!({ "title": "Alpha", "title_id": "CUSA00001", "kind": "update", "version": "01.05",
            "on_ps4": "older_or_same", "installed_version": installed, "size": 10 })
}

#[tokio::test]
async fn an_old_install_error_goes_once_the_ps4_has_that_version() {
    // Long ago, and the PS4 has a newer version now: not shown, on the queue page or Home.
    let t = with_queue(
        json!([failed("f1", "/lib/u.pkg", 1000)]),
        update_at("01.06"),
    );
    for page in ["/minion/queue", "/minion"] {
        assert!(
            !get(&t, page).await.text.contains("Failed: broke"),
            "{page}"
        );
    }
    // The PS4 has an older one: it stays, with Dismiss, which takes it off the queue.
    let t = with_queue(
        json!([failed("f1", "/lib/u.pkg", 1000)]),
        update_at("01.04"),
    );
    let q = get(&t, "/minion/queue").await.text;
    assert!(q.contains("Failed: broke") && q.contains(">Dismiss</button>"));
    post(&t, "/minion/queue/act", "id=f1&op=remove").await;
    assert_eq!(calls(&t, "POST /api/queue/f1/remove").len(), 1);
    // Just failed (a Reinstall of what is there): it is seen first.
    let t = with_queue(
        json!([failed("f1", "/lib/u.pkg", now_ms())]),
        update_at("01.05"),
    );
    assert!(get(&t, "/minion/queue")
        .await
        .text
        .contains("Failed: broke"));
    // ...unless the same package installed since.
    let t = with_queue(
        json!([failed("f1", "/lib/u.pkg", now_ms()),
               { "id": "d1", "kind": "install", "label": "Again", "status": "done",
                 "finished_at_ms": now_ms(), "request": { "src": "/lib/u.pkg" } }]),
        update_at("01.05"),
    );
    let q = get(&t, "/minion/queue").await.text;
    assert!(!q.contains("Failed: broke") && q.contains("Again"));
}

#[tokio::test]
async fn a_package_already_on_the_ps4_says_reinstall() {
    let page = |installed: &str, kind: &str, on_ps4: &str| {
        let mut p = update_at(installed);
        p["kind"] = json!(kind);
        p["on_ps4"] = json!(on_ps4);
        p
    };
    for (pkg, reinstall) in [
        (page("01.05", "game", "installed"), true),
        (page("01.05", "update", "older_or_same"), true),
        (page("", "addon", "installed"), true),
        (page("01.04", "update", "newer"), false),
        (page("01.06", "game", "installed"), false),
        (page("", "game", "not_installed"), false),
        (page("01.05", "addon", "not_installed"), false),
    ] {
        let t = with_queue(json!([]), pkg.clone());
        let text = get(&t, "/minion/install/pkg?src=%2Flib%2Fa.pkg").await.text;
        assert_eq!(text.contains(">Reinstall</button>"), reinstall, "{pkg}");
        assert_eq!(text.contains(">Install on the PS4</button>"), !reinstall);
    }
}

#[tokio::test]
async fn collection_installs_the_next_step_from_its_own_list() {
    let t = on();
    let c = get(&t, "/minion/collection").await;
    for want in [
        "Alpha",
        "Update available",
        "Newest here: version 01.05",
        "Install next: 1 (2.00 KiB)",
        "Bravo",
        "Up to date",
        "/minion/icon/cover?title_id=CUSA00001",
    ] {
        assert!(c.text.contains(want), "{want} missing");
    }
    // What has a next step comes first.
    assert!(c.text.find("Alpha").unwrap() < c.text.find("Bravo").unwrap());
    let r = post(
        &t,
        "/minion/collection/install",
        "title_id=CUSA00001&path=%2Fetc%2Fx.pkg",
    )
    .await;
    assert!(r.text.contains("Alpha: 2 added to the queue."));
    let added = calls(&t, "POST /api/queue ");
    assert_eq!(added.len(), 2);
    assert!(added[0].contains("/coll/a.pkg") && added[1].contains("/coll/a-upd.pkg"));
    assert!(!added.iter().any(|a| a.contains("/etc/x.pkg")));
    let cover = get(&t, "/minion/icon/cover?title_id=CUSA00001").await;
    assert_eq!(
        cover.headers.get(header::CONTENT_TYPE).unwrap(),
        "image/jpeg"
    );
}

#[tokio::test]
async fn what_minion_does_shows_in_the_apps_activity() {
    let t = on();
    post(&t, "/minion/games/uninstall", "title_id=CUSA00001").await;
    post(&t, "/minion/payloads/send", "id=elfldr&port=9021").await;
    let ev = t.m.events_after(0);
    assert_eq!(ev.len(), 2);
    assert_eq!(
        (ev[0].kind, ev[0].label.as_str(), ev[0].ok),
        ("uninstall", "<b>Alpha</b>", true)
    );
    assert_eq!((ev[1].kind, ev[1].addr.as_str()), ("payload", PS4));
    assert_eq!(t.m.events_after(ev[0].id).len(), 1);
    let req = axum::http::Request::builder()
        .uri("/api/minion/activity?after=1")
        .body(Body::empty())
        .unwrap();
    let r = router(t.m.clone()).oneshot(req).await.unwrap();
    let v: Value =
        serde_json::from_slice(&to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(v["events"].as_array().unwrap().len(), 1);
    assert_eq!(v["events"][0]["kind"], "payload");
}

#[tokio::test]
async fn games_cheats_payloads_and_saves() {
    let t = on();
    let g = get(&t, "/minion/games").await;
    assert!(g.text.contains("&lt;b&gt;Alpha&lt;/b&gt;") && !g.text.contains("<b>Alpha</b>"));
    assert!(g.text.contains("/minion/icon/game?title_id=CUSA00001"));
    assert!(g.text.contains("1 installed"));
    let icon = get(&t, "/minion/icon/game?title_id=CUSA00001").await;
    assert_eq!(icon.headers.get(header::CONTENT_TYPE).unwrap(), "image/png");
    assert_eq!(
        get(&t, "/minion/icon/game?title_id=x").await.status,
        StatusCode::NOT_FOUND
    );

    let c = get(&t, "/minion/cheats").await;
    assert!(c.text.contains("CUSA00001_01.00.json"));
    assert!(c.text.contains("for version 01.01"));
    assert!(c
        .text
        .contains("name=\"filename\" value=\"CUSA00001_01.01.shn\""));
    // What is already on the PS4 has no Add button.
    assert!(!c
        .text
        .contains("name=\"filename\" value=\"CUSA00001_01.00.json\""));
    let added = post(
        &t,
        "/minion/cheats/add",
        "repo_id=r1&filename=CUSA00001_01.01.shn",
    )
    .await;
    assert!(added
        .text
        .contains("CUSA00001_01.01.shn is being copied to the PS4"));
    assert!(calls(&t, "POST /api/ps4/cheats/download")[0].contains("\"repo_id\":\"r1\""));
    // One file of a game, after a question that names it; never all of them.
    let one = "title_id=CUSA00001&file=CUSA00001_01.00.json";
    assert!(c.text.contains(&format!(
        "/minion/cheats/remove?{}",
        one.replace('&', "&amp;")
    )));
    let ask = get(&t, &format!("/minion/cheats/remove?{one}")).await;
    assert!(ask.text.contains("Remove CUSA00001_01.00.json?"));
    let removes = || calls(&t, "POST /api/ps4/cheats/remove");
    assert!(removes().is_empty());
    for bad in [
        "title_id=CUSA00001",
        "title_id=CUSA00001&file=",
        "title_id=CUSA00002&file=CUSA00001_01.00.json",
        "title_id=CUSA00001&file=CUSA00001.xml",
    ] {
        let r = post(&t, "/minion/cheats/remove", bad).await;
        assert!(r.text.contains("no such cheat file"), "{bad}");
    }
    assert!(removes().is_empty());
    let r = post(&t, "/minion/cheats/remove", one).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert!(removes()[0].contains("\"file\":\"CUSA00001_01.00.json\""));
    let on = "title_id=CUSA00001&file=CUSA00001_01.00_2.json";
    let r = post(&t, "/minion/cheats/remove", on).await;
    assert!(r
        .text
        .contains("Cheats of CUSA00001_01.00_2.json are on. Switch them off first"));

    let p = get(&t, "/minion/payloads").await;
    assert!(p.text.contains("Before you send"));
    assert!(p.text.contains("/minion/payloads/send?id=elfldr"));
    assert!(p.text.contains("Set up from its project page"));
    assert!(p.text.contains("name=\"catalog_id\" value=\"ftpsrv\""));
    assert!(!p.text.contains("name=\"catalog_id\" value=\"elfldr\""));
    let ask = get(&t, "/minion/payloads/send?id=elfldr").await;
    assert!(ask.text.contains("Send elfldr to the PS4 on port 9021?"));
    assert!(calls(&t, "POST /api/ps4/payloads/send").is_empty());
    let sent = post(&t, "/minion/payloads/send", "id=elfldr&port=9090").await;
    assert!(sent.text.contains("Sent 2.00 KiB to port 9090"));
    let c = calls(&t, "POST /api/ps4/payloads/send");
    assert!(c[0].contains("\"path\":\"/p/elfldr.elf\"") && c[0].contains("\"port\":9090"));
    // Only a downloaded payload, never a path from the form.
    let r = post(&t, "/minion/payloads/send", "id=nope&path=%2Fbin%2Fsh").await;
    assert!(r.text.contains("no such payload"));

    let dir = crate::test_tmp::temp_path(format!("ps4upload-minion-saves-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("CUSA00001/20261208-140359/1")).unwrap();
    let mut m = minion_on(PS4);
    m.backups = dir.clone();
    let t = setup(m, NetConfig::default());
    let s = get(&t, "/minion/saves").await;
    assert!(s.text.contains("&lt;b&gt;Alpha&lt;/b&gt;") && s.text.contains("1000 B"));
    assert!(s.text.contains("2026-12-08 14:03:59"));
    let b = post(&t, "/minion/saves/backup", "title_id=CUSA00001").await;
    assert!(b.text.contains("Backed up 4 files (2.00 KiB)."));
    let ask = get(
        &t,
        "/minion/saves/restore?title_id=CUSA00001&backup=20261208-140359",
    )
    .await;
    assert!(ask.text.contains("from the backup of 2026-12-08 14:03:59"));
    assert!(calls(&t, "POST /api/ps4/saves/restore").is_empty());
    let r = post(
        &t,
        "/minion/saves/restore",
        "title_id=CUSA00001&backup=20261208-140359",
    )
    .await;
    assert!(r.text.contains("Putting the saves back"));
    let bad = post(&t, "/minion/saves/restore", "title_id=CUSA00001&backup=..").await;
    assert!(bad.text.contains("no such backup"));
    assert_eq!(calls(&t, "POST /api/ps4/saves/restore").len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn every_page_draws() {
    let t = on();
    for path in [
        "/minion",
        "/minion/",
        "/minion/install",
        "/minion/queue",
        "/minion/collection",
        "/minion/games",
        "/minion/cheats",
        "/minion/payloads",
        "/minion/saves",
        "/minion/power",
        "/minion/cleanup",
        "/minion/language",
    ] {
        let r = get(&t, path).await;
        assert_eq!(r.status, StatusCode::OK, "{path}");
        assert!(r.text.starts_with("<!DOCTYPE html>"), "{path}");
        assert!(r.text.contains("id=\"main\""), "{path}");
        assert_eq!(
            r.headers.get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );
    }
    let js = get(&t, "/minion/minion.js").await;
    assert!(js
        .headers
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("javascript"));
}

// ---------------------------------------------------------------------------------------------
// Language

#[tokio::test]
async fn pages_speak_the_chosen_language_and_fall_back_to_english() {
    let t = on();
    let de = send(
        &t.app,
        Method::GET,
        "/minion/power",
        PS4,
        &[("accept-language", "de-DE,de;q=0.9")],
        None,
    )
    .await;
    assert!(de.text.contains("lang=\"de\""));
    assert!(de.text.contains(&strings::tr("de", "minion_power_rest")));
    let xx = send(
        &t.app,
        Method::GET,
        "/minion/power",
        PS4,
        &[("accept-language", "xx")],
        None,
    )
    .await;
    assert!(xx.text.contains("lang=\"en\"") && xx.text.contains("Rest mode"));
    // The PS4's own pick wins over the browser's.
    let ja = send(
        &t.app,
        Method::GET,
        "/minion/power",
        PS4,
        &[("accept-language", "de"), ("cookie", "minion_lang=ja")],
        None,
    )
    .await;
    assert!(ja.text.contains("lang=\"ja\""));
    let fa = send(
        &t.app,
        Method::GET,
        "/minion/power",
        PS4,
        &[("cookie", "minion_lang=fa")],
        None,
    )
    .await;
    assert!(fa.text.contains("dir=\"rtl\""));
    // Picking one sets the cookie.
    let set = post(&t, "/minion/language", "lang=pt-BR").await;
    assert_eq!(set.status, StatusCode::SEE_OTHER);
    let c = set
        .headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(c.starts_with("minion_lang=pt-BR;"));
    // The app's language when the PS4 has none.
    let m = minion_on(PS4);
    let mut s = m.settings();
    s.lang = "fr".into();
    m.set(s).unwrap();
    let t = setup(m, NetConfig::default());
    assert!(get(&t, "/minion/power").await.text.contains("lang=\"fr\""));
}

#[test]
fn language_matching_and_fallback() {
    assert_eq!(
        strings::from_accept_language("pt-PT,pt;q=0.8"),
        Some("pt-BR")
    );
    assert_eq!(strings::from_accept_language("zh-Hant-TW"), Some("zh-TW"));
    assert_eq!(strings::from_accept_language("zh"), Some("zh-CN"));
    assert_eq!(strings::from_accept_language("xx, *"), None);
    assert_eq!(strings::tr("xx", "minion_nav_home"), "Home");
    assert_eq!(strings::tr("de", "no_such_key"), "no_such_key");
    assert_eq!(
        strings::trf("en", "minion_games_count", &[("count", "3")]),
        "3 installed"
    );
}

#[test]
fn every_word_the_pages_use_is_in_english_and_every_language_has_it() {
    let en = strings::english_keys();
    let src = [
        include_str!("pages.rs"),
        include_str!("html.rs"),
        include_str!("mod.rs"),
    ]
    .concat();
    let mut used = Vec::new();
    for part in src.split('"').skip(1).step_by(2) {
        if (part.starts_with("minion_") || part.starts_with("payloads_"))
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && part != "minion_sid"
            && part != "minion_lang"
            && part != "minion_form"
        {
            used.push(part.to_string());
        }
    }
    assert!(used.len() > 60, "{}", used.len());
    let missing: Vec<_> = used.iter().filter(|k| !en.contains(k)).collect();
    assert!(
        missing.is_empty(),
        "not in minion/strings.json: {missing:?}"
    );
    for (code, _) in strings::LANGUAGES {
        for k in &en {
            assert!(
                *code == "en" || strings::tr(code, k) != *k,
                "{code} lacks {k}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The PS4's browser: old WebKit

#[test]
fn the_script_is_plain_es5_and_the_css_old_browser_safe() {
    let js = super::html::JS;
    for banned in [
        "=>", "let ", "const ", "`", "fetch(", "class ", "async ", "await ", "?.", "??",
    ] {
        assert!(!js.contains(banned), "minion.js has {banned:?}");
    }
    assert!(js.contains("XMLHttpRequest"));
    let css = super::html::CSS;
    for banned in [
        "var(--",
        "display:grid",
        "display: grid",
        ":focus-visible",
        ":is(",
        ":where(",
    ] {
        assert!(!css.contains(banned), "minion.css has {banned:?}");
    }
    // A long name beside many buttons: the row wraps, so the text never gets one letter wide.
    let rule = |sel: &str| {
        let at = css.find(&format!("\n{sel}{{")).unwrap();
        css[at..].split('}').next().unwrap().to_string()
    };
    assert!(rule(".row").contains(";flex-wrap:wrap"));
    assert!(rule(".grow").contains("min-width:380px"));
    // No inline script anywhere: the page's own policy would block it.
    let page = super::html::Frame {
        lang: "en",
        root: "/minion",
    }
    .page(super::html::Nav::Home, "x", "", None);
    assert_eq!(page.matches("<script").count(), 1);
    assert!(page.contains("<script src=\"/minion/minion.js\"></script>"));
}

// ---------------------------------------------------------------------------------------------
// The owner's switch

async fn put(m: &Arc<Minion>, body: Value) -> (StatusCode, Value) {
    let app = router(m.clone());
    let req = axum::http::Request::builder()
        .method(Method::PUT)
        .uri(ROUTE)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let r = app.oneshot(req).await.unwrap();
    let status = r.status();
    let v = serde_json::from_slice(&to_bytes(r.into_body(), 1 << 20).await.unwrap())
        .unwrap_or(Value::Null);
    (status, v)
}

#[tokio::test]
async fn the_switch_needs_a_ps4_and_keeps_what_it_is_given() {
    let dir = crate::test_tmp::temp_path(format!("ps4upload-minion-set-{}", std::process::id()));
    let m = Arc::new(Minion::load(Some(&dir)));
    let (s, v) = put(&m, json!({ "enabled": true })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = put(&m, json!({ "lang": "xx" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = put(&m, json!({ "allow": ["not an address"] })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = put(&m, json!({ "password": "x" })).await;
    assert!(s.is_client_error());
    let (s, v) = put(
        &m,
        json!({ "enabled": true, "console": PS4, "lang": "de", "library": ["/lib", "relative", "remote://nas1/pkgs"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["enabled"], true);
    assert_eq!(v["console"], PS4);
    assert_eq!(v["lang"], "de");
    assert_eq!(v["library"], json!(["/lib", "remote://nas1/pkgs"]));
    assert!(m.peer_allowed(PS4.parse().unwrap()));
    // Kept for the next start; off lets the PS4 out again.
    let again = Minion::load(Some(&dir));
    assert_eq!(again.settings().console, PS4);
    let (_, v) = put(&m, json!({ "enabled": false })).await;
    assert_eq!(v["url"], Value::Null);
    assert!(!m.peer_allowed(PS4.parse().unwrap()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_self_hosted_engine_tells_its_own_address() {
    let m = minion_on(PS4);
    m.set_main_addr("192.168.1.10:19310".parse().unwrap());
    assert_eq!(m.url().as_deref(), Some("http://192.168.1.10:19310/minion"));
    let m = minion_on(PS4);
    m.set_main_addr("127.0.0.1:19310".parse().unwrap());
    // Loopback only and no own listener yet: nothing to type.
    assert_eq!(m.url(), None);
    let _ = HashMap::<String, String>::new();
}

#[tokio::test]
async fn the_whole_engine_below_a_prefix_serves_both() {
    let mut st = crate::tests::state(None);
    st.minion = Arc::new(minion_on(PS4));
    let cfg = NetConfig {
        allow: Vec::new().into(),
        base: "/ps4".into(),
        ..Default::default()
    };
    let app = crate::app(st, &cfg);
    let page = send(&app, Method::GET, "/ps4/minion/language", LOCAL, &[], None).await;
    assert_eq!(page.status, StatusCode::OK);
    let api = send(&app, Method::GET, "/ps4/api/version", LOCAL, &[], None).await;
    assert_eq!(api.status, StatusCode::OK);
    let refused = send(&app, Method::GET, "/ps4/api/version", PS4, &[], None).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
}

/// Serves the pages over the stand-in API on 127.0.0.1:$MINION_PREVIEW_PORT (19190) until it is
/// stopped, to look at every page in a browser:
/// `cargo test -p ps4upload-engine --lib minion_preview -- --ignored --nocapture`.
#[tokio::test]
#[ignore]
async fn minion_preview() {
    let port: u16 = std::env::var("MINION_PREVIEW_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(19190);
    let dir =
        crate::test_tmp::temp_path(format!("ps4upload-minion-preview-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("CUSA00001/20261208-140359/1")).unwrap();
    let mut m = minion_on(PS4);
    m.backups = dir;
    let t = setup(m, NetConfig::default());
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .unwrap();
    println!("minion preview on http://127.0.0.1:{port}/minion");
    axum::serve(l, t.app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap();
}

#[tokio::test]
async fn power_page_has_the_fan_and_usb_eject_each_asking_first() {
    let t = on();
    let p = get(&t, "/minion/power").await;
    for want in [
        "Fan",
        "Saved for this PS4: 70 °C.",
        "<option value=\"70\" selected>",
        "<option value=\"60\"",
        "<option value=\"79\"",
        "Back to 79 °C",
        "/minion/power/eject?mount=%2Fmnt%2Fusb0",
    ] {
        assert!(p.text.contains(want), "{want} missing");
    }
    assert!(!p.text.contains("<option value=\"80\""));
    let ask = get(&t, "/minion/power/fan?c=65").await;
    assert!(ask.text.contains("Speed up the fan at 65 °C?"));
    assert!(calls(&t, "POST /api/ps4/fan").is_empty());
    let done = post(&t, "/minion/power/fan", "c=65").await;
    assert!(done.text.contains("The fan now speeds up at 65 °C."));
    assert!(calls(&t, "POST /api/ps4/fan ")[0].contains("\"celsius\":65"));
    // Outside 60 to 79: nothing is sent.
    post(&t, "/minion/power/fan", "c=50").await;
    assert_eq!(calls(&t, "POST /api/ps4/fan ").len(), 1);
    post(&t, "/minion/power/fan", "reset=1").await;
    assert_eq!(calls(&t, "POST /api/ps4/fan/default").len(), 1);

    let ask = get(&t, "/minion/power/eject?mount=%2Fmnt%2Fusb0").await;
    assert!(ask.text.contains("Eject /mnt/usb0?"));
    assert!(calls(&t, "POST /api/ps4/usb/eject").is_empty());
    let done = post(&t, "/minion/power/eject", "mount=%2Fmnt%2Fusb0").await;
    assert!(done.text.contains("/mnt/usb0 can be pulled out now."));
    post(&t, "/minion/power/eject", "mount=%2Fdata").await;
    assert_eq!(calls(&t, "POST /api/ps4/usb/eject").len(), 1);
    assert_eq!(t.m.events_after(0)[0].kind, "eject");
}

#[tokio::test]
async fn leftovers_are_listed_and_deleted_only_after_asking() {
    let t = on();
    let p = get(&t, "/minion/power").await;
    assert!(p.text.contains("href=\"/minion/cleanup\""));
    let started = post(&t, "/minion/cleanup/scan", "").await;
    assert_eq!(started.status, StatusCode::SEE_OTHER);
    assert_eq!(started.headers[header::LOCATION], "/minion/cleanup?id=s1");
    // While it looks, the page comes back by itself.
    let busy = get(&t, "/minion/cleanup?id=s2").await;
    assert!(busy.text.contains("http-equiv=\"refresh\""));
    assert!(busy.text.contains("12 folders and 340 files"));
    let found = get(&t, "/minion/cleanup?id=s1").await;
    for want in [
        "Old &amp; new.pkg",
        "Unfinished uploads",
        "/minion/cleanup/delete?id=s1&amp;kind=partial",
    ] {
        assert!(found.text.contains(want), "{want}: {}", found.text);
    }
    // Packages are never offered all at once.
    assert!(!found.text.contains("kind=package"));
    let ask = get(&t, "/minion/cleanup/delete?id=s1&kind=partial").await;
    assert!(ask.text.contains("Delete 2 items?") && ask.text.contains("/data/b.ava-part"));
    // What the scan did not find is not asked about, and never deleted.
    let not = get(&t, "/minion/cleanup/delete?id=s1&p=%2Fdata%2Fgames").await;
    assert_eq!(not.status, StatusCode::SEE_OTHER);
    post(&t, "/minion/cleanup/delete", "id=s1&p=%2Fdata%2Fgames").await;
    assert!(calls(&t, "POST /api/ps4/cleanup/delete").is_empty());
    let done = post(&t, "/minion/cleanup/delete", "id=s1&p=&kind=partial").await;
    let sent = calls(&t, "POST /api/ps4/cleanup/delete");
    assert!(sent[0].contains("/data/a.ava-part") && sent[0].contains("/data/b.ava-part"));
    assert!(!sent[0].contains("new.pkg"));
    assert!(done.text.contains("Couldn&#39;t delete /data/b.ava-part"));
    assert_eq!(t.m.events_after(0)[0].kind, "delete");
}

#[tokio::test]
async fn an_accepted_install_can_be_stopped_after_asking() {
    let t = on();
    let q = get(&t, "/minion/queue").await;
    assert!(q.text.contains("/minion/queue/stop?id=q1"));
    assert!(q.text.contains("Stop install"));
    let ask = get(&t, "/minion/queue/stop?id=q1").await;
    assert!(ask.text.contains("Stop installing Alpha?"));
    // A waiting item is not an install the PS4 accepted.
    let not = get(&t, "/minion/queue/stop?id=q2").await;
    assert_eq!(not.status, StatusCode::SEE_OTHER);
    assert!(calls(&t, "POST /api/ps4/install/cancel").is_empty());
    let done = post(&t, "/minion/queue/stop", "id=q1").await;
    assert!(done.text.contains("Stopped: this install was cancelled."));
    assert!(calls(&t, "POST /api/ps4/install/cancel")[0].contains("\"task\":7"));
    assert_eq!(t.m.events_after(0)[0].kind, "install_cancel");
}

/// Every page shows Minion's icon, the one kept with the other logos.
#[tokio::test]
async fn the_page_has_minions_icon() {
    let master =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../branding/icon-minion.svg");
    let master = std::fs::read_to_string(master).unwrap();
    assert!(
        super::html::ICON == master,
        "copy branding/icon-minion.svg to minion/icon.svg"
    );
    let t = on();
    let page = get(&t, "/minion").await;
    assert!(
        page.text.contains("href=\"/minion/minion.svg\""),
        "{}",
        page.text
    );
    assert!(page.text.contains("<div class=\"brand\"><svg"));
    assert!(get(&t, "/minion/minion.svg").await.text == super::html::ICON);
}
