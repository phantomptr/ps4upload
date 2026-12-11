//! The helper as the engine that sent it sees it: trusted through the stamped key and launch
//! token (no pairing), `node.info`, `node.status`, `node.shutdown`, log levels, unknown methods.
#![cfg(unix)]

use ps4upload_ava1::gen;
use ps4upload_ctest::{ffi, helper, text, Trust, CONSOLE};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn the_launching_engine_is_trusted_without_a_code() {
    let h = helper(Trust::Launcher);
    let notes = ps4upload_ctest::notification_count();
    let c = h.client();
    let st = c.node_status(CONSOLE).await.expect("node.status");
    assert_eq!(
        st.version,
        std::fs::read_to_string("../../../VERSION")
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|_| st.version.clone())
    );
    // No pairing code went to the TV for it.
    assert_eq!(
        ps4upload_ctest::notification_count(),
        notes,
        "{}",
        ps4upload_ctest::last_notification()
    );
    // The launcher's key is in the helper's peers file.
    let peers = std::fs::read(h.helper_root().join("ava/peers")).expect("peers file");
    assert!(!peers.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn node_status_reports_the_ps4() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_set_neo(1) };
    let st = c.node_status(CONSOLE).await.unwrap();
    assert_eq!(st.ps5_kernel, "9.00", "the firmware rides in ps5_kernel");
    assert_eq!(st.instance_id, 0x1234abcd5678ef00);
    assert_eq!(st.started_at_unix, 1765000000);
    assert_eq!(st.startup_reason, 1);
    assert_eq!(st.ucred_elevated, 1);
    assert_eq!(st.max_transfer_streams, 4);
    let caps: serde_json::Value = serde_json::from_str(st.caps.as_deref().expect("caps")).unwrap();
    assert_eq!(caps["platform"], "ps4");
    assert_eq!(caps["fw"], "9.00");
    assert_eq!(caps["data"], 1, "the data layer is up");
    assert_eq!(caps["model"], "pro");
    unsafe { ffi::ctest_set_neo(0) };
    let st = c.node_status(CONSOLE).await.unwrap();
    let caps: serde_json::Value = serde_json::from_str(st.caps.as_deref().unwrap()).unwrap();
    assert_eq!(caps["model"], "ps4");
    unsafe { ffi::ctest_set_neo(1) };
}

#[tokio::test(flavor = "multi_thread")]
async fn command_count_grows_with_each_call() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let a = c.node_status(CONSOLE).await.unwrap().command_count;
    let b = c.node_status(CONSOLE).await.unwrap().command_count;
    assert!(b > a, "{a} then {b}");
}

#[tokio::test(flavor = "multi_thread")]
async fn node_info_names_the_platform() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let r = c
        .call(
            CONSOLE,
            ava1::gen::METHOD_NODE_INFO,
            &[],
            std::time::Duration::from_secs(10),
        )
        .await
        .expect("node.info");
    let ni = <ava1::gen::NodeInfo as ava1::wire::Message>::decode(&r).expect("NodeInfo");
    assert_eq!(ni.platform, "ps4");
    assert_eq!(ni.name, "PS4");
    assert_eq!(ni.firmware.as_deref(), Some("9.00"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_method_is_refused_as_unsupported() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    // The shell is served now: a body without a command is a bad request, not an unknown method.
    let r = text(&c, gen::METHOD_SHELL_EXEC, json!({}))
        .await
        .expect("shell.exec answers");
    assert_eq!(r["err"], "bad_request", "{r}");
    for m in [
        gen::METHOD_SHOTS_LIST,
        gen::METHOD_HW_FPS,
        gen::METHOD_SAVES_LIST,
        4000u16,
    ] {
        let e = c
            .call(CONSOLE, m, b"{}", std::time::Duration::from_secs(10))
            .await
            .expect_err("unsupported");
        match e {
            ava1::Ava1Error::Refused { code, message } => {
                assert_eq!(code, ava1::gen::ERR_UNKNOWN_METHOD, "method {m}");
                assert_eq!(message, "unsupported", "method {m}");
            }
            other => panic!("method {m}: {other}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn log_level_reads_sets_and_refuses_a_bad_body() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let now: serde_json::Value =
        serde_json::from_slice(&c.log_level(CONSOLE, b"").await.unwrap()).unwrap();
    assert_eq!(now["ok"], true);
    let set: serde_json::Value = serde_json::from_slice(
        &c.log_level(
            CONSOLE,
            br#"{"level":5,"cats":{"transfer":5},"until_s":60}"#,
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(set["ok"], true);
    assert_eq!(set["level"], 5);
    let bad: serde_json::Value =
        serde_json::from_slice(&c.log_level(CONSOLE, b"{not json").await.unwrap()).unwrap();
    assert_eq!(bad, json!({"ok": false, "err": "bad_request"}));
    // An oversized body is refused before it is read.
    let big = vec![b' '; 4096];
    assert!(c.log_level(CONSOLE, &big).await.is_err());
    // Back to the default for the other tests.
    let _ = c.log_level(CONSOLE, br#"{"level":3,"until_s":0}"#).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn time_get_answers_this_computers_clock() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let t = text(&c, gen::METHOD_TIME_GET, serde_json::Value::Null)
        .await
        .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert_eq!(t["ok"], true);
    assert!((t["unix"].as_i64().unwrap() - now).abs() < 5, "{t}");
}

#[tokio::test(flavor = "multi_thread")]
async fn node_shutdown_asks_the_helper_to_stop_after_replying() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let before = unsafe { ffi::ctest_stop_requests() };
    c.node_shutdown(CONSOLE).await.expect("node.shutdown");
    assert!(
        ps4upload_ctest::eventually(5, || unsafe { ffi::ctest_stop_requests() } > before).await,
        "request_stop was not called"
    );
    // The fake request_stop leaves the server up: it still answers.
    assert!(h.client().node_status(CONSOLE).await.is_ok());
}
