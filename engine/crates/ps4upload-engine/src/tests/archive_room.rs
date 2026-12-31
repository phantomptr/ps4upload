//! Whether an archive fits on the PS4: asked before a new one, and only of what is left of one that
//! goes on.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_archive_needs_room_only_for_what_is_left() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    let big = data(16 << 20);
    std::fs::create_dir_all(node.scratch().join("pc")).unwrap();
    let zip = node.scratch().join("pc/Game.zip");
    write_zip(&zip, &[("big.bin", &big)]);
    let send = async |dest: &str, job: Option<&str>| {
        let ask = json!({"addr": "127.0.0.1", "archive": zip, "dest": dest, "job_id": job});
        req(a, "POST", "/api/transfers/archive", &body(ask)).await
    };
    let (code, v) = send("/data/one", None).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["bytes_done"].as_u64().unwrap() >= 5 << 20).await;
    req(a, "POST", &format!("/api/transfers/{id}/pause"), b"").await;
    let t = wait_for(a, &id, |t| t["state"] == "paused").await;
    let job = t["job_id"].as_str().unwrap();

    // Free now: less than the whole archive, and more than what is left of it.
    node.set_usable(12 << 20);
    let (code, v) = send("/data/two", None).await;
    assert_eq!((code, v["reason"].as_str()), (507, Some("no_room")), "{v}");
    // One of the queue has a job's id from the start. Nothing of it is there, so it does not fit,
    // and nothing is sent.
    let fresh = "00112233445566778899aabbccddeeff";
    let (code, v) = send("/data/two", Some(fresh)).await;
    assert_eq!(code, 200, "{v}");
    let t = wait_for(a, v["id"].as_str().unwrap(), |t| t["state"] == "failed").await;
    assert_eq!(
        (&t["reason"], &t["bytes_sent"]),
        (&json!("no_room"), &json!(0)),
        "{t}"
    );

    let (code, v) = send("/data/one", Some(job)).await;
    assert_eq!(code, 200, "{v}");
    let t = wait_for(a, v["id"].as_str().unwrap(), |t| {
        t["state"] == "done" || t["state"] == "failed"
    })
    .await;
    assert_eq!(t["state"], "done", "{t}");
    assert_eq!(node.file("/data/one/big.bin"), Some(big));
}
