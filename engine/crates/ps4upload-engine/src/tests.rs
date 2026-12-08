//! Route smoke tests: the API on 127.0.0.1:0 in-process, a stand-in helper (AVA1 node) and a
//! stand-in loader on loopback. Nothing here reaches a real console or the LAN.

use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::time::Duration;

use ps4upload_ava1::test_node::{TestNode, NODE_VERSION};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

fn state(client: Option<Arc<Client>>) -> AppState {
    AppState {
        client,
        // Discovery goes nowhere unless a test points it at a stand-in.
        discover: Some((Vec::new(), "127.0.0.1:0".into())),
        lifecycle: Arc::new(Lifecycle {
            refused_retry: Duration::ZERO,
            evict_budget: Duration::from_secs(2),
            evict_grace: Duration::from_millis(20),
            exit_wait: Duration::from_millis(200),
            life_wait: Duration::from_millis(200),
            life_settle: Duration::from_millis(10),
            no_life_settle: Duration::from_millis(50),
            poll: Duration::from_millis(20),
            probe: Duration::from_millis(200),
            ..Lifecycle::default()
        }),
        helper_elf: None,
    }
}

/// Serves `st` on 127.0.0.1:0; the base address.
async fn start(st: AppState) -> SocketAddr {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(serve(l, st));
    addr
}

/// One HTTP/1.1 request; the status and the JSON body.
async fn req(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, serde_json::Value) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out);
    let code = text[9..12].parse().unwrap();
    let (_, json) = text.split_once("\r\n\r\n").unwrap();
    (
        code,
        serde_json::from_str(json).unwrap_or(serde_json::Value::Null),
    )
}

fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
async fn version_answers() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/version", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["version"], VERSION);
    assert_eq!(v["name"], "ps4upload-engine");
}

#[tokio::test(flavor = "multi_thread")]
async fn discover_lists_a_stand_in_ps4() {
    let fake = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = fake.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        fake.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        while let Ok((_, from)) = fake.recv_from(&mut buf) {
            let _ = fake.send_to(
                b"HTTP/1.1 620 Server Standby\nhost-type:PS4\nhost-name:Pro\nsystem-version:09008031\n",
                from,
            );
        }
    });
    let mut st = state(None);
    st.discover = Some((vec![target], "127.0.0.1:0".into()));
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/consoles/discover?timeout_ms=800", b"").await;
    assert_eq!(code, 200, "{v}");
    let c = &v["consoles"][0];
    assert_eq!(c["ip"], "127.0.0.1");
    assert_eq!(c["host_name"], "Pro");
    assert_eq!(c["code"], 620);
}

#[tokio::test(flavor = "multi_thread")]
async fn status_list_and_shutdown_reach_the_helper() {
    let node = TestNode::start().await;
    node.put("/data/a.txt", b"hi".to_vec());
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["version"], NODE_VERSION);
    assert_eq!(v["firmware"], "9.00");
    assert_eq!(v["platform"], "ps4");
    assert_eq!(v["caps"]["data"], 1);

    let (code, v) = req(a, "GET", "/api/ps4/fs/list?addr=127.0.0.1&path=/data", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["entries"][0]["name"], "a.txt");
    assert_eq!(v["entries"][0]["kind"], "file");
    assert_eq!(v["more"], false);

    let (code, _) = req(a, "GET", "/api/ps4/fs/list?addr=127.0.0.1&path=data", b"").await;
    assert_eq!(code, 400);

    let (code, v) = req(a, "POST", "/api/ps4/shutdown?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(node.shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_are_json_with_a_reason() {
    let node = TestNode::start().await;
    let dir = node.scratch().join("other");
    let client = Client::open(&dir).unwrap().with_port(closed_port());
    let a = start(state(Some(Arc::new(client)))).await;
    let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 502);
    assert_eq!(v["reason"], "helper_not_running");
    assert!(v["error"].as_str().unwrap().contains("9120"));

    let (code, v) = req(a, "GET", "/api/ps4/status", b"").await;
    assert_eq!(code, 400);
    assert_eq!(v["error"], "missing addr");

    let b = start(state(None)).await;
    let (code, _) = req(b, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 503);
}

/// A stand-in loader on 127.0.0.1: the bytes of one connection.
fn fake_loader() -> (u16, std::thread::JoinHandle<Vec<u8>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut v = Vec::new();
        s.read_to_end(&mut v).unwrap();
        v
    });
    (port, h)
}

#[tokio::test(flavor = "multi_thread")]
async fn payload_send_streams_the_body() {
    let (port, loader) = fake_loader();
    let a = start(state(None)).await;
    let image = b"\x7FELF and the rest".to_vec();
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payload/send?host=127.0.0.1&port={port}"),
        &image,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["bytes"], image.len());
    assert_eq!(v["helper"], false);
    assert_eq!(loader.join().unwrap(), image);
}

#[tokio::test(flavor = "multi_thread")]
async fn payload_send_stops_the_running_helper_first() {
    let node = TestNode::start().await;
    let (port, loader) = fake_loader();
    let mut st = state(Some(node.client.clone()));
    st.lifecycle = Arc::new(Lifecycle {
        helper_port: node.port,
        life_port: closed_port(),
        ..(*st.lifecycle).clone()
    });
    let a = start(st).await;
    let image = b"\x7FELF...PS4UPLOAD_HELPER_VERSION=0.1.0;".to_vec();
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payload/send?host=127.0.0.1&port={port}"),
        &image,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["helper"], true);
    assert_eq!(v["evicted"], true);
    assert_eq!(node.shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
    // No trust slot in this stand-in image: sent as it is.
    assert_eq!(loader.join().unwrap(), image);
}

#[tokio::test(flavor = "multi_thread")]
async fn payload_send_guards() {
    let a = start(state(None)).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/payload/send?host=127.0.0.1&port=1",
        b"MZ..",
    )
    .await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("not an ELF"));
    // No body and no helper next to the engine.
    let (code, _) = req(a, "POST", "/api/payload/send?host=127.0.0.1&port=1", b"").await;
    assert_eq!(code, 404);
    let (code, _) = req(a, "POST", "/api/payload/send", b"\x7FELF").await;
    assert_eq!(code, 400);

    let mut st = state(None);
    st.lifecycle = Arc::new(Lifecycle {
        max_bytes: 8,
        ..Lifecycle::default()
    });
    let b = start(st).await;
    let (code, v) = req(
        b,
        "POST",
        "/api/payload/send?host=127.0.0.1&port=1",
        b"\x7FELF too long",
    )
    .await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("too large"));
}

#[test]
fn the_cli_checks_its_arguments() {
    assert_eq!(send_payload_cli(&["--port".into(), "x".into()]), 2);
    assert_eq!(send_payload_cli(&["--host".into(), "127.0.0.1".into()]), 2);
    assert_eq!(send_payload_cli(&["--bogus".into()]), 2);
}

/// The response headers of a GET with `origin`, lower-cased.
async fn headers_with_origin(addr: SocketAddr, origin: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "GET /api/version HTTP/1.1\r\nHost: {addr}\r\nOrigin: {origin}\r\nConnection: close\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out).to_lowercase();
    text.split_once("\r\n\r\n").unwrap().0.to_string()
}

/// The app's own pages may call the API; another site gets no CORS headers.
#[tokio::test]
async fn cors_allows_the_app_and_nothing_else() {
    let addr = start(state(None)).await;
    for ok in [
        "tauri://localhost",
        "http://tauri.localhost",
        "http://127.0.0.1:1430",
    ] {
        let h = headers_with_origin(addr, ok).await;
        assert!(
            h.contains(&format!("access-control-allow-origin: {ok}")),
            "{ok}: {h}"
        );
    }
    let h = headers_with_origin(addr, "https://evil.example").await;
    assert!(!h.contains("access-control-allow-origin"), "{h}");
}
