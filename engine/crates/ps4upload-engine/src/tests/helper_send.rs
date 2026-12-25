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

/// The helper is every device's: what others do with it, and that it is newer than ours, stop a
/// send that nobody confirmed.
#[tokio::test(flavor = "multi_thread")]
async fn another_devices_work_or_a_newer_helper_stops_a_send() {
    use crate::helper_send::{check_replacing, Pass, Replaced};
    let st = state(None);
    let ps4 = "10.99.0.4";
    let there = |version: &str, others: serde_json::Value| Replaced {
        version: Some(version.to_string()),
        others: others.as_array().cloned().unwrap_or_default(),
        ..Default::default()
    };
    let busy = json!([{"id": "bb", "name": "Desk", "kind": "desktop",
                       "items": [{"kind": "Upload", "title": "A"}]}]);
    let (code, v) = status_and_json(
        *check_replacing(
            &st,
            ps4,
            HELPER,
            Pass::No,
            true,
            &there("0.1.0", busy.clone()),
        )
        .unwrap_err(),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("console_busy")));
    assert_eq!((&v["others"], &v["running"]), (&busy, &json!([])));
    assert_eq!(v["downgrade"], json!(null));
    assert!(v["error"].as_str().unwrap().contains("Desk"), "{v}");
    let (code, v) = status_and_json(
        *check_replacing(
            &st,
            ps4,
            HELPER,
            Pass::No,
            true,
            &there("0.10.0", json!([])),
        )
        .unwrap_err(),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("helper_newer")));
    assert_eq!(
        v["downgrade"],
        json!({"running": "0.10.0", "ours": "0.1.0"})
    );
    // The same or an older one, one that says nothing readable, or a confirmed send.
    for v in ["0.1.0", "0.0.9", "dev", ""] {
        assert!(check_replacing(&st, ps4, HELPER, Pass::No, true, &there(v, json!([]))).is_ok());
    }
    assert!(check_replacing(
        &st,
        ps4,
        HELPER,
        Pass::Force,
        true,
        &there("9.0.0", busy.clone())
    )
    .is_ok());
    // A person's yes passes these, never the cooldown.
    let yes = |v: &Replaced| check_replacing(&st, ps4, HELPER, Pass::Confirmed, true, v);
    assert!(yes(&there("9.0.0", busy.clone())).is_ok());
    crate::helper_send::after_send_for_test(ps4);
    let (code, _) = status_and_json(*yes(&there("9.0.0", busy)).unwrap_err()).await;
    assert_eq!(code, 429);
}

/// What the helper says it does itself stops a send too; uploads there are not counted twice, and
/// a helper that does not say changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn work_the_helper_says_it_does_stops_a_send() {
    use crate::helper_send::{check_replacing, Pass, Replaced};
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.lifecycle = Arc::new(ps4upload_core::payload::Lifecycle {
        helper_port: node.port(),
        ..Default::default()
    });
    let a = start(st.clone()).await;
    let status = || req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"");
    let check = || req(a, "GET", "/api/ps4/helper/check?addr=127.0.0.1", b"");
    let (_, v) = status().await;
    assert_eq!((&v["ok"], v.get("busy")), (&json!(true), None), "{v}");
    let (_, v) = check().await;
    assert!(
        !v["running"].as_array().unwrap().contains(&json!("saves")),
        "{v}"
    );
    let busy = json!({"uploads": 2, "install": 0, "extract": 1, "saves": 1});
    node.set_busy(busy.clone());
    let (_, v) = status().await;
    assert_eq!(v["busy"], busy, "{v}");
    let (_, v) = check().await;
    let running = v["running"].as_array().unwrap();
    assert!(
        running.contains(&json!("extract")) && running.contains(&json!("saves")),
        "{v}"
    );
    // A copy, a delete or a restore is no part of `busy`: the job list says it.
    node.set_busy(json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0}));
    let (_, v) = check().await;
    assert_eq!(v["running"], json!([]), "{v}");
    let id = node.start_job();
    let (_, v) = check().await;
    assert_eq!(v["running"], json!(["files"]), "{v}");
    node.end_job(id);
    let (_, v) = check().await;
    assert_eq!(v["running"], json!([]), "{v}");
    let there = Replaced {
        busy: vec!["extract"],
        ..Default::default()
    };
    let r = check_replacing(&st, "10.99.0.9", HELPER, Pass::No, true, &there).unwrap_err();
    let (code, v) = status_and_json(*r).await;
    assert_eq!((code, &v["running"]), (409, &json!(["extract"])), "{v}");
    let yes = check_replacing(&st, "10.99.0.9", HELPER, Pass::Confirmed, true, &there);
    assert!(yes.is_ok());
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
