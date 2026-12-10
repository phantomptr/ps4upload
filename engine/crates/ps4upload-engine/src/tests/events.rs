//! The event feed (`GET /api/events`) and the event journal (`GET /api/event-journal`).

use super::*;

/// Reads an endless response (SSE) until `want` is in it, or 10 s pass. Returns what was read.
async fn read_until(addr: SocketAddr, path: &str, headers: &str, want: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\n{headers}\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let mut got = Vec::new();
    let mut buf = [0u8; 8192];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !String::from_utf8_lossy(&got).contains(want) {
        let n = match tokio::time::timeout_at(deadline, s.read(&mut buf)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => break,
        };
        got.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&got).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn last_event_id_replays_what_was_missed_with_its_number() {
    let a = start(state(None)).await;
    let code = format!("test_replay_{}", crate::logs::now_ms());
    let seq = crate::events::notify(
        "info",
        &code,
        Some("10.0.0.9"),
        "a notice for the replay test",
    );
    let text = read_until(
        a,
        "/api/events",
        &format!("Last-Event-ID: {}\r\n", seq - 1),
        &code,
    )
    .await;
    assert!(text.contains("content-type: text/event-stream"), "{text}");
    assert!(text.contains("event: notification"), "{text}");
    assert!(text.contains(&format!("id: {seq}")), "{text}");
    // The same through the query, for a client that cannot set headers.
    let text = read_until(
        a,
        &format!("/api/events?last_event_id={}", seq - 1),
        "",
        &code,
    )
    .await;
    assert!(text.contains(&code), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_last_event_id_gets_a_resync_first() {
    let a = start(state(None)).await;
    let future = crate::events::bus().last_seq() + 1_000_000;
    let text = read_until(
        a,
        "/api/events",
        &format!("Last-Event-ID: {future}\r\n"),
        "event: resync",
    )
    .await;
    assert!(text.contains("\"resync\":true"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_shows_on_the_feed_and_its_end_in_the_journal() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    let file = node.local_file("pc/feed.bin", &data(50_000));
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data/feed"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["state"] == "done").await;
    // The watcher runs on its own clock; one look here makes the test independent of it.
    crate::events::watch_once(&st, &mut crate::events::Seen::default());
    let key = format!("transfer:{id}");
    let seq = crate::events::bus().key_seq(&key);
    assert!(seq > 0, "no event for {key}");
    let sub = crate::events::bus().subscribe(Some(seq - 1));
    let ev = sub
        .backlog
        .iter()
        .find(|e| e.seq == seq)
        .expect("the event is in the ring");
    assert_eq!(ev.kind, "transfers");
    let v: serde_json::Value = serde_json::from_str(&ev.data).unwrap();
    assert_eq!(v["id"], id.as_str());
    assert_eq!(v["state"], "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_journal_route_answers_without_a_data_folder() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/event-journal?kinds=install&limit=5", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(v["lines"].is_array(), "{v}");
    assert!(v["last_seq"].as_u64().unwrap() > 0, "{v}");
}
