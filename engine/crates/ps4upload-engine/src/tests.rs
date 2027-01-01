//! Route smoke tests: the API on 127.0.0.1:0 in-process, a stand-in helper (AVA1 node) and a
//! stand-in loader on loopback. Nothing here reaches a real console or the LAN.

use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::time::Duration;

use ps4upload_ava1::test_node::{TestNode, NODE_VERSION};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use serde_json::json;

use super::*;

pub(crate) fn state(client: Option<Arc<Client>>) -> AppState {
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
        transfers: Arc::default(),
        data_dir: None,
        report_dir: None,
        games: Arc::default(),
        pkg_host: Arc::default(),
        library: Arc::default(),
        rp: Arc::default(),
        sending: Arc::default(),
        payload_waits: Arc::default(),
        // The update check goes nowhere unless a test points it at a stand-in.
        updates: Arc::new(update::Updates::new("http://127.0.0.1:9/releases")),
        scans: Arc::default(),
        fpkg: Arc::default(),
        experimental: Arc::default(),
        queue: Arc::new(queue::Queue::quick()),
        archive_links: Arc::default(),
        archive_passwords: Arc::default(),
        saves_auto: Arc::new(saves_auto::AutoBackup::quick(None)),
        play: Arc::default(),
        cheats_live: Arc::default(),
        schedules: Arc::new(schedules::Schedules::quick()),
        // No data folder: nothing kept, and nothing sent.
        alerts: Arc::default(),
        // Discovery is silent unless a test brings its own.
        looks: Arc::new(console_look::Looks::asking(Arc::new(|_| None))),
        home_assistant: Arc::default(),
        speed_tests: Arc::default(),
        minion: Arc::default(),
    }
}

/// Serves `st` on 127.0.0.1:0; the base address.
async fn start(st: AppState) -> SocketAddr {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(serve(l, st));
    addr
}

/// One HTTP/1.1 request: the status, the headers (lower-cased) and the raw body. A body that
/// starts with `{` is sent as JSON.
async fn raw(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, String, Vec<u8>) {
    raw_with(addr, method, path, "", body).await
}

/// [`raw`] with more headers, each ending in `\r\n`.
async fn raw_with(
    addr: SocketAddr,
    method: &str,
    path: &str,
    more: &str,
    body: &[u8],
) -> (u16, String, Vec<u8>) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let ctype = if body.first() == Some(&b'{') {
        "Content-Type: application/json\r\n"
    } else {
        ""
    };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n{more}{ctype}Content-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_lowercase();
    let code = head[9..12].parse().unwrap();
    let mut body = out[split + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    (code, head, body)
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let nl = b.windows(2).position(|w| w == b"\r\n").unwrap();
        let n = usize::from_str_radix(std::str::from_utf8(&b[..nl]).unwrap().trim(), 16).unwrap();
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&b[nl + 2..nl + 2 + n]);
        b = &b[nl + 2 + n + 2..];
    }
}

/// One HTTP/1.1 request; the status and the JSON body.
async fn req(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, serde_json::Value) {
    let (code, _, body) = raw(addr, method, path, body).await;
    (
        code,
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    )
}

/// A port nothing answers on. Below the range the system hands out for port 0 (32768 on Linux,
/// 49152 on macOS and Windows), so no other test is given it meanwhile.
fn closed_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let base = 21000 + (std::process::id() % 8000) as u16;
    loop {
        let port = base + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1000;
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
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
async fn the_api_describes_itself() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/openapi.json", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["openapi"], "3.1.0");
    assert_eq!(v["info"]["version"], VERSION);
    assert!(v["paths"]["/api/ps4/fs/list"]["get"].is_object());
}

/// The MCP server through the real router: its tools call the engine's own routes in-process.
#[tokio::test(flavor = "multi_thread")]
async fn the_mcp_server_answers_and_its_tools_reach_the_api() {
    let a = start(state(None)).await;
    let call = |id: u32, method: &str, params: serde_json::Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
    };
    let (code, v) = req(
        a,
        "POST",
        "/mcp",
        call(1, "tools/list", json!({})).as_bytes(),
    )
    .await;
    assert_eq!(code, 200);
    let names: Vec<&str> = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"files_list") && names.contains(&"api_request"));

    let body = call(
        2,
        "tools/call",
        json!({"name": "engine_version", "arguments": {}}),
    );
    let (code, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_eq!(code, 200);
    assert_eq!(v["result"]["structuredContent"]["version"], VERSION);

    // A PS4 tool with no data folder: the engine's own refusal, as a tool error.
    let body = call(
        3,
        "tools/call",
        json!({"name": "files_list", "arguments": {"console": "192.0.2.1", "path": "/data"}}),
    );
    let (code, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_eq!(code, 200);
    assert_eq!(v["result"]["isError"], true);

    let (code, v) = req(a, "GET", "/api/mcp/access", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["read_only"], false);
}

/// Launching and closing games stay refused until the owner's switch is on, from the API and from
/// the MCP tools; an agent cannot flip the switch.
#[tokio::test(flavor = "multi_thread")]
async fn launching_games_waits_for_the_owners_switch() {
    let a = start(state(None)).await;
    let launch = br#"{"addr": "192.0.2.1", "title_id": "CUSA12345"}"#;
    let (code, v) = req(a, "POST", "/api/ps4/apps/launch", launch).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("experimental_off"))
    );
    let (code, v) = req(a, "POST", "/api/ps4/apps/stop", br#"{"addr": "192.0.2.1"}"#).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("experimental_off"))
    );

    let call = |id: u32, name: &str, args: serde_json::Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}})
            .to_string()
    };
    let body = call(
        1,
        "games_launch",
        json!({"console": "192.0.2.1", "title_id": "CUSA12345"}),
    );
    let (_, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_eq!(v["result"]["isError"], true);
    assert!(v["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Settings › Experimental"));
    // An agent asking the API to turn it on is refused.
    let body = call(
        2,
        "api_request",
        json!({"method": "PUT", "path": "/api/settings/experimental", "body": {"launch_games": true}}),
    );
    let (_, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_eq!(v["result"]["isError"], true);
    let (_, v) = req(a, "GET", "/api/settings/experimental", b"").await;
    assert_eq!(v["launch_games"], false);

    // The owner turns it on in the app: the call goes on to the PS4 (no data folder here, so
    // the engine's own refusal for that).
    let (code, v) = req(
        a,
        "PUT",
        "/api/settings/experimental",
        br#"{"launch_games": true}"#,
    )
    .await;
    assert_eq!((code, v["launch_games"].as_bool()), (200, Some(true)));
    let (code, v) = req(a, "POST", "/api/ps4/apps/launch", launch).await;
    assert_ne!(v["reason"].as_str(), Some("experimental_off"), "{code} {v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn discover_takes_private_networks_to_sweep_only() {
    // A stand-in that never answers: the sweep of the real network is not run in tests.
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut st = state(None);
    st.discover = Some((vec![silent.local_addr().unwrap()], "127.0.0.1:0".into()));
    let a = start(st).await;
    let (code, v) = req(
        a,
        "GET",
        "/api/consoles/discover?timeout_ms=50&subnets=192.168.7.0/24,10.0.0.9",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["swept"], json!(["192.168.7.0/24", "10.0.0.0/24"]));
    let (code, v) = req(a, "GET", "/api/consoles/discover?subnets=8.8.8.0/24", b"").await;
    assert_eq!(code, 400, "{v}");
    assert!(v["error"].as_str().unwrap_or("").contains("private"), "{v}");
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
    assert_eq!(c["addr"], "127.0.0.1");
    assert_eq!(c["name"], "Pro");
    assert_eq!(c["firmware"], "9.00");
    assert_eq!(c["status"], "standby");
    assert_eq!(c["helper_running"], false);
}

/// The helper of a PS4 that does not answer discovery (Remote Play off) is found by its port.
#[tokio::test(flavor = "multi_thread")]
async fn discover_finds_a_helper_with_remote_play_off() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let ports = crate::find_helper::tests::stand_in(b"PS4Upload 0.0.9\n").await;
    let mut st = state(None);
    st.discover = Some((vec![silent.local_addr().unwrap()], "127.0.0.1:0".into()));
    st.lifecycle = std::sync::Arc::new(ps4upload_core::payload::Lifecycle {
        helper_port: ports.helper,
        life_port: ports.life,
        ..(*st.lifecycle).clone()
    });
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/consoles/discover?timeout_ms=50", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        v["consoles"],
        json!([{"ip": "127.0.0.1", "addr": "127.0.0.1", "name": "", "firmware": null,
                "status": "on", "helper_running": true, "helper_version": "0.0.9"}])
    );
    // In a hurry: no wait for the PS4s that only answer discovery.
    let t = std::time::Instant::now();
    let (code, v) = req(
        a,
        "GET",
        "/api/consoles/discover?timeout_ms=5000&quick=1",
        b"",
    )
    .await;
    assert_eq!((code, v["consoles"].as_array().unwrap().len()), (200, 1));
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

/// A helper that refuses this engine: one from before the device list has to be sent again, a
/// newer one waits for someone's Allow.
#[tokio::test(flavor = "multi_thread")]
async fn status_says_why_a_helper_does_not_let_us_in() {
    for (line, why) in [
        (&b""[..], "closed"),
        (&b"PS4Upload 0.0.9\n"[..], "approval"),
    ] {
        let node = TestNode::start().await;
        let stranger = Arc::new(node.stranger("stranger"));
        let mut st = state(Some(stranger));
        st.lifecycle = std::sync::Arc::new(ps4upload_core::payload::Lifecycle {
            life_port: crate::find_helper::tests::stand_in(line).await.life,
            ..(*st.lifecycle).clone()
        });
        let a = start(st).await;
        let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(
            (v["why"].as_str(), v["paired"].as_bool()),
            (Some(why), Some(false)),
            "{v}"
        );
        assert_eq!(v["version"].as_str().is_some(), why == "approval");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn status_list_and_shutdown_reach_the_helper() {
    let node = TestNode::start().await;
    node.put("/data/a.txt", b"hi".to_vec());
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["version"], NODE_VERSION);
    assert_eq!(v["ok"], true);
    assert_eq!(v["paired"], true);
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

/// A search walks the PS4's folders with fs.list as a job: started, followed, stopped.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_finds_names_under_a_folder() {
    let node = TestNode::start().await;
    node.put("/data/pkg/Game One.pkg", b"1".to_vec());
    node.put("/data/pkg/sub/game-two.PKG", b"22".to_vec());
    node.put("/data/pkg/sub/notes.txt", b"n".to_vec());
    node.put("/data/ps4upload/helper.pkg", b"h".to_vec());
    let a = start(state(Some(node.client.clone()))).await;

    let body = json!({"addr": "127.0.0.1", "path": "/data", "pattern": "*.pkg"}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/search", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let mut v = serde_json::Value::Null;
    for _ in 0..200 {
        let (code, got) = req(a, "GET", &format!("/api/ps4/search/{id}"), b"").await;
        assert_eq!(code, 200, "{got}");
        v = got;
        if v["state"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(v["state"], "done", "{v}");
    let mut found: Vec<&str> = v["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["path"].as_str().unwrap())
        .collect();
    found.sort();
    // The helper's own folder is not walked.
    assert_eq!(
        found,
        ["/data/pkg/Game One.pkg", "/data/pkg/sub/game-two.PKG"]
    );
    assert_eq!(v["stopped_by"], serde_json::Value::Null);
    let (code, v) = req(a, "POST", &format!("/api/ps4/search/{id}/cancel"), b"").await;
    assert_eq!(code, 200, "{v}");

    // A folder that is not there is the answer at once; so is a search for nothing.
    let body = json!({"addr": "127.0.0.1", "path": "/data/none", "pattern": "x"}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/search", body.as_bytes()).await;
    assert_eq!(code, 404, "{v}");
    let body = json!({"addr": "127.0.0.1", "path": "/data", "pattern": "**"}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/search", body.as_bytes()).await;
    assert_eq!(code, 400, "{v}");
    let (code, v) = req(a, "GET", "/api/ps4/search/nope", b"").await;
    assert_eq!(code, 404);
    assert_eq!(v["reason"], "not_found");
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
    assert!(v["error"].as_str().unwrap().contains("9130"));

    let (code, v) = req(a, "GET", "/api/ps4/status", b"").await;
    assert_eq!(code, 400);
    assert_eq!(v["error"], "missing addr");
    assert_eq!(v["reason"], "bad_request");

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
    // No body and no helper next to the engine: the built-in helper when this build has one (sent
    // to port 1, where nothing answers), else nothing to send.
    let (code, _) = req(a, "POST", "/api/payload/send?host=127.0.0.1&port=1", b"").await;
    assert_eq!(
        code,
        if crate::bundled_helper().is_some() {
            502
        } else {
            404
        }
    );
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

#[tokio::test(flavor = "multi_thread")]
async fn a_send_nothing_answers_says_loader_closed() {
    let dir = TempDir::new("payload-closed");
    let mut st = state(None);
    st.lifecycle = Arc::new(Lifecycle {
        refused_retry: Duration::ZERO,
        ..(*st.lifecycle).clone()
    });
    let a = start(st).await;
    let port = closed_port();
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payload/send?host=127.0.0.1&port={port}"),
        b"\x7FELF and the rest",
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("loader_closed")),
        "{v}"
    );
    assert!(
        v["error"].as_str().unwrap().contains(&port.to_string()),
        "{v}"
    );
    let path = dir.file("tool.elf", b"\x7FELF a user's payload");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/payloads/send",
        &body(json!({ "addr": "127.0.0.1", "path": path, "port": port })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("loader_closed")),
        "{v}"
    );
}

/// A temporary folder for a test's files (removed when dropped).
pub(crate) struct TempDir(pub(crate) std::path::PathBuf);

impl TempDir {
    pub(crate) fn new(tag: &str) -> TempDir {
        let p = crate::test_tmp::temp_path(format!(
            "ps4upload-test-{tag}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payload_file_goes_to_the_loader() {
    let dir = TempDir::new("payload-elf");
    let image = b"\x7FELF a user's payload".to_vec();
    let path = dir.file("tool.elf", &image);
    let (port, loader) = fake_loader();
    let a = start(state(None)).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/payloads/send",
        &body(json!({ "addr": "127.0.0.1", "path": path, "port": port })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["bytes"], image.len());
    assert_eq!(v["port"], port);
    assert_eq!(v["helper"], false);
    assert_eq!(loader.join().unwrap(), image);

    // A .bin that is not an ELF goes as it is to a port other than 9021.
    let raw_bin = b"raw code".to_vec();
    let path = dir.file("raw.BIN", &raw_bin);
    let (port, loader) = fake_loader();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/payloads/send",
        &body(json!({ "addr": "127.0.0.1", "path": path, "port": port })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["bytes"], raw_bin.len());
    assert_eq!(loader.join().unwrap(), raw_bin);
}

/// GoldHEN's loader before it knew ELF files runs raw code only: the ELF loader then goes there
/// with start code in front of it, and nothing else does.
#[tokio::test(flavor = "multi_thread")]
async fn the_elf_loader_goes_as_raw_code_when_asked() {
    crate::logs::init(None);
    let dir = TempDir::new("payload-raw");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, own) = req(a, "POST", "/api/payloads/elf-loader", b"").await;
    assert_eq!(code, 200, "{own}");
    let path = own["path"].as_str().unwrap().to_string();
    let elf = std::fs::read(&path).unwrap();
    assert!(ps4upload_core::payload::is_elf(&elf));
    let send = |v: serde_json::Value| async move {
        req(a, "POST", "/api/ps4/payloads/send", &body(v)).await
    };

    let (port, loader) = fake_loader();
    let (code, v) =
        send(json!({ "addr": "127.0.0.1", "path": path, "port": port, "raw": true })).await;
    assert_eq!(code, 200, "{v}");
    let got = loader.join().unwrap();
    assert_eq!(v["bytes"], got.len());
    assert_eq!(v["helper"], false);
    // Start code, the lean build, its length: how the ELF loader's own elfldr.bin is made.
    let lean = crate::own_loader::LEAN;
    assert!(!ps4upload_core::payload::is_elf(&got));
    let start = got.len() - lean.len() - 4;
    assert!(start > 0);
    assert_eq!(&got[start..got.len() - 4], lean);
    assert_eq!(got[got.len() - 4..], (lean.len() as u32).to_le_bytes());
    // The log says which build went out.
    let named = format!(
        "elfldr.elf (sha256 {}…), made raw code",
        &crate::payload_catalog::sha256_hex(lean)[..12]
    );
    let (_, log) = req(a, "GET", "/api/logs/recent?limit=2000", b"").await;
    assert!(
        log["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["message"].as_str().is_some_and(|m| m.contains(&named))),
        "{named}"
    );

    // Without `raw` the same file goes as the ELF it is.
    let (port, loader) = fake_loader();
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": path, "port": port })).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(loader.join().unwrap(), elf);

    // A release of it kept in Payloads counts as well.
    let kept = dir.0.join("payloads").join("elfldr");
    std::fs::create_dir_all(kept.join("v0.7")).unwrap();
    let release = kept.join("v0.7").join("elfldr.elf");
    std::fs::write(&release, b"\x7FELF a release of the loader").unwrap();
    std::fs::write(
        kept.join("versions.json"),
        json!({ "current": "v0.7", "versions": [{ "tag": "v0.7", "file": "elfldr.elf",
            "path": release.to_string_lossy(), "size": 28, "downloaded_at": 1 }] })
        .to_string(),
    )
    .unwrap();
    let (port, loader) = fake_loader();
    let (code, v) = send(
        json!({ "addr": "127.0.0.1", "path": release.to_string_lossy(), "port": port, "raw": true }),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(loader.join().unwrap(), crate::own_loader::second_try());

    // Nothing listens on `closed`: a guard that let a send through would fail differently (502).
    let closed = closed_port();
    // Any other ELF is not made raw code: the start code is the ELF loader's.
    let other = dir.file("tool.elf", b"\x7FELF a user's payload");
    let (code, v) =
        send(json!({ "addr": "127.0.0.1", "path": other, "port": closed, "raw": true })).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    assert!(v["error"].as_str().unwrap().contains("ELF loader"), "{v}");
    // Port 9021 is an ELF loader's: raw code is not for it.
    let (code, v) =
        send(json!({ "addr": "127.0.0.1", "path": path, "port": 9021, "raw": true })).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    assert!(v["error"].as_str().unwrap().contains("9021"), "{v}");
    // A .elf that is no ELF stays refused.
    let not_elf = dir.file("broken.elf", b"not an ELF");
    let (code, v) =
        send(json!({ "addr": "127.0.0.1", "path": not_elf, "port": closed, "raw": true })).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    // A .bin that is raw code already goes as it is.
    let bin = dir.file("elfldr.bin", b"raw code already");
    let (port, loader) = fake_loader();
    let (code, v) =
        send(json!({ "addr": "127.0.0.1", "path": bin, "port": port, "raw": true })).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(loader.join().unwrap(), b"raw code already");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payload_send_checks_the_file_and_port_first() {
    let dir = TempDir::new("payload-guards");
    let a = start(state(None)).await;
    let send = |v: serde_json::Value| async move {
        req(a, "POST", "/api/ps4/payloads/send", &body(v)).await
    };
    // Nothing listens on `closed`: a guard that let a send through would fail differently (502).
    let closed = closed_port();
    let elf = dir.file("ok.elf", b"\x7FELF");

    let (code, v) = send(json!({ "path": elf, "port": closed })).await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
    let (code, _) = send(json!({ "addr": "127.0.0.1", "port": closed })).await;
    assert_eq!(code, 400);
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": elf, "port": 0 })).await;
    assert_eq!(code, 400, "{v}");
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": elf, "port": 70000 })).await;
    assert_eq!(code, 400, "{v}");

    // Only .elf and .bin files are read.
    let key = dir.file("id_ed25519", b"\x7FELF");
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": key, "port": closed })).await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains(".elf or .bin"), "{v}");

    // A missing file.
    let gone = dir.0.join("gone.elf").to_string_lossy().into_owned();
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": gone, "port": closed })).await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));

    // A .elf without the ELF header.
    let fake = dir.file("fake.elf", b"MZ\x90\x00");
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": fake, "port": closed })).await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("not an ELF"), "{v}");

    // A raw .bin to the ELF loader's port (9021) is refused before anything connects.
    let raw_bin = dir.file("raw.bin", b"raw code");
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": raw_bin })).await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("9021"), "{v}");

    // An ELF without section headers stops the ELF loader: refused before anything connects.
    let mut bare = vec![0u8; 256];
    bare[..4].copy_from_slice(b"\x7FELF");
    let bare = dir.file("bare.elf", &bare);
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": bare })).await;
    assert_eq!(code, 400);
    assert!(
        v["error"].as_str().unwrap().contains("section headers"),
        "{v}"
    );

    // Too large (a sparse file just over the cap).
    let big = dir.0.join("big.elf");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(payload::PAYLOAD_MAX_BYTES + 1).unwrap();
    drop(f);
    let big = big.to_string_lossy().into_owned();
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": big, "port": closed })).await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().contains("too large"), "{v}");

    // The loader is closed: nothing took the connection, nothing was sent.
    let (code, v) = send(json!({ "addr": "127.0.0.1", "path": elf, "port": closed })).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("loader_closed")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_payload_send_at_a_time_per_console() {
    let dir = TempDir::new("payload-busy");
    let path = dir.file("tool.elf", b"\x7FELF payload");
    let st = state(None);
    let sending = st.sending.clone();
    let a = start(st).await;
    let slot = sending.take("127.0.0.1").unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/payloads/send",
        &body(json!({ "addr": "127.0.0.1", "path": path, "port": closed_port() })),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{v}");
    // The helper's send shares the slot.
    let (code, _) = req(
        a,
        "POST",
        &format!("/api/payload/send?host=127.0.0.1&port={}", closed_port()),
        b"\x7FELF",
    )
    .await;
    assert_eq!(code, 409);
    drop(slot);
    // Another console is not held up, and the slot is free again after a send.
    let (port, loader) = fake_loader();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/payloads/send",
        &body(json!({ "addr": "127.0.0.1", "path": path, "port": port })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    loader.join().unwrap();
    assert!(sending.take("127.0.0.1").is_some());
}

/// A stand-in for GitHub's releases list on loopback: answers every request with `body`; the
/// URL to ask and how many requests came.
fn fake_releases(body: &'static str) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    fake_release_endpoints(body, None)
}

fn fake_release_endpoints(
    releases: &'static str,
    stable: Option<&'static str>,
) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::Write;
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases", l.local_addr().unwrap());
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).map(|n| n == 1).unwrap_or(false) {
                head.push(b[0]);
            }
            let (status, body) = if head.starts_with(b"GET /releases/latest ") {
                stable.map_or(("404 Not Found", "{}"), |body| ("200 OK", body))
            } else {
                ("200 OK", releases)
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, hits)
}

#[tokio::test(flavor = "multi_thread")]
async fn stable_updates_and_previews_use_separate_cached_releases() {
    let (url, hits) = fake_release_endpoints(
        r#"[{"tag_name":"v99.0.1","prerelease":true}]"#,
        Some(r#"{"tag_name":"v99.0.0","prerelease":false}"#),
    );
    let mut st = state(None);
    st.updates = Arc::new(update::Updates::new(&format!("{url}?per_page=20")));
    let a = start(st).await;
    for (channel, version) in [
        ("stable", "99.0.0"),
        ("prerelease", "99.0.1"),
        ("stable", "99.0.0"),
    ] {
        let (code, v) = req(
            a,
            "GET",
            &format!("/api/update/check?channel={channel}"),
            b"",
        )
        .await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["latest"], version);
        assert_eq!(v["prerelease"], channel == "prerelease");
    }
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_update_check_reads_the_releases_once_an_hour() {
    let (url, hits) = fake_releases(
        r#"[{"tag_name":"v99.0.0-beta.1","prerelease":true,"draft":false,
             "html_url":"https://github.com/phantomptr/ps4upload/releases/tag/v99.0.0-beta.1",
             "published_at":"2026-12-01T00:00:00Z"},
            {"tag_name":"v0.0.1","html_url":"https://github.com/phantomptr/ps4upload/releases/tag/v0.0.1"}]"#,
    );
    let mut st = state(None);
    st.updates = Arc::new(update::Updates::new(&url));
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/update/check", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["current"], VERSION);
    assert_eq!(v["latest"], "99.0.0-beta.1");
    assert_eq!(v["newer"], true);
    assert_eq!(v["prerelease"], true);
    assert_eq!(
        v["url"],
        "https://github.com/phantomptr/ps4upload/releases/tag/v99.0.0-beta.1"
    );
    // Kept: neither a second look nor a "check now" right after asks again.
    let (code, _) = req(a, "GET", "/api/update/check", b"").await;
    assert_eq!(code, 200);
    let (code, _) = req(a, "GET", "/api/update/check?refresh=1", b"").await;
    assert_eq!(code, 200);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_update_check_with_nothing_published_or_no_answer() {
    let (url, _) = fake_releases("[]");
    let mut st = state(None);
    st.updates = Arc::new(update::Updates::new(&url));
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/update/check", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["latest"], serde_json::Value::Null);
    assert_eq!(v["newer"], false);
    assert_eq!(v["url"], update::RELEASES_PAGE);
    let (code, v) = req(a, "GET", "/api/update/check?channel=stable", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["latest"], serde_json::Value::Null);

    let mut st = state(None);
    st.updates = Arc::new(update::Updates::new(&format!(
        "http://127.0.0.1:{}/releases",
        closed_port()
    )));
    let b = start(st).await;
    let (code, v) = req(b, "GET", "/api/update/check", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("unreachable")),
        "{v}"
    );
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

/// A web page on another site is refused outright (not only denied the answer); the engine's own
/// page (Origin = Host) is not.
#[tokio::test]
async fn a_page_on_another_site_is_refused() {
    let addr = start(state(None)).await;
    let h = headers_with_origin(addr, "https://evil.example").await;
    assert!(h.starts_with("http/1.1 403"), "{h}");
    let h = headers_with_origin(addr, &format!("http://{addr}")).await;
    assert!(h.starts_with("http/1.1 200"), "{h}");
}

/// The status line of one request with this `Host` and `Origin` (none when empty).
async fn status_as(addr: SocketAddr, method: &str, path: &str, host: &str, origin: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let origin = if origin.is_empty() {
        String::new()
    } else {
        format!("Origin: {origin}\r\n")
    };
    let body = if method == "PUT" { "{}" } else { "" };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Content-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// DNS rebinding: a page whose own name now points at 127.0.0.1 is same-origin to the browser.
/// Every route refuses that name, the owner's switches included, while the app's window, the web
/// UI and phone builds by address, and a self-hoster's own name keep working.
#[tokio::test]
async fn a_page_that_re_pointed_its_name_here_reaches_no_route() {
    let addr = start(state(None)).await;
    let port = addr.port();
    for (method, path) in [
        ("GET", "/api/version"),
        ("PUT", "/api/mcp/access"),
        ("PUT", "/api/settings/minion"),
        ("PUT", "/api/settings/experimental"),
        ("POST", "/mcp"),
    ] {
        for origin in [format!("http://evil.example:{port}"), String::new()] {
            let line =
                status_as(addr, method, path, &format!("evil.example:{port}"), &origin).await;
            assert!(line.contains(" 403 "), "{method} {path} {origin}: {line}");
        }
    }
    let ok = |host: String, origin: &'static str| async move {
        status_as(addr, "GET", "/api/version", &host, origin).await
    };
    // The desktop app's window.
    for origin in ["tauri://localhost", "http://tauri.localhost", ""] {
        let line = ok(format!("127.0.0.1:{port}"), origin).await;
        assert!(line.contains(" 200 "), "{origin}: {line}");
    }
    // The web UI (Docker) by the server's address or a .local name, and a phone build.
    let line = ok(format!("192.168.1.10:{port}"), "").await;
    assert!(line.contains(" 200 "), "{line}");
    let line = status_as(
        addr,
        "GET",
        "/api/version",
        &format!("nas.local:{port}"),
        &format!("http://nas.local:{port}"),
    )
    .await;
    assert!(line.contains(" 200 "), "{line}");
    let line = ok(format!("192.168.1.10:{port}"), "http://tauri.localhost").await;
    assert!(line.contains(" 200 "), "{line}");
    // A name the owner listed in PS4UPLOAD_ALLOW_HOST.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let own = l.local_addr().unwrap();
    let cfg = net::NetConfig {
        hosts: Arc::new(net::HostRules::parse("ps4.example.com")),
        ..Default::default()
    };
    tokio::spawn(serve_with(l, state(None), cfg));
    let line = status_as(
        own,
        "GET",
        "/api/version",
        "ps4.example.com",
        "https://ps4.example.com",
    )
    .await;
    assert!(line.contains(" 200 "), "{line}");
    let line = status_as(own, "GET", "/api/version", "evil.example", "").await;
    assert!(line.contains(" 403 "), "{line}");
}

/// Under `PS4UPLOAD_BASE_URL` the API answers below the prefix only.
#[tokio::test]
async fn the_api_answers_under_its_prefix() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    let cfg = net::NetConfig {
        base: "/ps4".into(),
        ..Default::default()
    };
    tokio::spawn(serve_with(l, state(None), cfg));
    let (code, v) = req(a, "GET", "/ps4/api/version", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["name"], "ps4upload-engine");
    let (code, _) = req(a, "GET", "/api/version", b"").await;
    assert_eq!(code, 404);
    let port = a.port();
    let probe =
        |base: &'static str| tokio::task::spawn_blocking(move || net::healthcheck(port, base));
    assert_eq!(probe("/ps4").await.unwrap(), 0);
    assert_eq!(probe("").await.unwrap(), 1);
}

/// With the app's build the engine serves its page, told its prefix, at the root and below one.
#[tokio::test]
async fn the_web_ui_page_knows_its_prefix() {
    let dist = TempDir::new("webui");
    std::fs::write(dist.0.join("index.html"), "<html><head></head></html>").unwrap();
    let ui = Arc::new(webui::WebUi::load(&dist.0).unwrap());
    for base in ["", "/ps4"] {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        let cfg = net::NetConfig {
            base: base.into(),
            webui: Some(ui.clone()),
            ..Default::default()
        };
        tokio::spawn(serve_with(l, state(None), cfg));
        for path in [format!("{base}/"), format!("{base}/index.html")] {
            let (code, head, body) = raw(a, "GET", &path, b"").await;
            assert_eq!(code, 200, "{path}");
            assert!(head.contains("content-type: text/html"), "{path}: {head}");
            let body = String::from_utf8_lossy(&body);
            let meta = format!("<meta name=\"ps4upload-base\" content=\"{base}\">");
            assert!(body.contains(&meta), "{path}: {body}");
        }
        let (code, _, _) = raw(a, "GET", &format!("{base}/api/nope"), b"").await;
        assert_eq!(code, 404);
        let (code, _) = req(a, "GET", &format!("{base}/api/version"), b"").await;
        assert_eq!(code, 200);
    }
}

async fn wait_for<F: Fn(&serde_json::Value) -> bool>(
    a: SocketAddr,
    id: &str,
    ok: F,
) -> serde_json::Value {
    // Up to about 40 s: a shared CI runner building another feature set at the same time has
    // taken more than 10 s here (tests::a_paused_upload_resumes_where_it_stopped...).
    let mut last = serde_json::Value::Null;
    for _ in 0..1600 {
        let (_, v) = req(a, "GET", "/api/transfers", b"").await;
        let t = v["transfers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .cloned()
            .unwrap();
        if ok(&t) {
            return t;
        }
        last = t;
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // The last state seen says why (still queued, failed, already done...).
    panic!("transfer {id} never got there; last seen: {last}");
}

fn body(v: serde_json::Value) -> Vec<u8> {
    v.to_string().into_bytes()
}

fn data(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 13 % 251) as u8).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn files_on_the_ps4() {
    let node = TestNode::start().await;
    node.put("/data/a.bin", data(600_000));
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/fs/stat?addr=127.0.0.1&path=/data/a.bin",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["name"].as_str(), v["kind"].as_str(), v["size"].as_u64()),
        (Some("a.bin"), Some("file"), Some(600_000))
    );
    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/fs/stat?addr=127.0.0.1&path=/data/none",
        b"",
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );

    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/fs/freespace?addr=127.0.0.1&path=/data",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["free"].as_u64().unwrap() > 0 && v["total"].as_u64().unwrap() > 0);

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/mkdir",
        &body(json!({"addr": "127.0.0.1", "path": "/data/x/y"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(node.local_path("/data/x/y").is_dir());

    let mv = |from: &str, to: &str| body(json!({"addr": "127.0.0.1", "from": from, "to": to}));
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/rename",
        &mv("/data/a.bin", "/data/x/b.bin"),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    node.put("/data/c.bin", b"c".to_vec());
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/rename",
        &mv("/data/c.bin", "/data/x/b.bin"),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/rename",
        &mv("/data/c.bin", "/mnt/usb0/c.bin"),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("cross_device")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/rename",
        &mv("/data/ps4upload/ava", "/data/k"),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("not_allowed")),
        "{v}"
    );

    // Download: the bytes, streamed in fs.read pieces.
    let (code, head, bytes) = raw(
        a,
        "GET",
        "/api/ps4/fs/download?addr=127.0.0.1&path=/data/x/b.bin",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{head}");
    assert!(
        head.contains("content-type: application/octet-stream"),
        "{head}"
    );
    assert!(head.contains("filename=\"b.bin\""), "{head}");
    assert_eq!(bytes, data(600_000));
    let (code, head, _) = raw(
        a,
        "GET",
        "/api/ps4/fs/download?addr=127.0.0.1&path=/data/x",
        b"",
    )
    .await;
    // A folder comes as a zip.
    assert_eq!(code, 200, "{head}");
    assert!(head.contains("filename=\"x.zip\""), "{head}");
    let (code, _) = req(
        a,
        "GET",
        "/api/ps4/fs/download?addr=127.0.0.1&path=/data/ps4upload/ava/identity",
        b"",
    )
    .await;
    assert_eq!(code, 403);

    // Delete: a job, listed with its kind.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/delete",
        &body(json!({"addr": "127.0.0.1", "path": "/data/x"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let job = v["job"].as_str().unwrap().to_string();
    assert_eq!(job.len(), 32);
    assert!(!node.local_path("/data/x").exists());
    let (code, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let j = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == job.as_str())
        .unwrap()
        .clone();
    assert_eq!(
        (j["kind"].as_str(), j["state"].as_str()),
        (Some("delete"), Some("done")),
        "{j}"
    );
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/fs/delete",
        &body(json!({"addr": "127.0.0.1", "path": "data"})),
    )
    .await;
    assert_eq!(code, 400);
}

/// The sign-in backup (account ids, the sign-in files) and PS4Upload Play's folder (its room key)
/// are not read, listed, written or deleted through the file routes; "Remove PS4Upload from this
/// PS4" still takes the backup when asked to.
#[tokio::test(flavor = "multi_thread")]
async fn the_file_routes_stay_out_of_the_key_folders() {
    let node = TestNode::start().await;
    node.put("/data/ps4upload/np-backup/0x10000001.txt", data(64));
    node.put("/data/ps4upload-play/room.txt", data(32));
    let a = start(state(Some(node.client.clone()))).await;
    for path in [
        "/data/ps4upload/np-backup/0x10000001.txt",
        "/data/ps4upload-play/room.txt",
    ] {
        let (code, _, bytes) = raw(
            a,
            "GET",
            &format!("/api/ps4/fs/download?addr=127.0.0.1&path={path}"),
            b"",
        )
        .await;
        assert_eq!(code, 403, "{path}");
        assert!(!bytes.windows(8).any(|w| w == &data(64)[..8]), "{path}");
    }
    for path in [
        "/data/ps4upload/np-backup",
        "/data/ps4upload/np-backup/",
        "/data/ps4upload/np-backup/0x10000001.txt",
        "/data/ps4upload-play",
        "/data/ps4upload-play/room.txt",
    ] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/fs/delete",
            &body(json!({"addr": "127.0.0.1", "path": path})),
        )
        .await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (403, Some("not_allowed")),
            "{path}: {v}"
        );
    }
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/rename",
        &body(json!({"addr": "127.0.0.1", "from": "/data/ps4upload/np-backup", "to": "/data/k"})),
    )
    .await;
    assert_eq!(code, 403, "{v}");
    assert!(node
        .local_path("/data/ps4upload/np-backup/0x10000001.txt")
        .exists());
    assert!(node.local_path("/data/ps4upload-play/room.txt").exists());

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/remove-helper",
        &body(json!({"addr": "127.0.0.1", "keep_np_backup": false})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(
        v["removed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "/data/ps4upload/np-backup"),
        "{v}"
    );
    assert!(!node.local_path("/data/ps4upload/np-backup").exists());
}

/// The helper refuses to uninstall the game that runs; the API says so in its own reason.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_on_the_ps4_that_cannot_be_installed_says_why() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    for (path, code, reason) in [
        ("/data/pkg/none.pkg", 404, "not_found"),
        ("/data/pkg/text.pkg", 400, "not_a_package"),
        ("/data/pkg/theme.pkg", 400, "unsupported"),
        ("/data/pkg/Set_0.pkg", 409, "part_missing"),
    ] {
        let b = body(json!({"addr": "127.0.0.1", "path": path}));
        for route in ["/api/ps4/install", "/api/ps4/install/check"] {
            let (got, v) = req(a, "POST", route, &b).await;
            assert_eq!((got, v["reason"].as_str()), (code, Some(reason)), "{v}");
            if reason == "part_missing" {
                // Which part, after the first ": ".
                let words = v["error"].as_str().unwrap();
                assert_eq!(words.split_once(": ").unwrap().1, "Set_1.pkg");
            }
        }
    }
    for (path, checked) in [
        ("/data/pkg/good.pkg", true),
        ("/data/pkg/before.pkg", false),
    ] {
        let b = body(json!({"addr": "127.0.0.1", "path": path}));
        let (got, v) = req(a, "POST", "/api/ps4/install/check", &b).await;
        assert_eq!((got, v), (200, json!({"ok": true, "checked": checked})));
    }
}

/// A later part of a package sent alone, from the PS4 or from this computer: refused with its own
/// reason and with nothing sent to the PS4's installer. A package that only has such a name installs.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_part_alone_is_refused_and_a_package_named_so_is_not() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    for name in ["Game_2.pkg", "Game.pkg.002", "Game.pkg.0"] {
        let path = format!("/data/pkg/{name}");
        let b = body(json!({"addr": "127.0.0.1", "path": path}));
        node.put(&path, b"a part of it".to_vec());
        for route in ["/api/ps4/install", "/api/ps4/install/check"] {
            let (got, v) = req(a, "POST", route, &b).await;
            assert_eq!(
                (got, v["reason"].as_str()),
                (400, Some("later_part")),
                "{v}"
            );
        }
        node.put(&path, b"\x7fCNT and the rest".to_vec());
        let (got, v) = req(a, "POST", "/api/ps4/install", &b).await;
        assert_eq!((got, v["task"].as_i64()), (200, Some(7)), "{v}");
    }

    let dir = crate::library::fixture::temp_dir("later-part");
    let part = dir.join("Game_2.pkg");
    std::fs::write(&part, b"a part of it").unwrap();
    let src = part.to_str().unwrap();
    let b = body(json!({"addr": "127.0.0.1", "src": src}));
    let (got, v) = req(a, "POST", "/api/ps4/install/stream", &b).await;
    assert_eq!(
        (got, v["reason"].as_str()),
        (400, Some("later_part")),
        "{v}"
    );
    let b = body(json!({"addr": "127.0.0.1", "paths": [src]}));
    let (got, v) = req(a, "POST", "/api/ps4/install/preflight", &b).await;
    assert_eq!(
        (got, v["items"][0]["reason"].as_str()),
        (200, Some("later_part")),
        "{v}"
    );
    let whole = crate::library::fixture::write(&dir, "Named_2.pkg", &Default::default());
    let b = body(json!({"addr": "127.0.0.1", "paths": [whole]}));
    let (_, v) = req(a, "POST", "/api/ps4/install/preflight", &b).await;
    assert!(
        v["items"][0]["reason"].is_null() && v["items"][0]["package"].is_object(),
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Power: what the PS4 refuses is no success, and neither is one that was never reached.
#[tokio::test(flavor = "multi_thread")]
async fn power_says_when_the_ps4_did_not_do_it() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let b = body(json!({"addr": "127.0.0.1", "op": "reboot"}));
    let (code, v) = req(a, "POST", "/api/ps4/power", &b).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("refused")), "{v}");
    assert!(v["error"].as_str().unwrap().contains("0x80020001"), "{v}");
    // Something takes the connection and never says a word.
    let mute = TcpListener::bind("127.0.0.1:0").unwrap();
    let c = node.client_through(mute.local_addr().unwrap().port());
    let a = start(state(Some(Arc::new(c)))).await;
    let (code, v) = req(a, "POST", "/api/ps4/power", &b).await;
    assert_eq!(code, 502, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn uninstall_of_the_running_game_is_refused_with_its_reason() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/uninstall",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00009"})),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("game_running")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/uninstall",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"})),
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_add_on_is_out_of_the_next_games_list() {
    let node = TestNode::start().await;
    let dir = TempDir::new("addon-unlisted");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    let list = |sql: &str| {
        let db = rusqlite::Connection::open(&ac).unwrap();
        db.execute_batch(sql).unwrap();
        drop(db);
        std::fs::read(&ac).unwrap()
    };
    let before = list("UPDATE addcont SET content_id='UP0082-CUSA07211_00-DLCONE0000000000'");
    node.put(crate::games::ADDCONT_DB, before);
    let after = list("DELETE FROM addcont");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let add_ons = || async {
        let (_, v) = req(a, "GET", "/api/ps4/games?addr=127.0.0.1", b"").await;
        let games = v["games"].as_array().unwrap().clone();
        let g = games.iter().find(|g| g["title_id"] == "CUSA07211").unwrap();
        g["add_ons"].as_array().unwrap().len()
    };
    assert_eq!(add_ons().await, 1);
    // The PS4's list follows a moment after the folder.
    let late = async {
        tokio::time::sleep(Duration::from_millis(600)).await;
        node.put(crate::games::ADDCONT_DB, after);
    };
    let asked = body(json!({"addr":"127.0.0.1","title_id":"CUSA07211","label":"DLCONE0000000000"}));
    let gone = async {
        let (code, v) = req(a, "POST", "/api/ps4/addon/uninstall", &asked).await;
        assert_eq!(code, 200, "{v}");
        add_ons().await
    };
    let (_, left) = tokio::join!(late, gone);
    assert_eq!(left, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_addon_is_deleted_by_its_content_id() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/addon/uninstall?addr=127.0.0.1", b"").await;
    assert_eq!((code, v["available"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/addon/uninstall",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001",
                     "content_id": "UP0000-CUSA00001_00-DLCONE0000000000"})),
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    assert_eq!(v["path"], "/user/addcont/CUSA00001/DLCONE0000000000");
    for (cid, want) in [
        ("UP0000-CUSA00001_00-NOTHERE000000000", (404, "not_found")),
        (
            "UP0000-CUSA00009_00-DLCONE0000000000",
            (409, "game_running"),
        ),
        ("UP0000-CUSA00001_00-DLC1", (400, "bad_request")),
    ] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/addon/uninstall",
            &body(json!({"addr": "127.0.0.1", "content_id": cid})),
        )
        .await;
        assert_eq!(
            (code, v["reason"].as_str().unwrap_or("")),
            want,
            "{cid}: {v}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_console_job_can_be_cancelled() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/fs/delete",
        &body(json!({"addr": "127.0.0.1", "path": "/data/slow"})),
    )
    .await;
    let job = v["job"].as_str().unwrap().to_string();
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(v["jobs"][0]["state"], "running", "{v}");
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/ps4/jobs/{job}/cancel?addr=127.0.0.1"),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(
        (
            v["jobs"][0]["state"].as_str(),
            v["jobs"][0]["error"].as_str()
        ),
        (Some("cancelled"), Some("cancelled")),
        "{v}"
    );
    let (code, _) = req(a, "POST", "/api/ps4/jobs/zz/cancel?addr=127.0.0.1", b"").await;
    assert_eq!(code, 400);
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/ps4/jobs/{}/cancel?addr=127.0.0.1", "0".repeat(32)),
        b"",
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
}

/// The helper takes a cancelled copy off its list: it is still told as cancelled, not as a job
/// nobody knows the end of.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_copy_is_told_as_cancelled() {
    let node = TestNode::start().await;
    node.put("/data/a.bin", vec![1, 2, 3]);
    let a = start(state(Some(node.client.clone()))).await;
    for (what, kind) in [("copy", "copy"), ("move", "move")] {
        let ask = json!({"addr": "127.0.0.1", "from": "/data/a.bin",
            "to": "/data/slow-copy", "overwrite": true});
        let (code, v) = req(a, "POST", &format!("/api/ps4/fs/{what}"), &body(ask)).await;
        assert_eq!(code, 200, "{v}");
        let job = v["job"].as_str().unwrap().to_string();
        let mine = |v: &serde_json::Value| -> Vec<serde_json::Value> {
            let all = v["jobs"].as_array().unwrap().iter();
            all.filter(|j| j["id"] == job.as_str()).cloned().collect()
        };
        let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
        assert_eq!(mine(&v)[0]["state"], "running", "{v}");
        let cancel = format!("/api/ps4/jobs/{job}/cancel?addr=127.0.0.1");
        assert_eq!(req(a, "POST", &cancel, b"").await.0, 200);
        for _ in 0..2 {
            let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
            let got = mine(&v);
            assert_eq!(got.len(), 1, "{v}");
            assert_eq!(
                (&got[0]["state"], &got[0]["kind"], &got[0]["error"]),
                (&json!("cancelled"), &json!(kind), &json!("cancelled")),
            );
        }
    }
    // The cancel comes after its end: it is done, and is never called cancelled.
    let ask = json!({"addr": "127.0.0.1", "from": "/data/a.bin", "to": "/data/b.bin"});
    let (_, v) = req(a, "POST", "/api/ps4/fs/copy", &body(ask)).await;
    let job = v["job"].as_str().unwrap().to_string();
    let cancel = format!("/api/ps4/jobs/{job}/cancel?addr=127.0.0.1");
    assert_eq!(req(a, "POST", &cancel, b"").await.0, 200);
    let state_of = |v: &serde_json::Value| {
        let all = v["jobs"].as_array().unwrap().iter();
        all.filter(|j| j["id"] == job.as_str())
            .map(|j| j["state"].clone())
            .collect::<Vec<_>>()
    };
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(state_of(&v), [json!("done")], "{v}");
    node.forget_jobs();
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert!(state_of(&v).is_empty(), "{v}");
}

/// Writes a zip of `(name, bytes)` stored entries.
fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file(*name, opts).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_archive_is_checked_then_lands_extracted() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    std::fs::create_dir_all(node.scratch().join("pc")).unwrap();
    let zip = node.scratch().join("pc/Game.zip");
    write_zip(
        &zip,
        &[
            ("Game/eboot.bin", &data(200_000)),
            ("Game/sce_sys/param.sfo", b"sfo"),
        ],
    );
    let ask = |archive: &std::path::Path, dest: &str| {
        body(json!({"addr": "127.0.0.1", "archive": archive, "dest": dest}))
    };
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/archive/check",
        &ask(&zip, "/data/games"),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["format"], "zip");
    assert_eq!(v["files"], 2);
    assert_eq!(v["bytes"], 200_003);
    assert_eq!(v["free_bytes"], 900u64 << 20);
    assert_eq!(v["fits"], true);
    assert_eq!(
        node.file("/data/games/Game/eboot.bin"),
        None,
        "a check sends nothing"
    );

    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/archive",
        &ask(&zip, "/data/games"),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let t = wait_for(a, &id, |t| {
        t["state"] != "queued" && t["state"] != "running"
    })
    .await;
    assert_eq!(t["state"], "done", "{t}");
    assert_eq!(t["archive"], "zip");
    assert_eq!(t["placed"], "/data/games");
    assert_eq!(t["files_total"], 2);
    assert_eq!(node.file("/data/games/Game/eboot.bin"), Some(data(200_000)));
    assert_eq!(
        node.file("/data/games/Game/sce_sys/param.sfo").as_deref(),
        Some(&b"sfo"[..])
    );
    // The queue says what it is.
    let (_, v) = req(a, "GET", "/api/transfers", b"").await;
    assert!(v["transfers"][0]["archive"].is_string());

    // An entry that would climb out of the folder refuses the archive before anything is sent.
    let evil = node.scratch().join("pc/evil.zip");
    write_zip(&evil, &[("ok.txt", b"ok"), ("../../../evil.txt", b"x")]);
    for route in ["/api/transfers/archive/check", "/api/transfers/archive"] {
        let (code, v) = req(a, "POST", route, &ask(&evil, "/data/games")).await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("archive_unsafe")),
            "{v}"
        );
    }
    assert_eq!(node.file("/data/games/ok.txt"), None);

    // Not an archive, not there, not absolute.
    let other = node.local_file("pc/game.gz", b"gz");
    let (code, v) = req(a, "POST", "/api/transfers/archive", &ask(&other, "/data")).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("archive_unsupported"))
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/archive",
        &ask(&node.scratch().join("none.zip"), "/data"),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    let (code, _) = req(a, "POST", "/api/transfers/archive", &ask(&zip, "data")).await;
    assert_eq!(code, 400);

    // Bigger than the PS4's free space (900 MiB here): refused before it starts. The zip's
    // directory says 4 GB; its data is never read.
    let big = node.scratch().join("pc/big.zip");
    write_zip(&big, &[("huge.bin", b"tiny")]);
    let mut bytes = std::fs::read(&big).unwrap();
    let cd = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[cd + 24..cd + 28].copy_from_slice(&4_000_000_000u32.to_le_bytes());
    std::fs::write(&big, &bytes).unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/archive/check",
        &ask(&big, "/data"),
    )
    .await;
    assert_eq!((code, &v["fits"]), (200, &json!(false)), "{v}");
    let (code, v) = req(a, "POST", "/api/transfers/archive", &ask(&big, "/data")).await;
    assert_eq!((code, v["reason"].as_str()), (507, Some("no_room")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tar_uploads_without_what_is_left_out() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    std::fs::create_dir_all(node.scratch().join("pc")).unwrap();
    let tar_path = node.scratch().join("pc/Game.tar");
    let mut b = tar::Builder::new(Vec::new());
    for (name, body) in [("Game/eboot.bin", &b"eboot"[..]), ("Game/.DS_Store", b"x")] {
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        b.append_data(&mut h, name, body).unwrap();
    }
    std::fs::write(&tar_path, b.into_inner().unwrap()).unwrap();
    let ask = body(json!({
        "addr": "127.0.0.1", "archive": tar_path, "dest": "/data/t", "excludes": [".DS_Store"]
    }));
    let (code, v) = req(a, "POST", "/api/transfers/archive/check", &ask).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (
            v["format"].as_str(),
            v["files"].as_u64(),
            v["left_out"].as_u64()
        ),
        (Some("tar"), Some(1), Some(1))
    );
    let (code, v) = req(a, "POST", "/api/transfers/archive", &ask).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let t = wait_for(a, &id, |t| {
        t["state"] != "queued" && t["state"] != "running"
    })
    .await;
    assert_eq!(
        (t["state"].as_str(), t["archive"].as_str()),
        (Some("done"), Some("tar")),
        "{t}"
    );
    assert_eq!(
        node.file("/data/t/Game/eboot.bin").as_deref(),
        Some(&b"eboot"[..])
    );
    assert_eq!(node.file("/data/t/Game/.DS_Store"), None);
    // Leaving everything out says so.
    let all = body(json!({
        "addr": "127.0.0.1", "archive": tar_path, "dest": "/data/t", "excludes": ["*"]
    }));
    let (code, v) = req(a, "POST", "/api/transfers/archive/check", &all).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("archive_empty")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_and_a_folder_upload_through_the_queue() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let file = node.local_file("pc/game.pkg", &data(700_000));
    std::fs::write(node.scratch().join("pc/readme.txt"), b"hi").unwrap();
    let folder = node.scratch().join("pc");
    let add = |src: &std::path::Path, dest: &str| {
        body(json!({"addr": "127.0.0.1", "src": src, "dest": dest}))
    };
    let (code, v) = req(a, "POST", "/api/transfers", &add(&file, "/data/pkg")).await;
    assert_eq!(code, 200, "{v}");
    let one = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(a, "POST", "/api/transfers", &add(&folder, "/data")).await;
    let two = v["id"].as_str().unwrap().to_string();
    let t = wait_for(a, &one, |t| t["state"] == "done").await;
    assert_eq!(t["bytes_done"], 700_000);
    assert_eq!(t["bytes_total"], 700_000);
    assert_eq!(
        (t["files_done"].as_u64(), t["files_total"].as_u64()),
        (Some(1), Some(1))
    );
    assert!(t["error"].is_null());
    let t = wait_for(a, &two, |t| t["state"] == "done").await;
    assert_eq!(t["files_total"], 2, "{t}");
    assert_eq!(node.file("/data/pkg/game.pkg"), Some(data(700_000)));
    assert_eq!(
        node.file("/data/pc/readme.txt").as_deref(),
        Some(&b"hi"[..])
    );

    // Guards.
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers",
        &add(&node.scratch().join("none"), "/data"),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    let (code, _) = req(a, "POST", "/api/transfers", &add(&file, "data")).await;
    assert_eq!(code, 400);
    let (code, _) = req(a, "POST", "/api/transfers/t999/cancel", b"").await;
    assert_eq!(code, 404);
    let (code, v) = req(a, "POST", &format!("/api/transfers/{one}/retry"), b"").await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_upload_resumes_on_retry_and_one_console_runs_one_at_a_time() {
    crate::logs::init(None);
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    // Paced, so there is time to look at it running.
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    // Four seconds at the cap: a slow runner still gets its pause in before the end.
    let big = data(16 << 20);
    let file = node.local_file("big.bin", &big);
    let small = node.local_file("small.bin", b"small");
    let add =
        |src: &std::path::Path| body(json!({"addr": "127.0.0.1", "src": src, "dest": "/data"}));
    let (_, v) = req(a, "POST", "/api/transfers", &add(&file)).await;
    let id = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(a, "POST", "/api/transfers", &add(&small)).await;
    let second = v["id"].as_str().unwrap().to_string();

    // The speed needs two readings: the first megabytes can arrive before there is one.
    let t = wait_for(a, &id, |t| {
        t["state"] == "running"
            && t["bytes_done"].as_u64().unwrap() >= 1 << 20
            && t["speed_bps"].as_u64().unwrap() > 0
    })
    .await;
    assert!(t["bytes_done"].as_u64().unwrap() < 16 << 20, "{t}");
    // The same console: the second waits its turn.
    let (_, v) = req(a, "GET", "/api/transfers", b"").await;
    let s = v["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == second.as_str())
        .unwrap()
        .clone();
    assert_eq!(s["state"], "queued", "{s}");

    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/cancel"), b"").await;
    assert_eq!(code, 200);
    let t = wait_for(a, &id, |t| t["state"] == "cancelled").await;
    let had = t["bytes_done"].as_u64().unwrap();
    assert!(had >= 1 << 20, "{t}");
    wait_for(a, &second, |t| t["state"] == "done").await;

    let (code, v) = req(a, "POST", &format!("/api/transfers/{id}/retry"), b"").await;
    assert_eq!(code, 200, "{v}");
    let t = wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(t["bytes_done"].as_u64(), Some(big.len() as u64));
    assert_eq!(node.file("/data/big.bin"), Some(big.clone()));
    // Resumed: this run sent less than the whole file.
    let line = crate::logs::recent(crate::logs::RING_MAX)
        .into_iter()
        .rev()
        .find(|l| l.message.starts_with(&format!("{id} done")))
        .unwrap()
        .message;
    let sent: u64 = line
        .split('(')
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(sent < big.len() as u64, "{line}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_by_code_through_the_api() {
    let node = TestNode::start().await;
    node.ctx.open_pairing(Duration::from_secs(60));
    let stranger = Arc::new(node.stranger("stranger"));
    let a = start(state(Some(stranger.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    // The helper runs and shows a code: an answer, not a failure.
    assert_eq!(
        (code, v["paired"].as_bool(), v["why"].as_str()),
        (200, Some(false), Some("code")),
        "{v}"
    );
    assert_eq!(
        (&v["ok"], &v["helper_running"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(v["reason"], "not_paired");
    // Every other call is refused as before.
    let (code, v) = req(a, "GET", "/api/ps4/fs/list?addr=127.0.0.1&path=/data", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("not_paired")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/pair",
        &body(json!({"addr": "127.0.0.1", "code": "12"})),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    // The client hears "not paired" a moment before the node lists the session with its code.
    let mut shown = None;
    for _ in 0..200 {
        shown = node.ctx.code_for_test(&stranger.public_key());
        if shown.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let shown = shown.expect("the code on the TV");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/pair",
        &body(json!({"addr": "127.0.0.1", "code": format!("{shown:06}")})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["ok"], true);
    let (code, v) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_log_lines() {
    crate::logs::init(None);
    ps4upload_core::clog!(Info, "payload", "a line for the api test");
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/logs/recent?limit=2000", b"").await;
    assert_eq!(code, 200);
    let l = v["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["message"] == "a line for the api test")
        .unwrap()
        .clone();
    assert_eq!(
        (l["level"].as_str(), l["source"].as_str()),
        (Some("info"), Some("payload"))
    );
    assert!(l["ts"].as_u64().unwrap() > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bug_report_zip_with_masked_addresses() {
    let node = TestNode::start().await;
    node.put(
        "/data/ps4upload/startup.log",
        b"START\nREADY on 192.168.1.20 for /Users/bob\n".to_vec(),
    );
    node.put(
        "/data/ps4upload/ava1_events.log",
        b"job upload from 192.168.1.20 done\n".to_vec(),
    );
    node.put(
        "/data/ps4upload/stderr.log.old",
        b"old run, peer 10.0.0.7\n".to_vec(),
    );
    let mut st = state(Some(node.client.clone()));
    let out = node.scratch().join("reports");
    st.report_dir = Some(out.clone());
    let data = node.scratch().join("report-data");
    std::fs::create_dir_all(data.join("crash-reports")).unwrap();
    std::fs::write(
        data.join("crash-reports/ps4upload-report-1-1-0.txt"),
        "panicked at /Users/bob/x.rs: 10.0.0.7 refused\n",
    )
    .unwrap();
    st.data_dir = Some(data);
    let a = start(st).await;
    // What the PS4's kernel said while a payload started, and the engine's line about the send.
    ps4upload_core::start_log::note(
        "127.0.0.1:9130",
        "sent an ELF of 199984 bytes to port 9090, asked by 10.0.0.7",
    );
    let req_body = body(json!({
        "addr": "127.0.0.1",
        "what_happened": "it stopped at 10.0.0.7",
        "app_log": [{"msg": "sent to 10.0.0.7"}, "plain line"],
        "app_version": "14.0.21",
        "device": format!("phone app on a PlayStation Portal | Android 13\n| controllers: Wireless Controller{}", "x".repeat(2000)),
    }));
    let (code, v) = req(a, "POST", "/api/bugreport", &req_body).await;
    assert_eq!(code, 200, "{v}");
    let name = v["name"].as_str().unwrap();
    assert!(
        name.starts_with("ps4upload-report-") && name.ends_with(".zip"),
        "{name}"
    );
    let path = std::path::PathBuf::from(v["path"].as_str().unwrap());
    assert_eq!(path, out.join(name));
    assert_eq!(
        v["bytes"].as_u64(),
        Some(std::fs::metadata(&path).unwrap().len())
    );
    let mut z = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut read = |n: &str| {
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let log = read("console/startup.log");
    assert!(log.contains("READY on <ip-1> for ~"), "{log}");
    let events = read("console/ava1_events.log");
    assert_eq!(events, "job upload from <ip-1> done\n");
    let old = read("console/stderr.log.old");
    assert_eq!(old, "old run, peer <ip-2>\n");
    // What failed before, masked as everything else is.
    let crash = read("crash-reports/ps4upload-report-1-1-0.txt");
    assert_eq!(crash, "panicked at ~/x.rs: <ip-2> refused\n");
    let md = read("report.md");
    assert!(
        md.contains("it stopped at <ip-2>") && md.contains("Firmware: 9.00"),
        "{md}"
    );
    // The app's own version and device: one line, and no longer than a report needs.
    assert!(md.contains("- App: 14.0.21\n"), "{md}");
    let device = md
        .lines()
        .find_map(|l| l.strip_prefix("- App's device: "))
        .unwrap();
    assert!(
        device.starts_with(
            "phone app on a PlayStation Portal | Android 13 | controllers: Wireless Controllerxxx"
        ),
        "{device}"
    );
    assert_eq!(device.chars().count(), crate::bugreport::DEVICE_MAX);
    let app = read("logs/app.jsonl");
    assert_eq!(app, "{\"msg\":\"sent to <ip-2>\"}\nplain line\n");
    let rj: serde_json::Value = serde_json::from_str(&read("report.json")).unwrap();
    assert_eq!(rj["console"]["reachable"], true);
    assert_eq!(rj["engine_version"], VERSION);
    let _ = read("logs/engine.log");
    let started = read(crate::bugreport::START_LOG);
    assert!(
        started.contains("sent an ELF of 199984 bytes to port 9090, asked by <ip-2>"),
        "{started}"
    );
    assert!(
        rj["console_logs"]
            .as_array()
            .unwrap()
            .contains(&json!(crate::bugreport::START_LOG)),
        "{rj}"
    );
    // The console not answering is no failure: the report says so.
    let b = start({
        let mut st = state(Some(Arc::new(
            Client::open(&node.scratch().join("x"))
                .unwrap()
                .with_port(closed_port()),
        )));
        st.report_dir = Some(out.clone());
        st
    })
    .await;
    let (code, v) = req(
        b,
        "POST",
        "/api/bugreport",
        &body(json!({"addr": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_ne!(v["name"], name);

    // The report again, as a download: by its own name only.
    let (code, head, bytes) = raw(a, "GET", &format!("/api/bugreport/file?name={name}"), b"").await;
    assert_eq!(code, 200);
    assert_eq!(bytes, std::fs::read(&path).unwrap());
    assert!(
        head.contains("application/zip") && head.contains(&format!("filename=\"{name}\"")),
        "{head}"
    );
    for bad in [
        "".to_string(),
        "report.json".to_string(),
        format!("../reports/{name}"),
        format!("{}/{name}", out.display()),
        "ps4upload-report-20200101-000000.zip".to_string(),
    ] {
        let (code, v) = req(
            a,
            "GET",
            &format!("/api/bugreport/file?name={}", bad.replace('/', "%2F")),
            b"",
        )
        .await;
        assert!(code == 400 || code == 404, "{bad}: {code} {v}");
    }
    // A link in the folder under a report's name is not followed.
    #[cfg(unix)]
    {
        let secret = node.scratch().join("secret.txt");
        std::fs::write(&secret, "not a report").unwrap();
        let link = "ps4upload-report-20200101-000001.zip";
        std::os::unix::fs::symlink(&secret, out.join(link)).unwrap();
        let (code, _) = req(a, "GET", &format!("/api/bugreport/file?name={link}"), b"").await;
        assert_eq!(code, 404);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_helper_logs_end_through_the_api() {
    let node = TestNode::start().await;
    node.put(
        "/data/ps4upload/startup.log",
        b"START\nREADY on 9130\n".to_vec(),
    );
    let mut long = Vec::new();
    for i in 0..30_000 {
        long.extend_from_slice(format!("line {i}\n").as_bytes());
    }
    let size = long.len() as u64;
    node.put("/data/ps4upload/stderr.log", long);
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/logs?addr=127.0.0.1&file=startup", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["file"], "startup");
    assert_eq!(v["path"], "/data/ps4upload/startup.log");
    assert_eq!(v["text"], "START\nREADY on 9130\n");
    assert_eq!(
        (v["size"].as_u64(), v["truncated"].as_bool()),
        (Some(20), Some(false))
    );

    // A cut start begins at a whole line; the end is the file's end.
    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/logs?addr=127.0.0.1&file=stderr&tail=100",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let text = v["text"].as_str().unwrap();
    assert!(
        text.starts_with("line ") && text.ends_with("line 29999\n"),
        "{text}"
    );
    assert!(text.len() < 100);
    assert_eq!(
        (v["size"].as_u64(), v["truncated"].as_bool()),
        (Some(size), Some(true))
    );

    // The default is the last 64 KiB, read in more than one piece.
    let (code, v) = req(a, "GET", "/api/ps4/logs?addr=127.0.0.1&file=stderr", b"").await;
    assert_eq!(code, 200, "{v}");
    let text = v["text"].as_str().unwrap();
    assert!(
        text.len() <= 65_536 && text.len() > 65_000,
        "{}",
        text.len()
    );
    assert!(text.ends_with("line 29999\n"));

    let (code, v) = req(a, "GET", "/api/ps4/logs?addr=127.0.0.1&file=events", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    let (code, v) = req(a, "GET", "/api/ps4/logs?addr=127.0.0.1&file=keys", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, _) = req(a, "GET", "/api/ps4/logs?file=startup", b"").await;
    assert_eq!(code, 400);

    let down = Client::open(&node.scratch().join("down"))
        .unwrap()
        .with_port(closed_port());
    let b = start(state(Some(Arc::new(down)))).await;
    let (code, v) = req(b, "GET", "/api/ps4/logs?addr=127.0.0.1&file=startup", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("helper_not_running")),
        "{v}"
    );
}

/// Remote Play routes that need no console: pairing without a helper, a start without a pairing,
/// the stored pairing's status and forget, and the checks on what is sent.
#[tokio::test(flavor = "multi_thread")]
async fn remote_play_routes_without_a_console() {
    let node = TestNode::start().await;
    let data = node.scratch().join("rp-data");
    std::fs::create_dir_all(&data).unwrap();
    let client = Client::open(&node.scratch().join("rp-ava"))
        .unwrap()
        .with_port(closed_port());
    let mut st = state(Some(Arc::new(client)));
    st.data_dir = Some(data.clone());
    let a = start(st).await;

    // No account id given and no helper to read it from.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/regist",
        br#"{"addr":"127.0.0.1","pin":"1234 5678"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("helper_not_running")),
        "{v}"
    );
    // A PIN that is not 8 digits is refused before anything is asked of the PS4.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/regist",
        br#"{"addr":"127.0.0.1","pin":"123"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, _) = req(a, "POST", "/api/ps4/rp/regist", br#"{"pin":"12345678"}"#).await;
    assert_eq!(code, 400);

    // Not paired yet.
    let (code, v) = req(a, "GET", "/api/ps4/rp/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["registered"], false);
    assert_eq!(v["session"], "idle");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/start",
        br#"{"addr":"127.0.0.1","height":720,"fps":30}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("not_registered")),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/ps4/rp/wake", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("not_registered")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/start",
        br#"{"addr":"127.0.0.1","height":480}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["stopped"], false);

    // A stored pairing shows in the status (without its keys) and goes with forget.
    let creds = ps4upload_rp::Credentials {
        regist_key: "00112233445566778899aabbccddeeff".into(),
        rp_key: "ffeeddccbbaa99887766554433221100".into(),
        mac: "AABBCCDDEEFF".into(),
        nickname: "PS4-123".into(),
    };
    rp::save(&data, "127.0.0.1", &creds).unwrap();
    let (code, v) = req(a, "GET", "/api/ps4/rp/status?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["registered"], true);
    assert_eq!(v["nickname"], "PS4-123");
    assert!(v.get("regist_key").is_none() && v.get("rp_key").is_none());
    let (code, v) = req(a, "DELETE", "/api/ps4/rp/forget?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["forgotten"], true);
    let (code, v) = req(a, "POST", "/api/ps4/rp/forget", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["forgotten"], false);

    // Without a data folder there is nowhere to keep a pairing.
    let b = start(state(None)).await;
    let (code, _) = req(b, "POST", "/api/ps4/rp/start", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 503);
}

/// What a page holds on the controller is let go when the page goes: one that vanished without a
/// close (out of Wi-Fi range), and one that left while another page still shows the stream.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_goes_lets_go_of_what_it_held() {
    use futures_util::{SinkExt, StreamExt};
    use ps4upload_rp::{button, ControllerState};
    use tokio_tungstenite::tungstenite::Message as TMsg;

    let st = state(None);
    let a = start(st.clone()).await;
    let (tx, pads) = std::sync::mpsc::channel::<ControllerState>();
    let shared = Arc::new(rp_ws::Shared::new());
    let session = Arc::new(rp::Session::new(
        st.rp.next_id(),
        "192.0.2.10",
        ps4upload_rp::StreamConfig::preset(720, 30),
        shared.clone(),
        tx,
        None,
    ));
    assert!(st.rp.insert(session).is_ok());
    let url = format!("ws://{a}/api/ps4/rp/ws?addr=192.0.2.10");
    let cross = {
        let mut b = vec![0u8; 20];
        b[0] = b'P';
        b[1..5].copy_from_slice(&button::CROSS.to_le_bytes());
        b
    };
    let until = |want: u32| {
        let pads = &pads;
        async move {
            for _ in 0..500 {
                if pads.try_iter().any(|p| p.buttons == want) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            false
        }
    };
    // A page that stays, answering pings (read here), holding nothing.
    let (mut stays, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let stays = tokio::spawn(async move {
        while let Some(Ok(m)) = stays.next().await {
            drop(m);
        }
    });
    // One that leaves mid-press.
    let (mut leaves, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    leaves
        .send(TMsg::Binary(cross.clone().into()))
        .await
        .unwrap();
    assert!(until(button::CROSS).await);
    drop(leaves);
    assert!(until(0).await, "a page that left");
    // One that vanishes mid-press: nothing reads its socket, so no ping is answered.
    let (mut silent, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    silent.send(TMsg::Binary(cross.into())).await.unwrap();
    assert!(until(button::CROSS).await);
    assert!(until(0).await, "a page that went silent");
    assert!(!stays.is_finished(), "a page that answers stays");
    stays.abort();
}

/// The session routes on a stand-in session (no console): what runs, the passcode, the keyboard,
/// held input merged with the page's controller, settings, a frame with no page, and stop.
#[tokio::test(flavor = "multi_thread")]
async fn remote_play_session_routes_on_a_stand_in_session() {
    use ps4upload_rp::rp_stream::{KeyboardEvent, KeyboardInput, Passcode};
    use ps4upload_rp::{button, ControllerState, StreamSink};

    let st = state(None);
    let a = start(st.clone()).await;

    // Nothing runs yet.
    let (code, v) = req(a, "GET", "/api/ps4/rp/session", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(v["addr"].is_null() && v["session"].is_null(), "{v}");
    let (code, v) = req(a, "GET", "/api/ps4/rp/pair/attempts", b"").await;
    assert_eq!(
        (code, v["attempts"].as_array().map(Vec::len)),
        (200, Some(0))
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/passcode",
        br#"{"addr":"192.0.2.9","digits":"1234"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("no_session")),
        "{v}"
    );

    // A session as the start route makes it, with its stream side driven by hand.
    let (tx, pads) = std::sync::mpsc::channel();
    let shared = Arc::new(rp_ws::Shared::new());
    shared.enable_keyboard(true);
    let id = st.rp.next_id();
    let session = Arc::new(rp::Session::new(
        id,
        "192.0.2.9",
        ps4upload_rp::StreamConfig::preset(720, 30),
        shared.clone(),
        tx,
        None,
    ));
    assert!(st.rp.insert(session.clone()).is_ok());
    let (_in_tx, in_rx) = std::sync::mpsc::channel();
    let mut sink = rp_ws::WsSink::new(shared.clone(), in_rx);

    let (code, v) = req(a, "GET", "/api/ps4/rp/session", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["addr"].as_str(), v["session"].as_u64()),
        (Some("192.0.2.9"), Some(id))
    );
    assert_eq!(
        (v["phase"].as_str(), v["passcode"].as_bool()),
        (Some("starting"), Some(false))
    );
    assert_eq!(v["keyboard"]["enabled"], true);

    // The passcode: only while the PS4 asks, only four digits, and it reaches the stream.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/passcode",
        br#"{"addr":"192.0.2.9","digits":"1234"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("no_passcode_asked")),
        "{v}"
    );
    sink.passcode_needed(false);
    let (_, v) = req(a, "GET", "/api/ps4/rp/status?addr=192.0.2.9", b"").await;
    assert_eq!(v["passcode"], true, "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/passcode",
        br#"{"addr":"192.0.2.9","digits":"12"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let body = format!(
        r#"{{"addr":"192.0.2.9","session":{},"digits":"1234"}}"#,
        id + 1
    );
    let (code, v) = req(a, "POST", "/api/ps4/rp/passcode", body.as_bytes()).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("stale_session")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/passcode",
        br#"{"addr":"192.0.2.9","digits":"1234"}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(matches!(sink.passcode(), Some(Passcode::Digits(d)) if d == "1234"));

    // The keyboard: closed, then open.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/keyboard",
        br#"{"addr":"192.0.2.9","text":"hi"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("keyboard_closed")),
        "{v}"
    );
    sink.keyboard(KeyboardEvent::Open(String::new()));
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/keyboard",
        br#"{"addr":"192.0.2.9","text":"hi","accept":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        sink.keyboard_input(),
        Some(KeyboardInput::Text("hi".into()))
    );
    assert_eq!(sink.keyboard_input(), Some(KeyboardInput::Accept));

    // Held input: the session must be named, and it merges with the page's controller.
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/rp/input",
        br#"{"addr":"192.0.2.9","buttons":["cross"]}"#,
    )
    .await;
    assert_eq!(code, 400);
    session.page_pad(ControllerState {
        buttons: button::CIRCLE,
        ..Default::default()
    });
    let body = format!(
        r#"{{"addr":"192.0.2.9","session":{id},"buttons":["up"],"l2":1,"duration_ms":5000}}"#
    );
    let (code, v) = req(a, "POST", "/api/ps4/rp/input", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    let last = pads.try_iter().last().unwrap();
    assert_eq!(last.buttons, button::CIRCLE | button::DPAD_UP);
    assert_eq!(last.l2, 255);
    let (code, v) = req(a, "GET", "/api/ps4/rp/controller", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["sent"]["state"]["buttons"], json!(["circle", "up"]));
    assert_eq!(v["automation"]["buttons"], json!(["up"]));
    assert_eq!(v["sent"]["peak_l2"], 255);
    let (code, _) = req(a, "POST", "/api/ps4/rp/input/release", br#"{}"#).await;
    assert_eq!(code, 200);
    assert_eq!(pads.try_iter().last().unwrap().buttons, button::CIRCLE);
    let body = format!(r#"{{"addr":"192.0.2.9","session":{id},"buttons":["jump"]}}"#);
    let (code, _) = req(a, "POST", "/api/ps4/rp/input", body.as_bytes()).await;
    assert_eq!(code, 400);

    // Settings: a keyframe yes, a new size no.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/settings",
        br#"{"addr":"192.0.2.9","height":1080}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("restart_needed")),
        "{v}"
    );
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/rp/settings",
        br#"{"addr":"192.0.2.9","keyframe":true}"#,
    )
    .await;
    assert_eq!(code, 200);
    assert!(sink.wants_keyframe());

    // A frame with no page showing the stream.
    let (code, v) = req(a, "GET", "/api/ps4/rp/frame?addr=192.0.2.9&json=1", b"").await;
    assert_eq!(code, 409, "{v}");
    let (code, _) = req(a, "GET", "/api/ps4/rp/frame?addr=192.0.2.9&format=gif", b"").await;
    assert_eq!(code, 400);

    // A start for the same PS4: busy, or with join, the running one.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/start",
        br#"{"addr":"192.0.2.9","join":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["started"].as_bool(), v["session_id"].as_u64()),
        (Some(false), Some(id))
    );

    // Stop: not another session's, then this one; how it ended is kept.
    let body = format!(r#"{{"addr":"192.0.2.9","session":{}}}"#, id + 5);
    let (code, _) = req(a, "POST", "/api/ps4/rp/stop", body.as_bytes()).await;
    assert_eq!(code, 409);
    let (code, v) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"192.0.2.9"}"#).await;
    assert_eq!((code, v["stopped"].as_bool()), (200, Some(true)));
    assert!(sink.stopped());
    shared.finish(Some("the login passcode prompt was cancelled".to_string()));
    let (_, v) = req(a, "GET", "/api/ps4/rp/status?addr=192.0.2.9", b"").await;
    assert_eq!(v["code"], "passcode_cancelled", "{v}");
    let (_, v) = req(a, "GET", "/api/ps4/rp/session", b"").await;
    assert!(v["session"].is_null(), "{v}");
}

/// Go live and the live feed with no Remote Play session: nothing to read or send, said at once,
/// and nothing downloaded or reached.
#[tokio::test(flavor = "multi_thread")]
async fn go_live_and_the_live_feed_without_a_session() {
    let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/ps4/rp/live.ts", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (503, Some("no_session")),
        "{v}"
    );
    let (code, v) = req(a, "GET", "/api/ps4/rp/live/status?addr=192.0.2.9", b"").await;
    assert_eq!((code, v["running"].as_bool()), (200, Some(false)), "{v}");
    let (code, v) = req(a, "GET", "/api/stream/status", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(v["ffmpeg"]["supported"].is_boolean(), "{v}");
    assert!(v["session"].is_null(), "{v}");
    assert!(v["presets"].as_array().is_some_and(|p| p.len() >= 5), "{v}");
    let (code, v) = req(a, "POST", "/api/stream/start", br#"{"destinations":[]}"#).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("no_destinations")),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/stream/stop", br#"{}"#).await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = req(a, "DELETE", "/api/stream/destinations/nope-000", b"").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
}

/// A page from another site may not open the Remote Play WebSocket.
#[tokio::test(flavor = "multi_thread")]
async fn remote_play_ws_refuses_other_sites() {
    let a = start(state(None)).await;
    let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
    let head = format!(
        "GET /api/ps4/rp/ws?addr=127.0.0.1 HTTP/1.1\r\nHost: {a}\r\nConnection: Upgrade\r\n\
         Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nOrigin: https://example.com\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut out = vec![0u8; 512];
    let n = s.read(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out[..n]);
    assert!(text.starts_with("HTTP/1.1 403"), "{text}");
}
mod access;
mod alerts;
mod archive_links;
mod archive_passwords;
mod archive_room;
mod automations;
mod bugreport;
mod cheat_repos;
mod cheats_live;
mod console_apps;
mod console_copy;
mod console_match;
mod console_move;
mod devices;
mod download_rest;
mod events;
mod health;
mod helper_send;
mod home_assistant;
mod install_runs;
mod link;
mod ops;
mod payload_catalog;
mod payload_wait;
mod rp_page;
mod rp_pair;
mod save_pairs;
mod saves;
mod settings;
mod sources;
mod storage;

mod collection;

mod fpkg;
/// The state of one transfer from the list.
async fn transfer_state(a: SocketAddr, id: &str) -> serde_json::Value {
    let (_, v) = req(a, "GET", "/api/transfers", b"").await;
    v["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .cloned()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_pause_resume_and_one_can_go_first() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    // Paced, so there is time to act on one while it runs.
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    // Four seconds at the cap: a slow runner still gets its pause in before the end.
    let big = data(16 << 20);
    let big_file = node.local_file("big.bin", &big);
    let one = node.local_file("one.bin", b"one");
    // Large enough that the big one is seen paused while this one runs.
    let second = data(3 << 20);
    let two = node.local_file("two.bin", &second);
    let add =
        |src: &std::path::Path| body(json!({"addr": "127.0.0.1", "src": src, "dest": "/data"}));
    let id_of = |v: serde_json::Value| v["id"].as_str().unwrap().to_string();
    let (_, v) = req(a, "POST", "/api/transfers", &add(&big_file)).await;
    let big_id = id_of(v);
    let (_, v) = req(a, "POST", "/api/transfers", &add(&one)).await;
    let one_id = id_of(v);
    let (_, v) = req(a, "POST", "/api/transfers", &add(&two)).await;
    let two_id = id_of(v);
    wait_for(a, &big_id, |t| {
        t["state"] == "running" && t["bytes_done"].as_u64().unwrap() >= 1 << 20
    })
    .await;

    // The person pauses a waiting one: it is skipped.
    let (code, _) = req(a, "POST", &format!("/api/transfers/{one_id}/pause"), b"").await;
    assert_eq!(code, 200);
    let t = transfer_state(a, &one_id).await;
    assert_eq!(
        (t["state"].as_str(), t["paused_by"].as_str()),
        (Some("paused"), Some("user"))
    );

    // The last one goes first: the big one pauses for it, then goes on by itself.
    let (code, _) = req(a, "POST", &format!("/api/transfers/{two_id}/send-now"), b"").await;
    assert_eq!(code, 200);
    let t = wait_for(a, &big_id, |t| t["state"] == "paused").await;
    assert_eq!(t["paused_by"], "send_now", "{t}");
    wait_for(a, &two_id, |t| t["state"] == "done").await;
    let t = wait_for(a, &big_id, |t| t["state"] == "done").await;
    assert_eq!(t["bytes_done"].as_u64(), Some(big.len() as u64));
    assert_eq!(node.file("/data/big.bin"), Some(big));
    assert_eq!(node.file("/data/two.bin"), Some(second));

    // The one the person paused was never resumed for them.
    let t = transfer_state(a, &one_id).await;
    assert_eq!(t["state"], "paused", "{t}");
    assert!(node.file("/data/one.bin").is_none());
    let (code, _) = req(a, "POST", &format!("/api/transfers/{one_id}/resume"), b"").await;
    assert_eq!(code, 200);
    wait_for(a, &one_id, |t| t["state"] == "done").await;

    // A finished one cannot pause, resume or go first.
    for press in ["pause", "resume", "send-now"] {
        let (code, v) = req(a, "POST", &format!("/api/transfers/{one_id}/{press}"), b"").await;
        assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{press}");
    }
    let (code, _) = req(a, "POST", "/api/transfers/t999/pause", b"").await;
    assert_eq!(code, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_upload_resumes_where_it_stopped_and_a_new_one_can_take_its_job() {
    crate::logs::init(None);
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    // Four seconds at the cap: a slow runner still gets its pause in before the end.
    let big = data(16 << 20);
    let file = node.local_file("resume.bin", &big);
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data"})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| {
        t["state"] == "running" && t["bytes_done"].as_u64().unwrap() >= 1 << 20
    })
    .await;
    req(a, "POST", &format!("/api/transfers/{id}/pause"), b"").await;
    let t = wait_for(a, &id, |t| t["state"] == "paused").await;
    let job = t["job_id"].as_str().unwrap().to_string();
    assert_eq!(job.len(), 32);
    // A new transfer with the same job (an engine that restarted, say) resumes it.
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data", "job_id": job})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let again = v["id"].as_str().unwrap().to_string();
    wait_for(a, &again, |t| t["state"] == "done").await;
    assert_eq!(node.file("/data/resume.bin"), Some(big.clone()));
    let line = crate::logs::recent(crate::logs::RING_MAX)
        .into_iter()
        .rev()
        .find(|l| l.message.starts_with(&format!("{again} done")))
        .unwrap()
        .message;
    let sent: u64 = line
        .split('(')
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(sent < big.len() as u64, "{line}");
    let (code, _) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data", "job_id": "xyz"})),
    )
    .await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_upload_speed_limit_is_a_setting() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/transfers/settings", b"").await;
    assert_eq!(code, 200);
    assert!(v["bandwidth_cap_mbps"].is_null(), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/settings",
        &body(json!({"bandwidth_cap_mbps": 2.5})),
    )
    .await;
    assert_eq!((code, v["bandwidth_cap_mbps"].as_f64()), (200, Some(2.5)));
    let (_, v) = req(a, "GET", "/api/transfers", b"").await;
    assert_eq!(v["bandwidth_cap_mbps"].as_f64(), Some(2.5));
    // Waking a PS4 for an upload is on until turned off, and neither changes the other.
    let set = |b: serde_json::Value| async move {
        req(a, "POST", "/api/transfers/settings", &body(b)).await.1
    };
    let v = set(json!({"wake_for_uploads": false})).await;
    assert_eq!(
        (
            v["wake_for_uploads"].as_bool(),
            v["bandwidth_cap_mbps"].as_f64()
        ),
        (Some(false), Some(2.5))
    );
    let v = set(json!({"bandwidth_cap_mbps": 3})).await;
    assert_eq!(v["wake_for_uploads"].as_bool(), Some(false));
    // Each PS4 has its own; one that chose nothing has the value for all of them.
    let v = set(json!({"addr": "10.0.0.5:9130", "wake_for_uploads": true})).await;
    assert_eq!(v["wake_for_uploads"].as_bool(), Some(true), "{v}");
    for (addr, on) in [("10.0.0.5", true), ("10.0.0.6", false), ("", false)] {
        let path = format!("/api/transfers/settings?addr={addr}");
        let (_, v) = req(a, "GET", &path, b"").await;
        assert_eq!(v["wake_for_uploads"].as_bool(), Some(on), "{addr}: {v}");
    }
    for bad in [
        json!({"bandwidth_cap_mbps": -1}),
        json!({"bandwidth_cap_mbps": 1e9}),
    ] {
        let (code, v) = req(a, "POST", "/api/transfers/settings", &body(bad)).await;
        assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
    }
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers/settings",
        &body(json!({"bandwidth_cap_mbps": 0})),
    )
    .await;
    assert!(v["bandwidth_cap_mbps"].is_null());
}

/// Settings › Uploads › Behavior: the engine's switches are on until turned off, each by itself;
/// an upload added paused waits, lists its files, and is sent once resumed.
#[tokio::test(flavor = "multi_thread")]
async fn upload_switches_and_an_upload_added_paused() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(a, "GET", "/api/transfers/settings", b"").await;
    for k in ["auto_resume", "verify_writes", "start_on_add"] {
        assert_eq!(v[k].as_bool(), Some(true), "{k}: {v}");
    }
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers/settings",
        &body(json!({"auto_resume": false, "start_on_add": false})),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(
        (
            v["auto_resume"].as_bool(),
            v["verify_writes"].as_bool(),
            v["start_on_add"].as_bool()
        ),
        (Some(false), Some(true), Some(false))
    );

    let dir = node.scratch().join("held");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.bin"), b"aaaa").unwrap();
    std::fs::write(dir.join("sub/b.bin"), b"bb").unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": dir, "dest": "/data", "paused": true})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (_, list) = req(a, "GET", "/api/transfers", b"").await;
    let t = list["transfers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(t["state"], "paused", "{t}");
    assert_eq!(node.file("/data/held/a.bin"), None);
    let (code, f) = req(a, "GET", &format!("/api/transfers/{id}/files"), b"").await;
    assert_eq!(code, 200);
    assert_eq!(f["files"][0]["path"], "a.bin", "{f}");
    assert_eq!(f["files"][1]["path"], "sub/b.bin", "{f}");
    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/resume"), b"").await;
    assert_eq!(code, 200);
    wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(node.file("/data/held/sub/b.bin"), Some(b"bb".to_vec()));
    let (code, _) = req(a, "GET", "/api/transfers/t999/files", b"").await;
    assert_eq!(code, 404);
}

/// One queue item, by id.
async fn queue_item(a: SocketAddr, id: &str) -> serde_json::Value {
    let (code, v) = req(a, "GET", &format!("/api/queue/{id}"), b"").await;
    assert_eq!(code, 200, "{v}");
    v
}

async fn queue_wait<F: Fn(&serde_json::Value) -> bool>(
    a: SocketAddr,
    id: &str,
    ok: F,
) -> serde_json::Value {
    for _ in 0..600 {
        let v = queue_item(a, id).await;
        if ok(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "queue item {id} never got there: {}",
        queue_item(a, id).await
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_uploads_in_order_and_can_pause_move_and_remove() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    // Four seconds at the cap: a slow runner still gets its pause in before the end.
    let big = data(16 << 20);
    let big_file = node.local_file("qbig.bin", &big);
    let small = node.local_file("qsmall.bin", b"small");
    let other = node.local_file("qother.bin", b"other");
    let add = |src: &std::path::Path, label: Option<&str>| {
        body(json!({
            "addr": "127.0.0.1",
            "kind": "upload",
            "request": {"src": src, "dest": "/data"},
            "label": label,
        }))
    };
    let (code, v) = req(a, "POST", "/api/queue", &add(&big_file, None)).await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(v["label"], "qbig.bin");
    let big_id = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(a, "POST", "/api/queue", &add(&small, Some("Small one"))).await;
    let small_id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["label"], "Small one");
    let (_, v) = req(a, "POST", "/api/queue", &add(&other, None)).await;
    let other_id = v["id"].as_str().unwrap().to_string();

    // The big one runs; the other two wait in order.
    queue_wait(a, &big_id, |v| {
        v["status"] == "running" && v["progress"]["bytes_done"].as_u64().unwrap_or(0) >= 1 << 20
    })
    .await;
    assert_eq!(queue_item(a, &small_id).await["position"], 0);
    // The last one moves to the front; the small one goes.
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/queue/{other_id}/move"),
        &body(json!({"position": 0})),
    )
    .await;
    assert_eq!((code, v["position"].as_u64()), (200, Some(0)));
    let (code, v) = req(a, "POST", &format!("/api/queue/{small_id}/remove"), b"").await;
    assert_eq!((code, v["removed"].as_bool()), (200, Some(true)));
    // Pausing the running upload: it stops, keeps what landed, and the line goes on.
    let (code, _) = req(a, "POST", &format!("/api/queue/{big_id}/pause"), b"").await;
    assert_eq!(code, 200);
    queue_wait(a, &big_id, |v| v["status"] == "paused").await;
    queue_wait(a, &other_id, |v| v["status"] == "done").await;
    assert_eq!(
        node.file("/data/qother.bin").as_deref(),
        Some(&b"other"[..])
    );
    assert!(node.file("/data/qsmall.bin").is_none());
    // Resumed, it finishes from where it stopped.
    let (code, _) = req(a, "POST", &format!("/api/queue/{big_id}/resume"), b"").await;
    assert_eq!(code, 200);
    let v = queue_wait(a, &big_id, |v| v["status"] == "done").await;
    assert_eq!(v["runs"], 2, "{v}");
    assert_eq!(node.file("/data/qbig.bin"), Some(big));

    // The list shows every item and how each PS4 stands.
    let (_, v) = req(a, "GET", "/api/queue?console=127.0.0.1", b"").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert_eq!(v["consoles"][0]["state"], "idle");

    // Guards.
    let bad = |kind: &str, request: serde_json::Value| {
        body(json!({"addr": "127.0.0.1", "kind": kind, "request": request}))
    };
    for b in [
        bad("upload", json!({"src": "/nowhere/x", "dest": "/data"})),
        bad("upload", json!({"src": small, "dest": "data"})),
        bad("copy", json!({})),
        bad("install", json!({"src": "/pc/a.zip"})),
    ] {
        let (code, v) = req(a, "POST", "/api/queue", &b).await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{v}"
        );
    }
    let (code, _) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({"kind": "upload", "request": {}})),
    )
    .await;
    assert_eq!(code, 400);
    let (code, v) = req(a, "POST", &format!("/api/queue/{big_id}/pause"), b"").await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")));
    let (code, _) = req(a, "GET", "/api/queue/q-none", b"").await;
    assert_eq!(code, 404);
}

/// A stand-in for the install routes: `old.pkg` is already installed until the game is
/// uninstalled; anything else installs in three looks.
fn fake_install_api(uninstalls: Arc<std::sync::atomic::AtomicUsize>) -> Router {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let looks = Arc::new(AtomicUsize::new(0));
    let gone = uninstalls.clone();
    let start = move |Json(b): Json<serde_json::Value>| {
        let gone = gone.clone();
        async move {
            let src = b["src"].as_str().or(b["path"].as_str()).unwrap_or("");
            if src.ends_with("old.pkg") && gone.load(Ordering::SeqCst) == 0 && b["over"] != true {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "the PS4 refused it (code 0x80990088)",
                        "reason": "refused",
                        "code": "0x80990088",
                        "title_id": "CUSA00001",
                    })),
                )
                    .into_response();
            }
            if src.ends_with("listed.pkg") {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "the PS4 refused it (code 0x80990015)",
                        "reason": "refused",
                        "code": "0x80990015",
                        "title_id": "CUSA00003",
                    })),
                )
                    .into_response();
            }
            Json(json!({
                "ok": true, "task": "7", "content_id": "UP0000-CUSA00002_00-AAAAAAAAAAAAAAAA",
                "title_id": "CUSA00002", "type": "PS4GD", "size": 100, "patch": false,
            }))
            .into_response()
        }
    };
    let status = move || {
        let n = looks.fetch_add(1, Ordering::SeqCst);
        async move {
            Json(json!({
                "ok": true, "task": "7", "transferred": (n.min(2) * 50).to_string(),
                "length": "100", "error": "0x00000000", "rest_sec": 1, "preparing": false,
            }))
        }
    };
    let uninstall = move |Json(b): Json<serde_json::Value>| {
        let uninstalls = uninstalls.clone();
        async move {
            assert_eq!(b["title_id"], "CUSA00001");
            uninstalls.fetch_add(1, Ordering::SeqCst);
            Json(json!({"ok": true, "title_id": "CUSA00001"}))
        }
    };
    Router::new()
        .route("/api/ps4/install/stream", post(start.clone()))
        .route("/api/ps4/install", post(start))
        .route(
            "/api/ps4/fs/stat",
            get(|| async { Json(json!({"ok": true})) }),
        )
        .route(
            "/api/ps4/install/check",
            post(|| async {
                let v = json!({ "error": "a part of this package is missing: Cut_3.pkg",
                                "reason": "part_missing" });
                (StatusCode::CONFLICT, Json(v))
            }),
        )
        .route("/api/ps4/install/status", get(status))
        .route(
            "/api/ps4/install/reach",
            get(|| async { Json(json!({"ok": true})) }),
        )
        .route("/api/ps4/uninstall", post(uninstall))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_installs_and_reinstalls_on_request() {
    let st = state(None);
    let uninstalls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    st.queue
        .attach(fake_install_api(uninstalls.clone()), st.transfers.clone());
    let a = start(st).await;
    let add =
        |src: &str| body(json!({"addr": "192.0.2.10", "kind": "install", "request": {"src": src}}));
    let (code, v) = req(a, "POST", "/api/queue", &add("/pc/new.pkg")).await;
    assert_eq!(code, 201, "{v}");
    let new_id = v["id"].as_str().unwrap().to_string();
    let dir = crate::library::fixture::temp_dir("reinstall");
    let pkg = crate::library::fixture::write(&dir, "old.pkg", &Default::default());
    let (_, v) = req(a, "POST", "/api/queue", &add(pkg.to_str().unwrap())).await;
    let old_id = v["id"].as_str().unwrap().to_string();

    let v = queue_wait(a, &new_id, |v| v["status"] == "done").await;
    assert_eq!(v["title_id"], "CUSA00002");
    assert_eq!(v["info"]["type"], "PS4GD");
    assert_eq!(v["progress"]["length"], 100);
    assert_eq!(v["phase"], "installing");
    // Already on the PS4: failed with its title, and nothing is retried by itself.
    let v = queue_wait(a, &old_id, |v| v["status"] == "failed").await;
    assert_eq!(v["code"], "already_installed", "{v}");
    assert_eq!(v["ps4_code"], "0x80990088");
    assert_eq!(v["title_id"], "CUSA00001");
    // A download of it on the PS4's list already is no installed game: nothing offers to
    // uninstall one.
    let (_, v) = req(a, "POST", "/api/queue", &add("/pc/listed.pkg")).await;
    let id = v["id"].as_str().unwrap().to_string();
    let v = queue_wait(a, &id, |v| v["status"] == "failed").await;
    assert_eq!(v["code"], "refused", "{v}");
    assert_eq!(v["ps4_code"], "0x80990015");
    // A running install cannot pause or be removed; a finished one can be removed.
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/queue/{new_id}/resume"),
        &body(json!({"reinstall": true})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")));
    // Uninstall and install again: not while the package is not there to install.
    let away = dir.join("away");
    std::fs::rename(&pkg, &away).unwrap();
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/queue/{old_id}/resume"),
        &body(json!({"reinstall": true})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let v = queue_wait(a, &old_id, |v| v["status"] == "failed").await;
    assert_eq!(v["code"], "not_a_package", "{v}");
    assert!(v["error"]
        .as_str()
        .unwrap()
        .contains("Nothing was uninstalled"));
    assert_eq!(uninstalls.load(std::sync::atomic::Ordering::SeqCst), 0);
    std::fs::rename(&away, &pkg).unwrap();
    // One already on the PS4 that is now a part of a package: the game there stays.
    let (code, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({"addr": "192.0.2.10", "kind": "install",
                     "request": {"path": "/data/pkg/Cut_2.old.pkg"}})),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    let part_id = v["id"].as_str().unwrap().to_string();
    queue_wait(a, &part_id, |v| v["status"] == "failed").await;
    let again = body(json!({"reinstall": true}));
    let (code, v) = req(a, "POST", &format!("/api/queue/{part_id}/resume"), &again).await;
    assert_eq!(code, 200, "{v}");
    let v = queue_wait(a, &part_id, |v| v["status"] == "failed").await;
    assert_eq!(v["code"], "part_missing", "{v}");
    assert_eq!(v["error"], "a part of this package is missing: Cut_3.pkg");
    assert_eq!(uninstalls.load(std::sync::atomic::Ordering::SeqCst), 0);
    let (code, v) = req(a, "POST", &format!("/api/queue/{old_id}/resume"), b"").await;
    assert_eq!(code, 200, "{v}");
    let v = queue_wait(a, &old_id, |v| v["status"] == "done").await;
    assert_eq!(uninstalls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(v["uninstall_first"].is_null(), "{v}");
    let (code, _) = req(a, "POST", &format!("/api/queue/{new_id}/remove"), b"").await;
    assert_eq!(code, 200);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The PS4 goes away in the middle of "uninstall and install again" (its helper died, the power went,
/// or the answer took too long): once it is back, its list of games says whether the game is gone, and
/// only a PS4 that still lists it is asked again. One that stays away, or whose list cannot be read: the
/// item says that the game may be gone, not that it could not be uninstalled.
#[tokio::test(flavor = "multi_thread")]
async fn a_ps4_that_goes_away_during_the_uninstall_is_asked_whether_the_game_is_gone() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum After {
        /// It went through, but nobody heard.
        Gone,
        /// It did not: the second one does.
        Still,
        /// Nobody can tell.
        Unread,
    }
    for after in [After::Gone, After::Still, After::Unread] {
        let st = state(None);
        let asked = Arc::new(AtomicUsize::new(0));
        let there = Arc::new(AtomicBool::new(true));
        // (What it counts as uninstalled: the install after it works.)
        let gone = Arc::new(AtomicUsize::new(0));
        let (n, t, g) = (asked.clone(), there.clone(), gone.clone());
        let uninstall = move || {
            let (n, t, g) = (n.clone(), t.clone(), g.clone());
            async move {
                let first = n.fetch_add(1, Ordering::SeqCst) == 0;
                if !first || after != After::Still {
                    t.store(false, Ordering::SeqCst);
                    g.store(1, Ordering::SeqCst);
                }
                if first {
                    let v = json!({"error": "the connection ended", "reason": "unreachable"});
                    return (StatusCode::BAD_GATEWAY, Json(v));
                }
                (StatusCode::OK, Json(json!({"ok": true})))
            }
        };
        let games = move || {
            let there = there.load(Ordering::SeqCst);
            async move {
                if after == After::Unread {
                    let v = json!({"error": "no answer", "reason": "unreachable"});
                    return (StatusCode::BAD_GATEWAY, Json(v));
                }
                let mut games = vec![json!({"title_id": "CUSA00009"})];
                if there {
                    games.push(json!({"title_id": "CUSA00001"}));
                }
                (StatusCode::OK, Json(json!({ "games": games })))
            }
        };
        let api = Router::new()
            .route("/api/ps4/uninstall", post(uninstall))
            .route("/api/ps4/games", get(games))
            .fallback_service(fake_install_api(gone.clone()));
        st.queue.attach(api, st.transfers.clone());
        let a = start(st).await;
        let dir = crate::library::fixture::temp_dir("uninstall-lost");
        let pkg = crate::library::fixture::write(&dir, "old.pkg", &Default::default());
        let add = body(
            json!({"addr": "192.0.2.10", "kind": "install", "request": {"src": pkg.to_str().unwrap()}}),
        );
        let (_, v) = req(a, "POST", "/api/queue", &add).await;
        let id = v["id"].as_str().unwrap().to_string();
        queue_wait(a, &id, |v| v["status"] == "failed").await;
        let again = body(json!({"reinstall": true}));
        let (code, v) = req(a, "POST", &format!("/api/queue/{id}/resume"), &again).await;
        assert_eq!(code, 200, "{v}");
        let v = queue_wait(a, &id, |v| v["status"] == "done" || v["status"] == "failed").await;
        let times = asked.load(Ordering::SeqCst);
        assert_eq!(
            times,
            if after == After::Still { 2 } else { 1 },
            "{after:?}"
        );
        if after != After::Unread {
            assert_eq!(v["status"], "done", "{after:?}: {v}");
            assert!(v["uninstall_first"].is_null(), "{v}");
        } else {
            assert_eq!(
                (&v["status"], &v["code"]),
                (&"failed".into(), &"unreachable".into()),
                "{v}"
            );
            assert!(
                v["error"].as_str().unwrap().contains("may be gone already"),
                "{v}"
            );
            // Run again, it starts with the uninstall.
            assert_eq!(v["uninstall_first"], "CUSA00001", "{v}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A backport that is a whole game: installed over the game that is there, nothing uninstalled.
#[tokio::test(flavor = "multi_thread")]
async fn the_queue_installs_over_a_game_on_request() {
    let st = state(None);
    let uninstalls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    st.queue
        .attach(fake_install_api(uninstalls.clone()), st.transfers.clone());
    let a = start(st).await;
    let add =
        body(json!({"addr": "192.0.2.11", "kind": "install", "request": {"src": "/pc/old.pkg"}}));
    let (_, v) = req(a, "POST", "/api/queue", &add).await;
    let id = v["id"].as_str().unwrap().to_string();
    let v = queue_wait(a, &id, |v| v["status"] == "failed").await;
    assert_eq!(v["code"], "already_installed", "{v}");
    let resume = format!("/api/queue/{id}/resume");
    let (code, v) = req(a, "POST", &resume, &body(json!({"over": true}))).await;
    assert_eq!(code, 200, "{v}");
    let v = queue_wait(a, &id, |v| v["status"] == "done").await;
    assert_eq!(v["request"]["over"], true, "{v}");
    assert_eq!(uninstalls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A game that does not install: its update and add-on wait for it, what is not its own goes on, and
/// they follow once the game is there.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_waits_when_its_game_did_not_install() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let st = state(None);
    let works = Arc::new(AtomicBool::new(false));
    let started: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    // The game starts once the others are in line behind it.
    let in_line = Arc::new(tokio::sync::Semaphore::new(0));
    let (ok, seen, go) = (works.clone(), started.clone(), in_line.clone());
    let begin = move |Json(b): Json<serde_json::Value>| {
        let (ok, seen, go) = (ok.clone(), seen.clone(), go.clone());
        async move {
            drop(go.acquire().await.unwrap());
            let src = b["src"].as_str().unwrap().to_string();
            seen.lock().unwrap().push(src.clone());
            if src == "/pc/game.pkg" && !ok.load(Ordering::SeqCst) {
                let v = json!({ "error": "no room", "reason": "refused", "code": "0x80990039" });
                return (StatusCode::CONFLICT, Json(v));
            }
            let game = src == "/pc/game.pkg";
            let title = if src.contains("other") {
                "CUSA00009"
            } else {
                "CUSA00001"
            };
            let v = json!({ "ok": true, "task": 7, "title_id": title,
                            "type": if game { "PS4GD" } else { "PS4DP" }, "patch": !game });
            (StatusCode::OK, Json(v))
        }
    };
    let ended = || async {
        Json(json!({"ok": true, "task": 7, "transferred": 9, "length": 9, "error": "0x00000000"}))
    };
    // What the PS4 has, and what each package is: the game is missing.
    let checks = |Json(b): Json<serde_json::Value>| async move {
        let items: Vec<_> = b["paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let path = p.as_str().unwrap();
                let title = if path.contains("other") {
                    "CUSA00009"
                } else {
                    "CUSA00001"
                };
                let checks = if path.contains("game") {
                    json!([])
                } else {
                    json!([{ "check": "base_game", "state": "warn" }])
                };
                json!({ "path": path, "package": { "title_id": title }, "checks": checks })
            })
            .collect();
        Json(json!({ "items": items }))
    };
    let api = Router::new()
        .route("/api/ps4/install/stream", post(begin))
        .route("/api/ps4/install/preflight", post(checks))
        .route("/api/ps4/install/status", get(ended));
    st.queue.attach(api, st.transfers.clone());
    let a = start(st).await;
    let mut ids = Vec::new();
    for src in ["game", "update", "other", "addon"] {
        let b = body(json!({"addr": "192.0.2.12", "kind": "install",
                            "request": {"src": format!("/pc/{src}.pkg")}}));
        let (code, v) = req(a, "POST", "/api/queue", &b).await;
        assert_eq!(code, 201, "{v}");
        ids.push(v["id"].as_str().unwrap().to_string());
    }
    in_line.add_permits(1);
    let v = queue_wait(a, &ids[0], |v| v["status"] == "failed").await;
    assert_eq!(v["ps4_code"], "0x80990039", "{v}");
    queue_wait(a, &ids[2], |v| v["status"] == "done").await;
    for id in [&ids[1], &ids[3]] {
        let v = queue_item(a, id).await;
        assert_eq!(v["status"], "paused", "{v}");
        assert_eq!(v["code"], "game_not_installed", "{v}");
    }
    assert_eq!(*started.lock().unwrap(), ["/pc/game.pkg", "/pc/other.pkg"]);
    // The game again, and it works: the two follow by themselves.
    works.store(true, Ordering::SeqCst);
    let (code, _) = req(a, "POST", &format!("/api/queue/{}/resume", ids[0]), b"").await;
    assert_eq!(code, 200);
    for id in [&ids[0], &ids[1], &ids[3]] {
        let v = queue_wait(a, id, |v| v["status"] == "done").await;
        assert!(v["code"].is_null(), "{v}");
    }
}

/// An install cancelled on the PS4 ends in the queue as cancelled, though the PS4 goes on showing
/// it where it stopped.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_install_gives_its_place_up() {
    let st = state(None);
    let half = || async {
        Json(
            json!({"ok": true, "task": 7, "transferred": 50, "length": 100, "error": "0x00000000"}),
        )
    };
    let begin = || async { Json(json!({"ok": true, "task": 7, "title_id": "CUSA00002"})) };
    let api = Router::new()
        .route("/api/ps4/install/stream", post(begin))
        .route("/api/ps4/install/status", get(half));
    st.queue.attach(api, st.transfers.clone());
    let queue = st.queue.clone();
    let a = start(st).await;
    let b = body(json!({"addr": "192.0.2.10", "kind": "install", "request": {"src": "/pc/a.pkg"}}));
    let (code, v) = req(a, "POST", "/api/queue", &b).await;
    assert_eq!(code, 201, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    queue_wait(a, &id, |v| v["progress"]["transferred"] == 50).await;
    queue.install_stopped("192.0.2.10:9130", 7);
    let v = queue_wait(a, &id, |v| v["status"] != "running").await;
    assert_eq!(
        (&v["status"], &v["code"]),
        (&json!("cancelled"), &json!("cancelled")),
        "{v}"
    );
    // The PS4 hands the number out again.
    queue.install_began("192.0.2.10", 7);
    assert!(!queue.install_was_stopped("192.0.2.10", 7));
}

/// A refusal's reason ("uninstall and install again" while the game runs) is no code of the PS4's.
#[test]
fn only_the_ps4s_own_code_is_called_that() {
    let of = |v| queue::ps4_code(&v);
    let refused = json!({"reason": "refused", "code": "0x80990088"});
    assert_eq!(of(refused).as_deref(), Some("0x80990088"));
    assert_eq!(
        of(json!({"reason": "game_running", "code": "game_running"})),
        None
    );
    assert_eq!(of(json!({"reason": "refused", "code": ""})), None);
}

#[test]
fn the_queue_comes_back_after_a_restart() {
    let dir = crate::test_tmp::temp_path(format!("ps4u-queue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(queue::FILE);
    std::fs::write(
        &file,
        json!({"version": 1, "items": [
            {"id": "q1", "console": "192.0.2.10", "addr": "192.0.2.10", "kind": "upload",
             "label": "a", "status": "running", "request": {}, "added_at_ms": 1},
            {"id": "q2", "console": "192.0.2.10", "addr": "192.0.2.10", "kind": "install",
             "label": "b", "status": "queued", "request": {"path": "/data/b.pkg"}, "added_at_ms": 2},
            {"id": "q3", "kind": "from a newer engine"}
        ]})
        .to_string(),
    )
    .unwrap();
    let q = queue::Queue::from_data_dir(Some(&dir));
    drop(q);
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let items = kept["items"].as_array().unwrap();
    // What a newer engine put there stays, as it was, for the engine that knows it.
    assert_eq!(items.len(), 3);
    assert_eq!(items[2], json!({"id": "q3", "kind": "from a newer engine"}));
    assert_eq!(items[0]["status"], "interrupted");
    assert_eq!(items[0]["code"], "interrupted");
    assert_eq!(items[1]["status"], "queued");
    // A file that does not read is set aside, and the queue starts empty.
    std::fs::write(&file, b"{not json").unwrap();
    let _ = queue::Queue::from_data_dir(Some(&dir));
    assert!(dir.join("engine-queue.json.bad").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An upload interrupted by a restart goes on as its own upload job, never as another upload that
/// got its old transfer's id (they start again at `t1` with each engine).
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_upload_resumes_as_itself_after_a_restart() {
    let node = TestNode::start().await;
    let big = data(8 << 20);
    let mine = node.local_file("mine.bin", &big);
    let other = node.local_file("other.bin", &data(8 << 20));
    // (The first one slowly: it is stopped in the middle, also on a computer busy with other tests.)
    let slow = |mib: u64| {
        Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
            bandwidth_cap: Some(mib << 20),
            backoff: Some(Duration::from_millis(20)),
            ..Default::default()
        }))
    };
    let from_file = |file: std::path::PathBuf| {
        Arc::new(queue::Queue::build(
            Some(file),
            Arc::new(|_| Box::pin(async { true })),
            queue::Timing {
                tick: Duration::from_millis(20),
                settle: Duration::ZERO,
                install_poll: Duration::from_millis(20),
                back: Duration::from_millis(400),
            },
        ))
    };
    let (one, two) = (
        node.scratch().join("q1.json"),
        node.scratch().join("q2.json"),
    );
    let mut st = state(Some(node.client.clone()));
    (st.transfers, st.queue) = (slow(1), from_file(one.clone()));
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({"addr": "127.0.0.1", "kind": "upload",
                     "request": {"src": mine, "dest": "/data"}})),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let job = v["request"]["job_id"].as_str().unwrap().to_string();
    queue_wait(a, &id, |v| {
        v["progress"]["bytes_done"].as_u64().unwrap_or(0) >= 1 << 20
    })
    .await;
    // The engine stops here: what it had on disk is all the next one knows.
    std::fs::copy(&one, &two).unwrap();
    req(
        a,
        "POST",
        &format!("/api/queue/{id}/remove"),
        &body(json!({"cancel": true})),
    )
    .await;
    wait_for(a, "t1", |t| t["state"] == "cancelled").await;

    let mut st = state(Some(node.client.clone()));
    (st.transfers, st.queue) = (slow(4), from_file(two));
    let a = start(st).await;
    assert_eq!(queue_item(a, &id).await["status"], "interrupted");
    // Someone's own upload is the new engine's t1.
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": other, "dest": "/data"})),
    )
    .await;
    assert_eq!(v["id"], "t1");
    req(a, "POST", "/api/transfers/t1/pause", b"").await;
    wait_for(a, "t1", |t| t["state"] == "paused").await;
    req(a, "POST", &format!("/api/queue/{id}/resume"), b"").await;
    let v = queue_wait(a, &id, |v| v["status"] == "done").await;
    assert_ne!(v["job"], "t1", "{v}");
    let (_, list) = req(a, "GET", "/api/transfers", b"").await;
    assert_eq!(list["transfers"][0]["state"], "paused", "{list}");
    assert_eq!(list["transfers"][1]["job_id"], job, "{list}");
    assert_eq!(node.file("/data/mine.bin"), Some(big));
}

/// A queue upload paused for one sent now stays the running item and ends with its upload.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_upload_waits_out_one_sent_now() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    let big = node.local_file("qnow-big.bin", &data(8 << 20));
    let small = node.local_file("qnow-small.bin", &data(2 << 20));
    let (_, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({"addr": "127.0.0.1", "kind": "upload",
                     "request": {"src": big, "dest": "/data"}})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    queue_wait(a, &id, |v| {
        v["progress"]["bytes_done"].as_u64().unwrap_or(0) > 0
    })
    .await;
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": small, "dest": "/data"})),
    )
    .await;
    let now = v["id"].as_str().unwrap().to_string();
    let (code, v) = req(a, "POST", &format!("/api/transfers/{now}/send-now"), b"").await;
    assert_eq!(code, 200, "{v}");
    wait_for(a, "t1", |t| t["state"] == "paused").await;
    wait_for(a, &now, |t| t["state"] == "done").await;
    let v = queue_wait(a, &id, |v| v["status"] != "running").await;
    assert_eq!(
        (v["status"].as_str(), &v["runs"]),
        (Some("done"), &json!(1))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_takes_an_archive_and_a_link_install() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    std::fs::create_dir_all(node.scratch().join("pc")).unwrap();
    let zip = node.scratch().join("pc/Queued.zip");
    write_zip(
        &zip,
        &[
            ("Queued/a.bin", &data(50_000)),
            ("Queued/b.txt", b"b"),
            ("Queued/.DS_Store", b"junk"),
        ],
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({
            "addr": "127.0.0.1",
            "kind": "archive",
            "request": {"archive": zip, "dest": "/data/games", "excludes": [".DS_Store"], "left_out": 1},
        })),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(v["label"], "Queued.zip");
    assert_eq!(v["request"]["excludes"], json!([".DS_Store"]), "{v}");
    assert_eq!(v["request"]["left_out"], 1, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let v = queue_wait(a, &id, |v| v["status"] == "done" || v["status"] == "failed").await;
    assert_eq!(v["status"], "done", "{v}");
    assert_eq!(node.file("/data/games/Queued/a.bin"), Some(data(50_000)));
    assert_eq!(
        node.file("/data/games/Queued/b.txt").as_deref(),
        Some(&b"b"[..])
    );
    // Its leave-out list reached the upload.
    assert_eq!(node.file("/data/games/Queued/.DS_Store"), None);
    // The transfer it ran is an archive one.
    let (_, list) = req(a, "GET", "/api/transfers", b"").await;
    let t = &list["transfers"][0];
    assert_eq!(t["archive"], "zip", "{t}");
    // A password never shows in the item.
    let (code, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({
            "addr": "127.0.0.1",
            "kind": "archive",
            "request": {"archive": zip, "dest": "/data/other", "password": "secret"},
            "position": 0,
        })),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    assert!(!v.to_string().contains("secret"), "{v}");
    assert_eq!(v["needs_password"], true);
    // An install from a link waits for the route to read it: it goes on the line as it is.
    let (code, v) = req(
        a,
        "POST",
        "/api/queue",
        &body(json!({
            "addr": "192.0.2.10",
            "kind": "install",
            "request": {"src": "https://example.invalid/files/Game.pkg?token=1"},
        })),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(v["label"], "Game.pkg");
}

async fn auto_state(a: SocketAddr) -> serde_json::Value {
    let (code, v) = req(a, "GET", "/api/ps4/saves/auto", b"").await;
    assert_eq!(code, 200, "{v}");
    v
}

/// Waits for a pass after `after_ms` for the first PS4 on the list.
async fn auto_pass_after(a: SocketAddr, after_ms: u64) -> serde_json::Value {
    for _ in 0..400 {
        let v = auto_state(a).await;
        let c = &v["consoles"][0];
        if c["last_pass_ms"].as_u64().unwrap_or(0) > after_ms && c["running"] == false {
            return c["last"].clone();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no backup pass: {}", auto_state(a).await);
}

/// A save with one half missing on the PS4 leaves no empty file in the backup (a restore would
/// upload it), and a backup goes back only to the game it was made of.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_backup_keeps_only_what_it_read_and_restores_only_its_own_game() {
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/sdimg_SAVE0"), data(3000));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let dest = node.scratch().join("backups");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backup",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "dest": dest})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["files"], 1, "{v}");
    let folder = std::path::PathBuf::from(v["folder"].as_str().unwrap());
    let user = folder.join("10c8cf6e");
    assert_eq!(std::fs::read(user.join("sdimg_SAVE0")).unwrap(), data(3000));
    assert!(!user.join("SAVE0.bin").exists(), "an empty half was left");
    assert_eq!(
        crate::saves::backup_title(&folder).as_deref(),
        Some("CUSA00001")
    );

    for (tid, reason) in [("CUSA00002", "wrong_title"), ("CUSA00001", "")] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/saves/restore",
            &body(json!({"addr": "127.0.0.1", "title_id": tid, "folder": folder})),
        )
        .await;
        if reason.is_empty() {
            assert_ne!(v["reason"], "wrong_title", "{v}");
        } else {
            assert_eq!((code, v["reason"].as_str()), (400, Some(reason)), "{v}");
        }
    }
    // A folder that names no game at all.
    let stray = node.scratch().join("stray");
    std::fs::create_dir_all(stray.join("10c8cf6e")).unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/restore",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "folder": stray})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("wrong_title")));
}

/// A restore never leaves a save with one half from the backup and the other the PS4's own. An
/// image that cannot be sent: its key is not sent either. An image that arrived and a key that
/// then failed: the PS4's own image goes back.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_fails_half_way_leaves_no_mixed_save() {
    use std::os::unix::fs::PermissionsExt;
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00777";
    let put = |image: Vec<u8>, key: Vec<u8>| {
        node.put(&format!("{save}/sdimg_SAVE0"), image);
        node.put(&format!("{save}/SAVE0.bin"), key);
    };
    let on_ps4 = || {
        (
            node.file(&format!("{save}/sdimg_SAVE0")).unwrap(),
            node.file(&format!("{save}/SAVE0.bin")).unwrap(),
        )
    };
    put(data(3000), data(96));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let dest = node.scratch().join("backups");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backup",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00777", "dest": dest})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let folder = std::path::PathBuf::from(v["folder"].as_str().unwrap());
    let user = folder.join("10c8cf6e");
    // The PS4 plays on: both halves are newer than the backup.
    let (own_image, own_key) = (b"the PS4's own image".to_vec(), b"its key".to_vec());
    put(own_image.clone(), own_key.clone());
    let unreadable = |name: &str, off: bool| {
        let mode = if off { 0o000 } else { 0o644 };
        std::fs::set_permissions(user.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let restore = || async {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/saves/restore",
            &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00777", "folder": folder})),
        )
        .await;
        assert_eq!(code, 200, "{v}");
        let ids: Vec<String> = v["transfers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids.len(), 2, "{v}");
        ids
    };

    // The image cannot be read: neither half is sent.
    unreadable("sdimg_SAVE0", true);
    if std::fs::read(user.join("sdimg_SAVE0")).is_ok() {
        // Root reads anything: the test cannot make a file unreadable.
        return;
    }
    let ids = restore().await;
    let image = wait_for(a, &ids[0], |t| t["state"] == "failed").await;
    assert!(
        image["src"].as_str().unwrap().ends_with("sdimg_SAVE0"),
        "{image}"
    );
    let key = wait_for(a, &ids[1], |t| t["state"] == "failed").await;
    assert_eq!(key["reason"], "other_half", "{key}");
    assert_eq!(on_ps4(), (own_image.clone(), own_key.clone()));
    // The image is tried again and arrives: its key follows by itself.
    unreadable("sdimg_SAVE0", false);
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/transfers/{}/retry", ids[0]),
        b"{}",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    wait_for(a, &ids[1], |t| t["state"] == "done").await;
    assert_eq!(on_ps4(), (data(3000), data(96)));

    // The image arrives and the key cannot be read: the PS4's own image goes back. (A safety
    // backup is named by the second: the next restore is in another one.)
    tokio::time::sleep(Duration::from_millis(1100)).await;
    put(own_image.clone(), own_key.clone());
    unreadable("SAVE0.bin", true);
    let ids = restore().await;
    let key = wait_for(a, &ids[1], |t| t["reason"] == "undone").await;
    assert_eq!(key["state"], "failed", "{key}");
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/transfers/{}/retry", ids[1]),
        b"{}",
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("undone")), "{v}");
    let mut now = on_ps4();
    for _ in 0..400 {
        if now.0 == own_image {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        now = on_ps4();
    }
    assert_eq!(now, (own_image, own_key), "the save is half the backup's");
    unreadable("SAVE0.bin", false);
}

/// A user whose saves cannot be listed fails the backup, rather than being left out of one that
/// says it went well; a user with no saves at all is fine.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_never_leaves_a_user_out_quietly() {
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    node.put("/user/home/10c8cf6f/nothing.txt", b"x".to_vec());
    let a = start(state(Some(node.client.clone()))).await;
    let backup = || {
        let dest = node.scratch().join("b");
        body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "dest": dest}))
    };
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup()).await;
    assert_eq!(code, 200, "{v}");
    // A list that fails (here: it is not a folder).
    node.put("/user/home/10c8cf6a/savedata", b"x".to_vec());
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup()).await;
    assert_eq!(code, 422, "{v}");
    req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": node.scratch().join("b"), "add_console": "127.0.0.1"})),
    )
    .await;
    let last = auto_pass(a).await;
    assert!(last["error"].is_string(), "{last}");
    assert_eq!(last["backed_up"], json!([]));
}

/// "Back up" with no folder named goes to the backup folder chosen for the automatic ones: the
/// list Restore… opens reads it there.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_by_hand_goes_to_the_backup_folder_that_was_chosen() {
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let a = start(state(Some(node.client.clone()))).await;
    let chosen = node.scratch().join("chosen");
    req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({ "dir": chosen })),
    )
    .await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backup",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let folder = v["folder"].as_str().unwrap().to_string();
    assert!(std::path::Path::new(&folder).starts_with(&chosen), "{v}");
    let (_, list) = req(a, "GET", "/api/ps4/saves/backups?title_id=CUSA00001", b"").await;
    assert_eq!(list["backups"][0]["folder"], folder.as_str(), "{list}");
}

/// A backup counts its files and bytes as it goes, for the Saves screen's progress line; the
/// progress route says nothing runs once it is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_backup_counts_its_files_and_bytes_as_it_goes() {
    // A title of its own: the progress list is shared, and other tests back up CUSA00001 at once.
    use std::sync::atomic::Ordering::Relaxed;
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00541";
    node.put(&format!("{save}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let titles = crate::saves::collect_all(&node.client, "127.0.0.1")
        .await
        .unwrap();
    let p = crate::saves::Progress::default();
    let dir = node.scratch().join("counted");
    let (files, bytes) = crate::saves::backup_titles_counted(
        &node.client,
        "127.0.0.1",
        "CUSA00541",
        &titles,
        &dir,
        "20261208-000000",
        Some(&p),
    )
    .await
    .unwrap();
    assert_eq!((files, bytes), (2, 3096));
    assert_eq!(p.files_done.load(Relaxed), 2);
    assert_eq!(p.bytes_done.load(Relaxed), 3096);

    let copied_image = dir.join("10c8cf6e/sdimg_SAVE0");
    std::fs::write(&copied_image, b"existing backup").unwrap();
    assert!(crate::saves::backup_titles(
        &node.client,
        "127.0.0.1",
        "CUSA00541",
        &titles,
        &dir,
        "20261208-000000"
    )
    .await
    .is_err());
    assert_eq!(std::fs::read(copied_image).unwrap(), b"existing backup");

    #[cfg(unix)]
    {
        let link = node.scratch().join("linked-title");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(crate::saves::backup_titles(
            &node.client,
            "127.0.0.1",
            "CUSA00541",
            &titles,
            &link.join("20261208-000001"),
            "20261208-000001"
        )
        .await
        .is_err());
        assert!(!dir.join("20261208-000001").exists());
    }

    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backup",
        &body(
            json!({"addr": "127.0.0.1", "title_id": "CUSA00541", "dest": node.scratch().join("b")}),
        ),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/saves/backup/progress?addr=127.0.0.1&title_id=CUSA00541",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["running"], false, "{v}");
    assert_eq!(v["bytes_done"], 0, "{v}");
    let (code, _) = req(
        a,
        "GET",
        "/api/ps4/saves/backup/progress?addr=127.0.0.1&title_id=nope",
        b"",
    )
    .await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_are_backed_up_when_they_change_keeping_a_few_versions() {
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("backups");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": dir, "keep": 2, "add_console": "127.0.0.1", "notice": true})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["settings"]["consoles"], json!(["127.0.0.1"]));
    assert_eq!(v["settings"]["notice"], true);
    assert_eq!(v["settings"]["enabled"], false);

    // A pass by hand: every game the first time.
    let run = || body(json!({"addr": "127.0.0.1"}));
    let (code, _) = req(a, "POST", "/api/ps4/saves/auto/run", &run()).await;
    assert_eq!(code, 202);
    let last = auto_pass_after(a, 0).await;
    assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
    let folder = std::path::PathBuf::from(last["backed_up"][0]["folder"].as_str().unwrap());
    assert!(folder.ends_with(folder.file_name().unwrap()));
    assert!(folder.to_string_lossy().ends_with("-auto"));
    assert_eq!(
        std::fs::read(folder.join("10c8cf6e/sdimg_SAVE0")).unwrap(),
        data(3000)
    );
    let at = last["at_ms"].as_u64().unwrap();
    // The PS4 said so on its screen.
    let (_, v) = req(a, "GET", "/api/ps4/notif/list?addr=127.0.0.1", b"").await;
    assert_eq!(
        v["notifications"][0]["text"], "PS4Upload: saves of 1 game backed up",
        "{v}"
    );

    // Nothing changed: nothing new.
    req(a, "POST", "/api/ps4/saves/auto/run", &run()).await;
    let last = auto_pass_after(a, at).await;
    assert_eq!(
        (
            last["backed_up"].as_array().unwrap().len(),
            last["unchanged"].as_u64()
        ),
        (0, Some(1))
    );
    let mut at = last["at_ms"].as_u64().unwrap();

    // Two changes: two more versions, and only two are kept. (A second apart: the folders are
    // named by the second.)
    for size in [3001, 3002] {
        tokio::time::sleep(Duration::from_millis(1100)).await;
        node.put(&format!("{save}/sdimg_SAVE0"), data(size));
        req(a, "POST", "/api/ps4/saves/auto/run", &run()).await;
        let last = auto_pass_after(a, at).await;
        assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
        at = last["at_ms"].as_u64().unwrap();
    }
    let (code, v) = req(a, "GET", "/api/ps4/saves/backups?title_id=CUSA00001", b"").await;
    assert_eq!(code, 200);
    let list = v["backups"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{v}");
    assert!(list
        .iter()
        .all(|b| b["auto"] == true && b["users"] == json!(["10c8cf6e"])));
    let newest = std::path::PathBuf::from(list[0]["folder"].as_str().unwrap());
    assert_eq!(
        std::fs::read(newest.join("10c8cf6e/sdimg_SAVE0")).unwrap(),
        data(3002)
    );

    // Guards.
    for bad in [
        json!({"keep": 0}),
        json!({"interval_minutes": 1}),
        json!({"dir": "relative"}),
    ] {
        let (code, v) = req(a, "POST", "/api/ps4/saves/auto", &body(bad)).await;
        assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
    }
    let (code, _) = req(a, "GET", "/api/ps4/saves/backups?title_id=nope", b"").await;
    assert_eq!(code, 400);
    let (code, _) = req(a, "POST", "/api/ps4/saves/auto/run", &body(json!({}))).await;
    assert_eq!(code, 400);
}

/// A pass by hand, a second after the last (the folders are named by the second).
async fn auto_pass(a: SocketAddr) -> serde_json::Value {
    let after = auto_state(a).await["consoles"][0]["last_pass_ms"]
        .as_u64()
        .unwrap_or(0);
    if after > 0 {
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto/run",
        &body(json!({"addr": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    auto_pass_after(a, after).await
}

/// A game is unchanged only while its backup is where backups go now, and a copy of saves that
/// are kept already never pushes out an older version.
#[tokio::test(flavor = "multi_thread")]
async fn an_automatic_backup_is_made_again_in_another_folder_and_never_twice_in_one() {
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let a = start(state(Some(node.client.clone()))).await;
    let (one, two) = (node.scratch().join("one"), node.scratch().join("two"));
    let set =
        |dir: &std::path::Path| body(json!({"dir": dir, "keep": 2, "add_console": "127.0.0.1"}));
    req(a, "POST", "/api/ps4/saves/auto", &set(&one)).await;
    for size in [3001, 3002] {
        node.put(&format!("{save}/sdimg_SAVE0"), data(size));
        let last = auto_pass(a).await;
        assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
    }
    // Another folder: backed up there too.
    req(a, "POST", "/api/ps4/saves/auto", &set(&two)).await;
    let last = auto_pass(a).await;
    assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
    // Back to the first, which holds these saves already: its two versions are left as they are.
    req(a, "POST", "/api/ps4/saves/auto", &set(&one)).await;
    let last = auto_pass(a).await;
    assert_eq!((last["unchanged"].as_u64()), Some(1), "{last}");
    let mut sizes: Vec<u64> = saves_auto::versions(&one, Some("CUSA00001"))
        .iter()
        .map(|v| v.bytes)
        .collect();
    sizes.sort();
    assert_eq!(sizes, [3001 + 96, 3002 + 96]);
    // Its folder removed by hand: backed up again.
    std::fs::remove_dir_all(&one).unwrap();
    let last = auto_pass(a).await;
    assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
}

/// A server added later gets the versions kept here, and one that is down gets them when it is
/// back, without the local versions being made again (and the older ones pruned) meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_gets_the_backups_it_does_not_have_yet() {
    use crate::sources::store::{conn, Protocol, Secret};
    let node = TestNode::start().await;
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let r = crate::sources::pool::testing::install_global(&[("/saves-test/x", b"x")]);
    let server = || {
        r.store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id
    };
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("backups");
    let set = |v: serde_json::Value| body(v);
    req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &set(json!({"dir": dir, "keep": 2, "add_console": "127.0.0.1"})),
    )
    .await;
    for size in [3001, 3002] {
        node.put(&format!("{save}/sdimg_SAVE0"), data(size));
        auto_pass(a).await;
    }
    let kept = || saves_auto::versions(&dir, Some("CUSA00001"));
    let before = kept();
    assert_eq!(before.len(), 2);

    // The server is gone: each pass says so, and the versions here stay the same two.
    let down = server();
    let to = |id: &str| json!({"server": {"source": id, "folder": "saves-test"}});
    let (code, v) = req(a, "POST", "/api/ps4/saves/auto", &set(to(&down))).await;
    assert_eq!(code, 200, "{v}");
    r.store.remove(&down).unwrap();
    for _ in 0..2 {
        let last = auto_pass(a).await;
        assert_eq!(last["unchanged"], 1, "{last}");
        assert_eq!(last["waiting"][0]["why"], "server", "{last}");
        assert_eq!(kept(), before);
    }
    // One that answers: both versions get there, saves and all, and only once.
    let up = server();
    let (code, v) = req(a, "POST", "/api/ps4/saves/auto", &set(to(&up))).await;
    assert_eq!(code, 200, "{v}");
    let last = auto_pass(a).await;
    assert_eq!(last["waiting"], json!([]), "{last}");
    let sent = |version: &saves_auto::Version| {
        let name = std::path::Path::new(&version.folder).file_name().unwrap();
        format!(
            "remote://{up}/saves-test/127.0.0.1/CUSA00001/{}/10c8cf6e/sdimg_SAVE0",
            name.to_string_lossy()
        )
    };
    for v in &before {
        let got = crate::sources::api::stat(&sent(v)).await.unwrap();
        assert_eq!(got.size, v.bytes - 96);
    }
    assert_eq!(kept(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn turned_on_the_engine_backs_up_by_itself() {
    let node = TestNode::start().await;
    node.put("/user/home/10c8cf6e/savedata/CUSA00002/sdimg_A", data(10));
    node.put("/user/home/10c8cf6e/savedata/CUSA00002/A.bin", data(5));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("auto");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": dir, "enabled": true, "consoles": ["127.0.0.1"]})),
    )
    .await;
    assert_eq!(code, 200);
    // Seen for the first time since the engine started: a pass, with no one asking.
    let last = auto_pass_after(a, 0).await;
    assert_eq!(last["backed_up"][0]["title_id"], "CUSA00002", "{last}");
    let v = auto_state(a).await;
    assert!(v["consoles"][0]["next_pass_ms"].as_u64().is_some(), "{v}");
    assert_eq!(v["consoles"][0]["games_known"], 1);
    // Off: the PS4 stays on the list, nothing runs by itself.
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"enabled": false, "remove_console": "127.0.0.1"})),
    )
    .await;
    assert_eq!(v["settings"]["consoles"], json!([]));
}

async fn schedule_task(a: SocketAddr, id: &str) -> serde_json::Value {
    let (code, v) = req(a, "GET", "/api/schedules", b"").await;
    assert_eq!(code, 200);
    v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .cloned()
        .unwrap()
}

async fn schedule_ran(a: SocketAddr, id: &str) -> serde_json::Value {
    // Up to 30 s: a PS4 that does not answer is looked at a few times.
    for _ in 0..1200 {
        let t = schedule_task(a, id).await;
        if t["last"].is_object() && t["running"] == false {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("task {id} never ran: {}", schedule_task(a, id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_save_backup_runs_at_its_time() {
    let node = TestNode::start().await;
    node.put("/user/home/10c8cf6e/savedata/CUSA00003/sdimg_A", data(10));
    node.put("/user/home/10c8cf6e/savedata/CUSA00003/A.bin", data(5));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("sched");
    req(a, "POST", "/api/ps4/saves/auto", &body(json!({"dir": dir}))).await;
    let soon = crate::logs::now_ms() + 300;
    let (code, v) = req(
        a,
        "POST",
        "/api/schedules",
        &body(json!({"action": "save_backup", "addr": "127.0.0.1", "repeat": "once", "at_ms": soon, "tz_offset_min": 60})),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(v["label"], "Save backup");
    assert_eq!(v["next_ms"], soon);
    let id = v["id"].as_str().unwrap().to_string();
    let t = schedule_ran(a, &id).await;
    assert_eq!(t["last"]["ok"], true, "{t}");
    assert_eq!(t["last"]["figures"]["backed_up"], 1);
    // Once: it is off now.
    assert_eq!(t["enabled"], false);
    let (_, v) = req(a, "GET", "/api/schedules", b"").await;
    assert_eq!(v["tz_offset_min"], 60);
    let (code, _) = req(a, "POST", &format!("/api/schedules/{id}/remove"), b"").await;
    assert_eq!(code, 200);
    let (code, _) = req(a, "POST", &format!("/api/schedules/{id}/remove"), b"").await;
    assert_eq!(code, 404);
}

/// A PS4 that is on, with a helper that says all it does (nothing) and one other device that does
/// nothing either.
async fn quiet_ps4() -> TestNode {
    let node = TestNode::start().await;
    node.with_devices(None);
    node.set_activity(json!([]));
    node.set_busy(json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0}));
    node
}

/// A stand-in for the routes a task calls: rest mode, and a cleanup scan done at the second look.
fn fake_task_api(power: Arc<std::sync::Mutex<Vec<serde_json::Value>>>) -> Router {
    let looks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rest = move |Json(b): Json<serde_json::Value>| {
        let power = power.clone();
        async move {
            power.lock().unwrap().push(b);
            Json(json!({"ok": true}))
        }
    };
    let scan = || async { Json(json!({"id": "c1", "state": "running"})) };
    let status = move || {
        let n = looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        async move {
            if n == 0 {
                Json(json!({"id": "c1", "state": "running"}))
            } else {
                Json(json!({"id": "c1", "state": "done", "items": [{}, {}], "total_bytes": 4096}))
            }
        }
    };
    Router::new()
        .route("/api/ps4/power", post(rest))
        .route("/api/ps4/cleanup/scan", post(scan))
        .route("/api/ps4/cleanup/scan/{id}", get(status))
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_run_by_hand_rest_scan_and_remind() {
    let node = quiet_ps4().await;
    let st = state(Some(node.client.clone()));
    let power = Arc::new(std::sync::Mutex::new(Vec::new()));
    st.schedules.attach(fake_task_api(power.clone()));
    let a = start(st).await;
    let add = |v: serde_json::Value| body(v);
    let (code, v) = req(
        a,
        "POST",
        "/api/schedules",
        &add(json!({"action": "rest", "addr": "127.0.0.1", "repeat": "daily", "time": "02:00"})),
    )
    .await;
    assert_eq!(code, 201, "{v}");
    assert!(v["next_ms"].as_u64().is_some());
    let rest = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(
        a,
        "POST",
        "/api/schedules",
        &add(json!({"action": "cleanup_scan", "addr": "127.0.0.1", "repeat": "weekly", "time": "03:00", "weekdays": [0, 6]})),
    )
    .await;
    let scan = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(
        a,
        "POST",
        "/api/schedules",
        &add(json!({"action": "reminder", "label": "Back up the cheats", "repeat": "daily", "time": "20:00"})),
    )
    .await;
    let note = v["id"].as_str().unwrap().to_string();

    // One at a time on a PS4: each when the one before it ended.
    for id in [&rest, &scan, &note] {
        let (code, _) = req(a, "POST", &format!("/api/schedules/{id}/run"), b"").await;
        assert_eq!(code, 202);
        schedule_ran(a, id).await;
    }
    let t = schedule_ran(a, &rest).await;
    assert_eq!(t["last"]["ok"], true, "{t}");
    assert_eq!(
        power.lock().unwrap()[0],
        json!({"addr": "127.0.0.1", "op": "rest"})
    );
    let t = schedule_ran(a, &scan).await;
    assert_eq!(
        t["last"]["figures"],
        json!({"items": 2, "bytes": 4096}),
        "{t}"
    );
    let t = schedule_ran(a, &note).await;
    assert_eq!(t["last"]["message"], "Back up the cheats");

    // Switched off and changed.
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/schedules/{note}"),
        &body(json!({"enabled": false, "time": "21:15"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["enabled"].as_bool(), v["time"].as_str()),
        (Some(false), Some("21:15"))
    );
    assert!(v["next_ms"].is_null());

    // Guards.
    for bad in [
        json!({"action": "rest", "repeat": "daily", "time": "02:00"}),
        json!({"action": "reminder", "repeat": "daily", "time": "2pm"}),
        json!({"action": "reminder", "repeat": "weekly", "time": "02:00"}),
        json!({"action": "reminder", "repeat": "once"}),
        json!({"action": "shutdown", "repeat": "once", "at_ms": 1}),
    ] {
        let (code, _) = req(a, "POST", "/api/schedules", &body(bad.clone())).await;
        assert!(code == 400 || code == 422, "{bad}: {code}");
    }
    let (code, _) = req(a, "POST", "/api/schedules/s-none/run", b"").await;
    assert_eq!(code, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_waits_for_an_install_started_outside_the_queue() {
    let node = quiet_ps4().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/schedules",
        &body(json!({"action": "rest", "addr": "127.0.0.1", "repeat": "daily", "time": "02:00"})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    let run = crate::install_runs::RunHandle::begin(&st, "127.0.0.1", "stream", "/pc/a.pkg");
    req(a, "POST", &format!("/api/schedules/{id}/run"), b"").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(schedule_task(a, &id).await["running"], true);
    assert!(node.power_calls().is_empty());
    run.fail("cancelled", "stopped", None);
    let t = schedule_ran(a, &id).await;
    assert_eq!(t["last"]["steps"][0]["code"], "resting", "{t}");
    assert_eq!(node.power_calls().last().map(String::as_str), Some("rest"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_came_due_while_the_engine_was_off_is_missed_not_run_late() {
    let st = state(None);
    let a = start(st.clone()).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/schedules",
        &body(
            json!({"action": "reminder", "repeat": "daily", "time": "00:00", "tz_offset_min": 0}),
        ),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    // Seen two days later, an hour after midnight: that run is an hour late.
    let later = crate::logs::now_ms() + 2 * 86_400_000;
    let at_one = later - later % 86_400_000 + 3_600_000;
    st.schedules.tick_once_at(&st, at_one);
    let t = schedule_task(a, &id).await;
    assert_eq!(t["missed_ms"], at_one - 3_600_000, "{t}");
    assert!(t["last"].is_null());
    let (_, v) = req(
        a,
        "POST",
        &format!("/api/schedules/{id}"),
        &body(json!({"clear_missed": true})),
    )
    .await;
    assert!(v["missed_ms"].is_null());
}

async fn speed_wait(a: SocketAddr, id: &str) -> serde_json::Value {
    for _ in 0..600 {
        let (code, v) = req(a, "GET", &format!("/api/net/speed-test/{id}"), b"").await;
        assert_eq!(code, 200, "{v}");
        if v["state"] != "running" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("speed test {id} never ended");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_speed_test_measures_both_ways_and_leaves_nothing_behind() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    let data = node.scratch().join("engine-data");
    st.data_dir = Some(data.clone());
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/net/speed-test",
        &body(json!({"addr": "127.0.0.1", "size_mib": 8})),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    assert_eq!(v["bytes"], 8 << 20);
    let id = v["id"].as_str().unwrap().to_string();
    let v = speed_wait(a, &id).await;
    assert_eq!(v["state"], "done", "{v}");
    assert!(v["up_bps"].as_u64().unwrap() > 0, "{v}");
    assert!(v["down_bps"].as_u64().unwrap() > 0, "{v}");
    assert_eq!(v["cleaned"], true);
    // Nothing left on either side.
    assert!(node
        .file("/data/ps4upload/speedtest/ps4upload-speedtest.bin")
        .is_none());
    assert!(!node.local_path("/data/ps4upload/speedtest").exists());
    let left = std::fs::read_dir(data.join("speedtest"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(left, 0);

    // Guards.
    let (code, _) = req(
        a,
        "POST",
        "/api/net/speed-test",
        &body(json!({"addr": "127.0.0.1", "size_mib": 5000})),
    )
    .await;
    assert_eq!(code, 400);
    let (code, _) = req(a, "GET", "/api/net/speed-test/none", b"").await;
    assert_eq!(code, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_speed_test_waits_for_nothing_else_on_the_ps4_and_can_be_stopped() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    // A slow upload keeps the PS4 busy.
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(2 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let file = node.local_file("busy.bin", &data(6 << 20));
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data"})),
    )
    .await;
    let t = v["id"].as_str().unwrap().to_string();
    let (code, v) = req(
        a,
        "POST",
        "/api/net/speed-test",
        &body(json!({"addr": "127.0.0.1", "size_mib": 8})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")));
    req(a, "POST", &format!("/api/transfers/{t}/cancel"), b"").await;
    wait_for(a, &t, |t| t["state"] == "cancelled").await;

    let (code, v) = req(
        a,
        "POST",
        "/api/net/speed-test",
        &body(json!({"addr": "127.0.0.1", "size_mib": 64})),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let (code, _) = req(a, "POST", &format!("/api/net/speed-test/{id}/cancel"), b"").await;
    assert_eq!(code, 200);
    let v = speed_wait(a, &id).await;
    assert_eq!(v["state"], "cancelled", "{v}");
    assert_eq!(v["cleaned"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_network_check_reads_this_computers_link_and_the_reply_time() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/net/doctor?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(v["host"]["kind"].is_string(), "{v}");
    assert!(v["in_container"].is_boolean());
    // Nothing answers on the helper's port of this computer in a test: no reply time, no guess.
    assert!(v["reply_samples"].is_number());
    let (code, _) = req(a, "GET", "/api/net/doctor", b"").await;
    assert_eq!(code, 400);
    // The way there: this computer itself is no home address, so nothing is claimed.
    let (code, v) = req(a, "GET", "/api/net/way?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["vpn"], &v["same_network"]),
        (&json!(null), &json!(null))
    );
}

mod console_tools;

/// The start of a browser's form with none of it sent: a refusal that comes before the body is
/// read is not lost to a reset over unread bytes.
async fn post_form_start(a: SocketAddr, path: &str) -> (u16, serde_json::Value) {
    let form = "Content-Type: multipart/form-data; boundary=X\r\n";
    let (code, _, body) = raw_with(a, "POST", path, form, b"").await;
    (
        code,
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    )
}

/// One file, as a browser's form sends it.
async fn post_file(
    a: SocketAddr,
    path: &str,
    name: &str,
    content: &[u8],
) -> (u16, serde_json::Value) {
    let b = "XBOUNDARYX";
    let mut body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
    let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\nContent-Type: multipart/form-data; boundary={b}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(&body).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let code = String::from_utf8_lossy(&out[9..12]).parse().unwrap();
    (
        code,
        serde_json::from_slice(&out[split + 4..]).unwrap_or(serde_json::Value::Null),
    )
}

/// A file picked in a browser lands in the engine's upload folder, at its place in a folder sent
/// file by file; a path that climbs out and a made-up id are refused; DELETE removes it.
#[tokio::test]
async fn a_browser_upload_is_staged_for_the_engine() {
    let data = crate::test_tmp::temp_path(format!("ps4u-stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let mut st = state(None);
    st.data_dir = Some(data.clone());
    let a = start(st).await;

    let (code, v) = post_file(a, "/api/upload/stage", "../game.pkg", b"PKG").await;
    assert_eq!(code, 200, "{v}");
    let id = v["upload_id"].as_str().unwrap().to_string();
    let path = v["files"][0]["path"].as_str().unwrap();
    assert!(path.ends_with("game.pkg") && path.starts_with(data.join("uploads").to_str().unwrap()));
    assert_eq!(std::fs::read(path).unwrap(), b"PKG");

    let (code, v) = post_file(
        a,
        &format!("/api/upload/stage?upload_id={id}&relpath=Game/sce_sys/param.sfo"),
        "param.sfo",
        b"SFO",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["root"].as_str().unwrap().ends_with("Game"));
    assert!(data
        .join("uploads")
        .join(&id)
        .join("Game/sce_sys/param.sfo")
        .is_file());

    for (query, code, reason) in [
        (format!("upload_id={id}&relpath=../../x"), 400, "bad_name"),
        ("upload_id=nothere".to_string(), 400, "bad_request"),
        (format!("upload_id={}", "0".repeat(32)), 404, "not_found"),
    ] {
        let (got, v) = post_form_start(a, &format!("/api/upload/stage?{query}")).await;
        assert_eq!((got, &v["reason"]), (code, &json!(reason)), "{query}");
    }

    let (code, _) = req(a, "DELETE", &format!("/api/upload/stage/{id}"), b"").await;
    assert_eq!(code, 200);
    assert!(!data.join("uploads").join(&id).exists());
    let _ = std::fs::remove_dir_all(&data);
}

/// What a browser names never leaves its upload: links in there are not followed, nothing is
/// written over, and removing one upload leaves the others. Too little room for everything is said
/// with the first file.
#[tokio::test]
async fn a_browser_upload_stays_in_its_folder() {
    let data = crate::test_tmp::temp_path(format!("ps4u-stage-in-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let outside = data.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep"), b"KEEP").unwrap();
    let mut st = state(None);
    st.data_dir = Some(data.clone());
    let a = start(st).await;
    let uploads = data.join("uploads");
    let count = || std::fs::read_dir(&uploads).unwrap().count();

    let (code, v) = post_file(
        a,
        "/api/upload/stage?relpath=Game/a.bin&total_bytes=3",
        "a",
        b"ONE",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["upload_id"].as_str().unwrap().to_string();
    let dir = uploads.join(&id);
    let (code, v) = post_file(a, "/api/upload/stage", "other.pkg", b"PKG").await;
    assert_eq!(code, 200, "{v}");
    let other = std::path::PathBuf::from(v["files"][0]["path"].as_str().unwrap());

    // More than there is room for, all in all: said before a file is sent, with the figures.
    let huge = format!("/api/upload/stage?total_bytes={}", u64::MAX);
    let (code, _, body) = raw(a, "POST", &huge, b"").await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((code, &v["reason"]), (507, &json!("no_space")), "{v}");
    assert_eq!(v["need"].as_u64(), Some(u64::MAX));
    assert!(v["free"].is_u64(), "{v}");
    assert_eq!(count(), 2, "the refused upload left a folder");
    // What fits starts the upload its files are added to; nothing at all starts none.
    let (code, _, body) = raw(a, "POST", "/api/upload/stage?total_bytes=5", b"").await;
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((code, &v["files"]), (200, &json!([])), "{v}");
    let begun = v["upload_id"].as_str().unwrap();
    let to = format!("/api/upload/stage?upload_id={begun}");
    let (code, v) = post_file(a, &to, "loose.bin", b"12345").await;
    assert_eq!(code, 200, "{v}");
    assert!(uploads.join(begun).join("loose.bin").is_file());
    assert_eq!(raw(a, "POST", "/api/upload/stage", b"").await.0, 400);
    assert_eq!(count(), 3);

    // The same place twice, and a file where a folder would be.
    for rel in ["Game/a.bin", "Game/a.bin/b"] {
        let to = format!("/api/upload/stage?upload_id={id}&relpath={rel}");
        let (code, v) = post_file(a, &to, "x", b"TWO").await;
        assert_eq!(
            (code, &v["reason"]),
            (409, &json!("name_clash")),
            "{rel}: {v}"
        );
    }
    assert_eq!(std::fs::read(dir.join("Game/a.bin")).unwrap(), b"ONE");

    for rel in [
        "%2E%2E/x",
        "..%5C..%5Cx",
        "Game/..%20/x",
        "C:%5Cx",
        "Game/%2E%2E/%2E%2E/%2E%2E/outside/keep",
    ] {
        let to = format!("/api/upload/stage?upload_id={id}&relpath={rel}");
        let (code, v) = post_form_start(a, &to).await;
        assert_eq!((code, &v["reason"]), (400, &json!("bad_name")), "{rel}");
    }
    // An absolute path is a place inside the upload.
    let keep = outside.join("keep");
    let to = format!(
        "/api/upload/stage?upload_id={id}&relpath={}",
        keep.display()
    );
    let (code, v) = post_file(a, &to, "keep", b"MINE").await;
    assert_eq!(code, 200, "{v}");
    assert!(std::path::Path::new(v["files"][0]["path"].as_str().unwrap()).starts_with(&dir));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside, dir.join("way")).unwrap();
        symlink(outside.join("new"), dir.join("Game/new")).unwrap();
        for rel in ["way/keep", "way/deep/x", "Game/new"] {
            let to = format!("/api/upload/stage?upload_id={id}&relpath={rel}");
            let (code, v) = post_file(a, &to, "x", b"OUT").await;
            assert_eq!(code, 409, "{rel}: {v}");
        }
        // An upload that is a link itself is none; removing it takes the link only.
        let linked = "0".repeat(32);
        symlink(&outside, uploads.join(&linked)).unwrap();
        let to = format!("/api/upload/stage?upload_id={linked}");
        assert_eq!(post_form_start(a, &to).await.0, 404);
        let _ = req(a, "DELETE", &format!("/api/upload/stage/{linked}"), b"").await;
    }

    for bad in ["..", "%2E%2E%2Foutside", &id[..31], "outside"] {
        let (code, _) = req(a, "DELETE", &format!("/api/upload/stage/{bad}"), b"").await;
        assert_ne!(code, 200, "{bad}");
    }
    let (code, _) = req(a, "DELETE", &format!("/api/upload/stage/{id}"), b"").await;
    assert_eq!(code, 200);
    assert!(!dir.exists());
    assert_eq!(std::fs::read(&other).unwrap(), b"PKG");
    assert_eq!(std::fs::read(&keep).unwrap(), b"KEEP");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);

    // An upload that is gone is not started again by a late file.
    let to = format!("/api/upload/stage?upload_id={id}&relpath=Game/late");
    assert_eq!(post_form_start(a, &to).await.0, 404);
    assert!(!dir.exists());
    let _ = std::fs::remove_dir_all(&data);
}

/// A change through the API lands in the audit log with its PS4 and who asked; a read does not.
#[tokio::test]
async fn changes_are_kept_in_the_audit_log() {
    let a = start(state(None)).await;
    let _ = req(
        a,
        "POST",
        "/api/ps4/fs/mkdir",
        br#"{"addr":"192.0.2.77","path":"/data/audit-test"}"#,
    )
    .await;
    let _ = req(a, "GET", "/api/ps4/fs/list?addr=192.0.2.77&path=/data", b"").await;
    let (code, v) = req(a, "GET", "/api/audit?limit=2000", b"").await;
    assert_eq!(code, 200);
    let mine: Vec<&serde_json::Value> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["addr"] == "192.0.2.77")
        .collect();
    assert_eq!(mine.len(), 1, "{v}");
    assert_eq!(mine[0]["path"], "/api/ps4/fs/mkdir");
    assert_eq!(mine[0]["method"], "POST");
    assert_eq!(mine[0]["via"], "app");
}

/// The owner's switches are mounted beside the API (an agent's tools cannot reach them): a change
/// of one is in the audit log all the same. Reading one is not.
#[tokio::test]
async fn the_owners_switches_are_kept_in_the_audit_log_too() {
    let a = start(state(None)).await;
    let switches = [
        (
            "/api/settings/experimental",
            &br#"{"launch_games":false}"#[..],
        ),
        ("/api/mcp/access", &br#"{"read_only":false}"#[..]),
        ("/api/settings/minion", &br#"{"enabled":false}"#[..]),
    ];
    let seen = |v: &serde_json::Value, path: &str| {
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["path"] == path && e["method"] == "PUT")
            .count()
    };
    let (_, before) = req(a, "GET", "/api/audit?limit=2000", b"").await;
    for (path, body) in switches {
        let (code, v) = req(a, "PUT", path, body).await;
        assert_eq!(code, 200, "{path}: {v}");
        let (code, _) = req(a, "GET", path, b"").await;
        assert_eq!(code, 200, "{path}");
    }
    let (_, after) = req(a, "GET", "/api/audit?limit=2000", b"").await;
    for (path, _) in switches {
        assert_eq!(seen(&after, path), seen(&before, path) + 1, "{path}");
        let last = after["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["path"] == path)
            .unwrap();
        assert_eq!(
            (&last["status"], &last["via"]),
            (&200.into(), &"app".into())
        );
    }
}

/// While friends play through Play Together, the routes that would end their play on a PS4
/// (stopping Remote Play, closing the room) ask first, through the real router; a confirm lets
/// them through, another console and an empty room are never asked.
#[tokio::test(flavor = "multi_thread")]
async fn stop_and_close_ask_while_friends_play() {
    let a = start(state(None)).await;
    let c = "192.0.2.61";
    // Nobody in: no question (nothing runs, so nothing stopped).
    let (code, v) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"192.0.2.61"}"#).await;
    assert_eq!((code, &v["stopped"]), (200, &false.into()), "{v}");
    crate::join::test_party_with_guest(c, "Mia");
    let (code, v) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"192.0.2.61"}"#).await;
    assert_eq!(code, 409, "{v}");
    assert_eq!(v["error"], "friends_playing");
    assert_eq!(v["friends"], serde_json::json!(["Mia"]));
    assert_eq!(v["console"], c);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/stop",
        br#"{"addr":"192.0.2.61","confirm_friends":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    // Another console: nobody there.
    let (code, _) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"192.0.2.62"}"#).await;
    assert_eq!(code, 200);
    // So does what ends the game or the helper, and goes on once confirmed (then there is no
    // helper to ask here).
    for (path, body) in [
        ("/api/ps4/power", r#"{"addr":"192.0.2.61","action":"rest"}"#),
        (
            "/api/ps4/apps/launch",
            r#"{"addr":"192.0.2.61","title_id":"CUSA00001"}"#,
        ),
        ("/api/ps4/apps/stop", r#"{"addr":"192.0.2.61"}"#),
        ("/api/ps4/shutdown?addr=192.0.2.61", ""),
        ("/api/payload/send?host=192.0.2.61", ""),
    ] {
        let (code, v) = req(a, "POST", path, body.as_bytes()).await;
        assert_eq!(
            (code, &v["error"]),
            (409, &"friends_playing".into()),
            "{path} {v}"
        );
    }
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/apps/stop?confirm_friends=1",
        br#"{"addr":"192.0.2.61"}"#,
    )
    .await;
    assert_ne!(v["error"], "friends_playing", "{v}");
    let (_, v) = req(a, "POST", "/api/ps4/apps/stop", br#"{"addr":"192.0.2.62"}"#).await;
    assert_ne!(v["error"], "friends_playing", "{v}");
    // Closing the room asks too, and closes once confirmed (by body or query).
    let (code, v) = req(a, "POST", "/api/join/close", br#"{"addr":"192.0.2.61"}"#).await;
    assert_eq!((code, &v["error"]), (409, &"friends_playing".into()), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/join/close?confirm_friends=1",
        br#"{"addr":"192.0.2.61"}"#,
    )
    .await;
    assert_eq!((code, &v["open"]), (200, &false.into()), "{v}");
    // Closed: nobody in, no question.
    let (code, v) = req(a, "POST", "/api/ps4/rp/stop", br#"{"addr":"192.0.2.61"}"#).await;
    assert_eq!(code, 200, "{v}");
    crate::join::test_close_party(c);
}

/// A helper on a PS4 that is going into rest mode takes on nothing new, and the app says so instead of
/// "busy".
#[tokio::test]
async fn a_ps4_going_into_rest_mode_is_told_apart_from_a_busy_one() {
    for (cause, reason) in [("falling_asleep", "falling_asleep"), ("klog_busy", "busy")] {
        let r = crate::ava1_err(&ava1::Ava1Error::Refused {
            code: ps4upload_ava1::gen::ERR_BUSY,
            message: cause.into(),
        });
        assert_eq!(r.status(), axum::http::StatusCode::CONFLICT);
        let b = axum::body::to_bytes(r.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(v["reason"], reason, "{v}");
    }
}
