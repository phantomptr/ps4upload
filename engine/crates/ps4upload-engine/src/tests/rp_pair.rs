//! Pairing with a number the PS4 makes, against the stand-in helper: only where it says it can.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_number_is_made_only_where_the_helper_can() {
    let node = TestNode::start().await;
    let dir = TempDir::new("rp-pair");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let pair = |more: serde_json::Value| async move {
        let mut b = json!({ "addr": "127.0.0.1" });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        req(a, "POST", "/api/ps4/rp/pair", &body(b)).await
    };

    // A helper that cannot (an older one, or a try there crashed): the number is typed.
    let (_, v) = req(a, "GET", "/api/ps4/rp/status?addr=127.0.0.1", b"").await;
    assert_eq!(v["auto_pair"], false, "{v}");
    let (code, v) = pair(json!({})).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (501, Some("unsupported")),
        "{v}"
    );
    assert!(node.rp_calls().iter().all(|c| c["experimental"] != true));

    // A test that stops before any number.
    let (code, v) = pair(json!({ "experimental": true, "stop_after": "init" })).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    assert_eq!(v["steps"][0]["call"], "init");
    assert!(v.get("pin").is_none() && v.get("account_id").is_none());
    let last = node.rp_calls().pop().unwrap();
    assert_eq!(last, json!({ "cancel": { "done": false } }));

    // A try that went wrong says how, and where.
    let (code, v) = pair(json!({ "experimental": true })).await;
    assert_eq!((code, v["err"].as_str()), (409, Some("hung")), "{v}");
    assert!(v["steps"][0]["rc"].is_null());
    let asked = node.rp_calls().pop().unwrap();
    assert_eq!(asked, json!({ "experimental": true, "again": false }));

    // One that can: said in the status, and tried as the app asks (this one hangs).
    node.set_rp_auto_pair(true);
    let (_, v) = req(a, "GET", "/api/ps4/rp/status?addr=127.0.0.1", b"").await;
    assert_eq!(v["auto_pair"], true, "{v}");
    let (code, v) = pair(json!({})).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("pairing_failed")),
        "{v}"
    );
    // It crashed or hung: what the helper can is asked anew, not taken as it was.
    node.set_rp_auto_pair(false);
    let (_, v) = req(a, "GET", "/api/ps4/rp/status?addr=127.0.0.1", b"").await;
    assert_eq!(v["auto_pair"], false, "{v}");
}

/// A PS4 below 7.00 is paired by online ID: read from its users, and said when there is none.
#[tokio::test(flavor = "multi_thread")]
async fn the_online_id_is_the_one_of_the_account_that_pairs() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    let account = crate::rp_users::account_b64("1111111111111111").unwrap();
    let id = || crate::rp_users::online_id_of_account(&st, "127.0.0.1", &account);
    assert_eq!(id().await, None, "not signed in yet");
    node.set_online_id("Player_1");
    assert_eq!(id().await.as_deref(), Some("Player_1"));
    let other = crate::rp_users::online_id_of_account(&st, "127.0.0.1", "AAAAAAAAAEI=").await;
    assert_eq!(other, None, "another account's is never used");

    let e = anyhow::Error::new(ps4upload_rp::NeedsOnlineId);
    assert_eq!(crate::rp::regist_reason(&e), "no_online_id");
    assert_eq!(crate::rp::regist_error(&e).status(), 409);
}
