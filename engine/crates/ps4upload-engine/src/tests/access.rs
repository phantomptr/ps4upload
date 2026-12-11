//! Access tiers: a strict-local route refuses an allowed computer on the network, and every JSON
//! error carries `code` beside `reason`.

use super::*;
use tower::ServiceExt;

async fn call_as(
    app: Router,
    peer: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, serde_json::Value) {
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo::<SocketAddr>(
            peer.parse().unwrap(),
        ));
    let resp = app.oneshot(req).await.unwrap();
    let code = resp.status().as_u16();
    let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (code, serde_json::from_slice(&b).unwrap_or_default())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strict_local_route_is_for_this_computer_only() {
    let cfg = net::NetConfig {
        allow: net::parse_allow_ips("192.168.1.0/24").into(),
        ..Default::default()
    };
    let app = app(state(None), &cfg);
    // An allowed computer reaches the API...
    let (code, _) = call_as(app.clone(), "192.168.1.50:5000", "GET", "/api/version", "").await;
    assert_eq!(code, 200);
    // ...but not the raw helper call.
    let (code, v) = call_as(
        app.clone(),
        "192.168.1.50:5000",
        "POST",
        "/api/mgmt/call",
        r#"{"addr":"10.0.0.2","method":4}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("local_only")),
        "{v}"
    );
    assert_eq!(v["code"], "local_only");
    // ...nor the PS4's shell.
    let (code, v) = call_as(
        app.clone(),
        "192.168.1.50:5000",
        "POST",
        "/api/ps4/shell/run",
        r#"{"addr":"10.0.0.2","cmd":"ls"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("local_only")),
        "{v}"
    );
    // This computer passes the guard (and then has no helper to call).
    let (code, v) = call_as(
        app,
        "127.0.0.1:5000",
        "POST",
        "/api/mgmt/call",
        r#"{"addr":"10.0.0.2","method":4}"#,
    )
    .await;
    assert_ne!(code, 403, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_json_error_carries_code_beside_reason() {
    let a = start(state(None)).await;
    // Built by api_err.
    let (code, v) = req(a, "GET", "/api/ps4/status", b"").await;
    assert_eq!(code, 400);
    assert_eq!(
        (v["reason"].as_str(), v["code"].as_str()),
        (Some("bad_request"), Some("bad_request"))
    );
    // Built by hand in a route: the layer adds code; a PS4's own code stays.
    let app = Router::new()
        .route(
            "/hand",
            axum::routing::get(|| async {
                (
                    StatusCode::CONFLICT,
                    Json(json!({"error": "x", "reason": "busy"})),
                )
            }),
        )
        .route(
            "/ps4",
            axum::routing::get(|| async {
                (
                    StatusCode::CONFLICT,
                    Json(json!({"error": "x", "reason": "refused", "code": "0x80990088"})),
                )
            }),
        )
        .layer(axum::middleware::from_fn(crate::error_code));
    let (code, v) = call_as(app.clone(), "127.0.0.1:1", "GET", "/hand", "").await;
    assert_eq!((code, v["code"].as_str()), (409, Some("busy")), "{v}");
    let (_, v) = call_as(app, "127.0.0.1:1", "GET", "/ps4", "").await;
    assert_eq!(v["code"], "0x80990088", "{v}");
}

/// The first line of the answer to a WebSocket upgrade of `path` sent with `origin`.
async fn upgrade_status(addr: SocketAddr, path: &str, origin: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nOrigin: {origin}\r\nConnection: Upgrade\r\n\
         Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut buf = [0u8; 64];
    let n = s.read(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Remote Play's socket takes the pages every route takes: the app's and the engine's own page
/// (the web UI in a browser), not a page of another site. It took the app's only, so the web UI
/// could not show Remote Play at all.
#[tokio::test(flavor = "multi_thread")]
async fn the_web_ui_may_open_the_remote_play_socket() {
    let a = start(state(None)).await;
    let path = "/api/ps4/rp/ws?addr=192.0.2.9";
    let own = upgrade_status(a, path, &format!("http://{a}")).await;
    assert!(own.contains(" 101 "), "the engine's own page: {own}");
    let app = upgrade_status(a, path, "tauri://localhost").await;
    assert!(app.contains(" 101 "), "the app: {app}");
    let other = upgrade_status(a, path, "https://example.com").await;
    assert!(other.contains(" 403 "), "another site's page: {other}");
}

/// The answer to a WebSocket upgrade of `path` sent to the name `host` with `origin`.
async fn upgrade_status_as(addr: SocketAddr, path: &str, host: &str, origin: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nConnection: Upgrade\r\n\
         Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut buf = [0u8; 64];
    let n = s.read(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// No website the person visits opens Remote Play on their own computer: a page of another site,
/// one in a frame with no origin, one served by another program on this computer (another port),
/// one whose scheme differs but names another host, and one that pointed its own name at
/// 127.0.0.1 (then the browser calls it the same site) are all refused before the socket opens.
#[tokio::test(flavor = "multi_thread")]
async fn no_website_opens_the_remote_play_socket() {
    let a = start(state(None)).await;
    let port = a.port();
    let other_port = if port == 8080 { 8081 } else { 8080 };
    let path = "/api/ps4/rp/ws?addr=192.0.2.9";
    let here = a.to_string();
    for (host, origin) in [
        (here.clone(), "https://example.com".to_string()),
        (here.clone(), "null".to_string()),
        (here.clone(), "file://".to_string()),
        (here.clone(), format!("http://127.0.0.1:{other_port}")),
        (here.clone(), "http://127.0.0.1".to_string()),
        (here.clone(), format!("http://127.0.0.1.example.com:{port}")),
        (here.clone(), format!("http://example.com@127.0.0.1:{port}")),
        (here.clone(), "tauri://localhost.example.com".to_string()),
        // DNS re-pointing: Origin and Host agree, and the name is not this engine's.
        (
            format!("evil.example:{port}"),
            format!("http://evil.example:{port}"),
        ),
    ] {
        let line = upgrade_status_as(a, path, &host, &origin).await;
        assert!(line.contains(" 403 "), "{host} {origin}: {line}");
    }
    // The buttons and the keyboard by plain requests are refused the same way.
    for p in [
        "/api/ps4/rp/input",
        "/api/ps4/rp/keyboard",
        "/api/ps4/rp/start",
        "/api/ps4/rp/stop",
    ] {
        let mut req = axum::http::Request::builder()
            .method("POST")
            .uri(p)
            .header("host", here.as_str())
            .header("origin", "https://example.com")
            .header("content-type", "text/plain")
            .body(axum::body::Body::from(r#"{"addr":"192.0.2.9"}"#))
            .unwrap();
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo::<SocketAddr>(
                "127.0.0.1:5000".parse().unwrap(),
            ));
        let resp = app(state(None), &net::NetConfig::default())
            .oneshot(req)
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 403, "{p}");
    }
}

/// A Play Together guest or anyone else on the network (the engine listening beyond this
/// computer, no `PS4UPLOAD_ALLOW_IP` entry) reaches the guest pages and nothing of Remote Play.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_on_the_network_reaches_no_remote_play_route() {
    let cfg = net::NetConfig::default();
    for peer in ["192.168.1.77:4000", "203.0.113.9:4000", "[fe80::1]:4000"] {
        for (method, p) in [
            ("GET", "/api/ps4/rp/ws?addr=192.0.2.9"),
            ("GET", "/api/ps4/rp/session?addr=192.0.2.9"),
            ("GET", "/api/ps4/rp/live.ts?addr=192.0.2.9"),
            ("POST", "/api/ps4/rp/start"),
            ("POST", "/api/ps4/rp/stop"),
            ("POST", "/api/ps4/rp/input"),
            ("POST", "/api/ps4/rp/keyboard"),
            ("POST", "/api/ps4/rp/passcode"),
            ("GET", "/api/join/room"),
            ("POST", "/api/join/kick"),
        ] {
            let (code, v) = call_as(
                app(state(None), &cfg),
                peer,
                method,
                p,
                r#"{"addr":"192.0.2.9"}"#,
            )
            .await;
            assert_eq!(
                (code, v["reason"].as_str()),
                (403, Some("not_allowed")),
                "{peer} {method} {p}: {v}"
            );
        }
        // A guest path with something after or before it is no route at all (the engine does
        // not fold `..` or letter case), so it is not a way in either.
        for p in [
            "/api/join/ws/../../ps4/rp/session?addr=192.0.2.9",
            "/join/../api/ps4/rp/session?addr=192.0.2.9",
            "/API/ps4/rp/session?addr=192.0.2.9",
            "/api/join/ws/",
        ] {
            let (code, v) = call_as(app(state(None), &cfg), peer, "GET", p, "").await;
            assert!(matches!(code, 403 | 404), "{peer} {p}: {code} {v}");
        }
        // The guest page itself answers them.
        let (code, _) = call_as(app(state(None), &cfg), peer, "GET", "/join", "").await;
        assert_ne!(code, 403, "{peer}");
    }
}

/// Every path the engine answers, with the method it answers: the documented API, the pages, the
/// MCP endpoint and Minion's pages.
fn every_route() -> Vec<(String, String)> {
    let mut all = crate::openapi::operations();
    for (m, p) in [
        ("GET", "/"),
        ("GET", "/index.html"),
        ("GET", "/assets/index.js"),
        ("GET", "/health"),
        ("GET", "/desc.xml"),
        ("GET", "/scpd.xml"),
        ("GET", "/ws"),
        ("GET", "/mcp"),
        ("POST", "/mcp"),
        ("DELETE", "/mcp"),
        ("GET", "/api/openapi.json"),
    ] {
        all.push((m.into(), p.into()));
    }
    all.into_iter()
        .map(|(m, p)| {
            // `{id}` as a real request has it.
            let path = p
                .split('/')
                .map(|seg| if seg.starts_with('{') { "x1" } else { seg })
                .collect::<Vec<_>>()
                .join("/");
            (m.to_ascii_uppercase(), path)
        })
        .collect()
}

/// The engine listens on every interface: a computer, phone or console on the network reaches the
/// guest paths (each with a check of its own) and is refused everything else, however it says who
/// it is and as a WebSocket too.
#[tokio::test(flavor = "multi_thread")]
async fn the_network_reaches_only_the_guest_paths() {
    let app = app(state(None), &net::NetConfig::default());
    let routes = every_route();
    assert!(routes.len() > 250, "{} routes", routes.len());

    let open: std::collections::BTreeSet<&str> = routes
        .iter()
        .map(|(_, p)| p.as_str())
        .filter(|p| net::guest_path(p, ""))
        .collect();
    let want = [
        "/api/join/bridge",
        "/api/join/preview",
        "/api/join/probe",
        "/api/join/signal",
        "/api/join/ws",
        "/api/pad/ws",
        "/api/play/app",
        "/api/share/ws",
        "/api/support",
    ];
    // What the OpenAPI document lists of them; the pages are checked below.
    for p in &open {
        assert!(
            want.contains(p)
                || ["/join", "/pad", "/share"].contains(p)
                || p.starts_with("/app-icon/")
                || crate::join_lang::is_lang_path(p),
            "{p} is open to the network: add it here on purpose, or take it off guest_path"
        );
    }
    for p in want.iter().chain(&["/join", "/pad", "/share"]) {
        assert!(net::guest_path(p, ""), "{p}");
    }

    // Who a request may claim to be.
    let claims: &[&[(&str, &str)]] = &[
        &[("host", "192.168.1.10:19310")],
        &[("host", "127.0.0.1:19310")],
        &[
            ("host", "localhost:19310"),
            ("origin", "tauri://localhost"),
            ("x-forwarded-for", "127.0.0.1"),
            ("x-forwarded-host", "localhost"),
            ("x-real-ip", "127.0.0.1"),
            ("forwarded", "for=127.0.0.1;host=localhost"),
            ("via", "1.1 localhost"),
        ],
        &[
            ("host", "192.168.1.10:19310"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-version", "13"),
            ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ],
    ];
    for peer in [
        "192.168.1.77:4000",
        "[::ffff:192.168.1.77]:4000",
        "[fe80::1]:4000",
        "203.0.113.9:4000",
        "0.0.0.0:4000",
    ] {
        for claim in claims {
            for (method, path) in &routes {
                // A preflight is no way round either.
                for method in [method.as_str(), "OPTIONS"] {
                    if net::guest_path(path, "") {
                        continue;
                    }
                    let mut req = axum::http::Request::builder().method(method).uri(path);
                    for (k, v) in *claim {
                        req = req.header(*k, *v);
                    }
                    let mut req = req.body(axum::body::Body::empty()).unwrap();
                    req.extensions_mut()
                        .insert(axum::extract::ConnectInfo::<SocketAddr>(
                            peer.parse().unwrap(),
                        ));
                    let resp = app.clone().oneshot(req).await.unwrap();
                    let code = resp.status().as_u16();
                    let b = axum::body::to_bytes(resp.into_body(), 1 << 16)
                        .await
                        .unwrap();
                    // A path no build mounts here is no route at all.
                    let api = path.starts_with("/api/") || path == "/mcp";
                    if !api && code == 404 {
                        continue;
                    }
                    let v: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default();
                    assert_eq!(
                        (code, v["reason"].as_str()),
                        (403, Some("not_allowed")),
                        "{peer} {method} {path} {claim:?}"
                    );
                }
            }
        }
    }

    // Minion is off: its pages answer nobody on the network.
    let (code, _) = call_as(app.clone(), "192.168.1.77:4000", "GET", "/minion", "").await;
    assert!(matches!(code, 403 | 404), "{code}");
    // This computer still uses all of it, by either of its own addresses.
    for peer in ["127.0.0.1:4000", "[::1]:4000", "[::ffff:127.0.0.1]:4000"] {
        let (code, v) = call_as(app.clone(), peer, "GET", "/api/version", "").await;
        assert_eq!(code, 200, "{peer}: {v}");
    }
    // The pages made for the network answer it.
    for path in ["/join", "/pad", "/share"] {
        let (code, _) = call_as(app.clone(), "192.168.1.77:4000", "GET", path, "").await;
        assert_eq!(code, 200, "{path}");
    }
}

/// The same over a real connection: nothing a caller writes changes where it connects from.
#[tokio::test(flavor = "multi_thread")]
async fn every_interface_still_answers_this_computer() {
    let l = net::listen("0.0.0.0:0".parse().unwrap()).await.unwrap();
    let port = l.local_addr().unwrap().port();
    let app = app(state(None), &net::NetConfig::default());
    tokio::spawn(async move {
        let _ = axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    let a = SocketAddr::from(([127, 0, 0, 1], port));
    let (code, v) = req(a, "GET", "/api/version", b"").await;
    assert_eq!(code, 200, "{v}");
}
