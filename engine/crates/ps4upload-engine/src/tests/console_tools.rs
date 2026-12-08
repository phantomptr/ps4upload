//! Processes, ports, messages, file tools, registry, logs and the clock, against the stand-in
//! helper.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn processes_are_listed_and_only_unprotected_ones_stopped() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/process/list?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let procs = v["procs"].as_array().unwrap();
    assert_eq!(procs.len(), 4, "{v}");
    assert_eq!(procs[1]["protected"], "system_core");

    // The home screen: the helper refuses, the engine says so.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":50,"name":"SceShellUI"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("protected")),
        "{v}"
    );
    // A pid that now names another process: nothing is stopped.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80,"name":"other.elf"}"#,
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("changed")), "{v}");
    // pid 0 and 1 never reach the helper.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":1}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80,"name":"eboot.bin"}"#,
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    let (_, v) = req(a, "GET", "/api/ps4/process/list?addr=127.0.0.1", b"").await;
    assert_eq!(v["procs"].as_array().unwrap().len(), 3, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ports_are_gathered_over_the_helpers_pages() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/net/ports?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let ports: Vec<u64> = v["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["port"].as_u64().unwrap())
        .collect();
    assert_eq!(ports, [21, 2121, 9130, 9131]);
    assert_eq!(v["complete"], true);
}
