//! The gate every payload send goes through, and the raw helper call.

use super::*;

const HELPER: &[u8] = b"\x7FELF...PS4UPLOAD_HELPER_VERSION=0.1.0;";

async fn status_and_json(r: Response) -> (u16, serde_json::Value) {
    let code = r.status().as_u16();
    let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (code, serde_json::from_slice(&b).unwrap_or_default())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_helper_waits_out_its_cooldown_unless_forced() {
    let st = state(None);
    let ps4 = "10.99.0.1";
    assert!(crate::helper_send::check_with(&st, ps4, HELPER, false, true).is_ok());
    crate::helper_send::after_send(&st, ps4, true);
    let (code, v) = status_and_json(
        *crate::helper_send::check_with(&st, ps4, HELPER, false, true).unwrap_err(),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (429, Some("cooldown")), "{v}");
    assert!(v["retry_after_s"].as_u64().unwrap() > 0);
    // Forced, or another payload: no wait.
    assert!(crate::helper_send::check_with(&st, ps4, HELPER, true, true).is_ok());
    assert!(crate::helper_send::check_with(&st, ps4, b"\x7FELF other", false, true).is_ok());
    // A helper that never came up there is no reason to wait.
    assert!(crate::helper_send::check_with(&st, ps4, HELPER, false, false).is_ok());
    // Another PS4 has its own.
    assert!(crate::helper_send::check_with(&st, "10.99.0.2", HELPER, false, true).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_helper_is_not_replaced_under_an_install() {
    let st = state(None);
    let ps4 = "10.99.0.3";
    let _run = crate::install_runs::RunHandle::begin(&st, ps4, "console", "/data/pkg/a.pkg");
    let (code, v) = status_and_json(
        *crate::helper_send::check_with(&st, ps4, HELPER, false, true).unwrap_err(),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("console_busy")),
        "{v}"
    );
    assert_eq!(v["running"], json!(["install"]));
    // The PS4 restarted under it: there is no helper to cut off.
    assert!(crate::helper_send::check_with(&st, ps4, HELPER, false, false).is_ok());
    assert!(crate::helper_send::check_with(&st, ps4, HELPER, true, true).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raw_call_reaches_the_helper_by_name_or_number() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/mgmt/call",
        &body(json!({"addr": "127.0.0.1", "method": "pkg.install", "body": {"op": "status", "task": "7"}})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["method"], 400);
    assert_eq!(v["name"], "pkg.install");
    assert_eq!(v["json"]["transferred"], 10, "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/mgmt/call",
        &body(json!({"addr": "127.0.0.1", "method": 4})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(!v["b64"].as_str().unwrap().is_empty(), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/mgmt/call",
        &body(json!({"addr": "127.0.0.1", "method": "no.such"})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
}
