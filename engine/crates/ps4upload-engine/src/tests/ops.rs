//! `Prefer: respond-async` (`/api/ops`) and the one list of jobs (`/api/jobs`).

use super::*;

/// A POST with `Prefer: respond-async`: status, lower-cased head, JSON body.
async fn post_async(a: SocketAddr, path: &str, body: &[u8]) -> (u16, String, serde_json::Value) {
    let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\nPrefer: wait=5, respond-async\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut out = Vec::new();
    // An answer sent without the body being read may end in a reset, after all of it came.
    if let Err(e) = s.read_to_end(&mut out).await {
        assert!(!out.is_empty(), "{e}");
    }
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_lowercase();
    let code = head[9..12].parse().unwrap();
    let body = serde_json::from_slice(&out[split + 4..]).unwrap_or(serde_json::Value::Null);
    (code, head, body)
}

async fn wait_done(a: SocketAddr, id: &str) -> serde_json::Value {
    for _ in 0..400 {
        let (code, v) = req(a, "GET", &format!("/api/ops/{id}"), b"").await;
        assert_eq!(code, 200, "{v}");
        if v["status"] == "done" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("operation {id} never ended");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_post_runs_in_the_background_and_its_answer_is_kept() {
    let a = start(state(None)).await;
    // No PS4 named: the route's own 400 becomes the operation's answer.
    let (code, head, v) = post_async(a, "/api/ps4/fs/mkdir", b"{\"path\":\"/data/x\"}").await;
    assert_eq!(code, 202, "{v}");
    assert!(head.contains("preference-applied: respond-async"), "{head}");
    let id = v["op_id"].as_str().unwrap().to_string();
    assert!(head.contains(&format!("location: /api/ops/{id}")), "{head}");
    let done = wait_done(a, &id).await;
    assert_eq!(done["http_status"], 400, "{done}");
    assert_eq!(done["body"]["reason"], "bad_request", "{done}");
    assert_eq!(done["path"], "/api/ps4/fs/mkdir");
    // It is in the list and in GET /api/jobs.
    let (_, list) = req(a, "GET", "/api/ops", b"").await;
    assert!(list["ops"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["id"] == id.as_str()));
    let (_, jobs) = req(a, "GET", "/api/jobs", b"").await;
    assert!(
        jobs["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["id"] == id.as_str() && j["source"] == "op"),
        "{jobs}"
    );
    // A cancel after the end changes nothing.
    let (code, v) = req(a, "POST", &format!("/api/ops/{id}/cancel"), b"").await;
    assert_eq!((code, v["cancelled"].as_bool()), (200, Some(false)), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_header_or_on_a_get_nothing_changes() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "POST", "/api/ps4/fs/mkdir", b"{\"path\":\"/data/x\"}").await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
    let (code, v) = req(a, "GET", "/api/ops/op-nope", b"").await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    // An unknown route answers 404 itself instead of starting an operation.
    let (code, _, _) = post_async(a, "/api/nope", b"{}").await;
    assert_eq!(code, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_lists_transfers_and_since_seq_leaves_out_what_did_not_change() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    let file = node.local_file("pc/jobs.bin", &data(10_000));
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": "127.0.0.1", "src": file, "dest": "/data/jobs"})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["state"] == "done").await;
    crate::events::watch_once(&st, &mut crate::events::Seen::default());
    let (code, v) = req(a, "GET", "/api/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let row = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == format!("transfer:{id}"))
        .cloned()
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(row["state"], "done");
    assert_eq!(row["source"], "transfer");
    assert!(row["seq"].as_u64().unwrap() > 0);
    let last = v["last_seq"].as_u64().unwrap();
    let (_, v) = req(a, "GET", &format!("/api/jobs?since_seq={last}"), b"").await;
    assert!(
        !v["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["id"] == format!("transfer:{id}")),
        "{v}"
    );
}

/// A route that takes no body answers only once the body is in: else the connection is closed with
/// it still waiting, and the end of a long answer is lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_body_no_route_reads_is_taken_in_before_the_answer() {
    let a = start(state(None)).await;
    let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
    let head = format!("POST /api/nope HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let early =
        tokio::time::timeout(std::time::Duration::from_millis(400), s.read_buf(&mut buf)).await;
    assert!(early.is_err(), "answered before the body was there");
    s.write_all(b"{}").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(20), s.read_to_end(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&buf);
    assert!(text.starts_with("HTTP/1.1 404"), "{text}");
}
