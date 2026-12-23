use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

use ps4upload_ava1::test_node::TestNode;

fn ddp(code: u16, kind: &str) -> DdpStatus {
    DdpStatus {
        code,
        host_id: "AABBCCDDEEFF".into(),
        host_name: "PS4-123".into(),
        host_type: kind.into(),
        system_version: "09008031".into(),
        ..DdpStatus::default()
    }
}

/// An engine whose helper is the stand-in, and whose discovery answers `d`.
async fn engine(d: Option<DdpStatus>) -> (TestNode, AppState, Arc<AtomicU32>) {
    let node = TestNode::start().await;
    // A helper that says what it does and who uses the PS4: nothing, nobody.
    node.with_devices(None);
    node.set_activity(serde_json::json!([]));
    node.set_busy(serde_json::json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0}));
    let mut st = crate::tests::state(Some(node.client.clone()));
    let asked = Arc::new(AtomicU32::new(0));
    let n = asked.clone();
    st.looks = Arc::new(Looks::asking(Arc::new(move |_| {
        n.fetch_add(1, Ordering::SeqCst);
        d.clone()
    })));
    st.lifecycle = Arc::new(ps4upload_core::payload::Lifecycle {
        helper_port: node.port(),
        ..Default::default()
    });
    (node, st, asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resting_ps4s_helper_is_never_asked() {
    let (node, st, _) = engine(Some(ddp(620, "PS4"))).await;
    // Refused once: still waiting to be refused afterwards, so nobody asked.
    node.refuse(gen::METHOD_HW_TEMPS, 1, gen::ERR_NOT_PAIRED);
    let l = st.looks.look(&st, "127.0.0.1").await;
    assert_eq!((l.power, l.hottest()), (Power::Rest, None));
    let r = node
        .client
        .call(
            "127.0.0.1",
            gen::METHOD_HW_TEMPS,
            b"{}",
            Duration::from_secs(5),
        )
        .await;
    assert!(r.is_err(), "the refusal was still there");
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_who_looks_shares_one_answer() {
    let (_node, st, asked) = engine(Some(ddp(200, "PS4"))).await;
    for _ in 0..5 {
        assert_eq!(st.looks.look(&st, "127.0.0.1").await.power, Power::On);
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_has_not_let_us_in_is_not_asked_again_and_again() {
    let (node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    node.refuse(gen::METHOD_HW_TEMPS, 1, gen::ERR_NOT_PAIRED);
    st.looks.look_now(&st, "127.0.0.1").await;
    assert!(lock(&st.looks.not_in).contains_key("127.0.0.1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_is_not_taken_for_off_when_the_helper_answers() {
    // Discovery's answer is lost (a container's network), and the helper is there.
    let (_node, st, _) = engine(None).await;
    let l = st.looks.look(&st, "127.0.0.1").await;
    assert_eq!((l.power, l.ddp), (Power::On, None));
    // A PS5 that has the address now is none of ours.
    let (_node, st, _) = engine(Some(ddp(200, "PS5"))).await;
    assert_eq!(st.looks.look(&st, "127.0.0.1").await, Look::default());
}

// ── rest mode, and what is in its way ───────────────────────────────────

const PS4: &str = "127.0.0.1";

async fn why_not(st: &AppState) -> String {
    in_use(st, PS4).await.unwrap().unwrap_or_default()
}

/// An API that notes what it was asked.
fn api() -> (axum::Router, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let n = asked.clone();
    let r = axum::Router::new().fallback(move |req: axum::extract::Request| {
        let n = n.clone();
        async move {
            let path = req.uri().path().to_string();
            let b = axum::body::to_bytes(req.into_body(), 4096).await.unwrap();
            lock(&n).push(format!("{path} {}", String::from_utf8_lossy(&b)));
            axum::Json(serde_json::json!({ "ok": true }))
        }
    });
    (r, asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ps4_nobody_uses_goes_to_rest_and_one_that_rests_is_left_alone() {
    let (_node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    let (router, asked) = api();
    assert_eq!(in_use(&st, PS4).await, Ok(None));
    rest(&st, &router, PS4).await.unwrap();
    assert_eq!(
        *lock(&asked),
        [r#"/api/ps4/power {"addr":"127.0.0.1","op":"rest"}"#]
    );
    // Awake already: no wake is sent.
    wake(&st, &router, PS4).await.unwrap();
    assert_eq!(lock(&asked).len(), 1);
    let (_node, st, _) = engine(Some(ddp(620, "PS4"))).await;
    rest(&st, &router, PS4).await.unwrap();
    assert_eq!(lock(&asked).len(), 1, "it rests already");
    wake(&st, &router, PS4).await.unwrap();
    assert!(lock(&asked)[1].starts_with("/api/ps4/power/wake-login"));
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_is_left_out_when_the_helper_does_not_say_who_uses_the_ps4() {
    let (node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    // An older helper.
    node.set_busy(serde_json::Value::Null);
    assert!(in_use(&st, PS4).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_waits_for_a_game_and_never_guesses() {
    let (node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    let (router, asked) = api();
    node.set_game(Some("CUSA00001"));
    assert!(why_not(&st).await.contains("game"));
    assert!(rest(&st, &router, PS4)
        .await
        .unwrap_err()
        .contains("left on"));
    node.set_game(None);
    // The PS4 does not say what runs.
    node.refuse(gen::METHOD_APP_LIFECYCLE, 1, gen::ERR_BUSY);
    assert!(rest(&st, &router, PS4).await.is_err());
    assert!(lock(&asked).is_empty(), "nothing was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_waits_for_remote_play_and_a_play_room() {
    let (_node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    let (tx, _pads) = std::sync::mpsc::channel();
    let shared = Arc::new(crate::rp_ws::Shared::new());
    let session = Arc::new(crate::rp::Session::new(
        st.rp.next_id(),
        PS4,
        ps4upload_rp::StreamConfig::preset(720, 30),
        shared,
        tx,
        None,
    ));
    assert!(st.rp.insert(session).is_ok());
    assert!(why_not(&st).await.contains("Remote Play"));
    let (_node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    crate::join::test_open_party(PS4);
    assert!(why_not(&st).await.contains("Play Room"));
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_waits_for_uploads_installs_and_save_copies() {
    let (node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    // An install, started by hand.
    let run = crate::install_runs::RunHandle::begin(&st, PS4, "stream", "/pc/a.pkg");
    assert!(why_not(&st).await.contains("install"));
    run.finish("installed");
    assert_eq!(why_not(&st).await, "");
    // An upload.
    let big = node.local_file("big.bin", &vec![7u8; 1 << 20]);
    let id = st
        .transfers
        .add(node.client.clone(), PS4.into(), big, "/data".into())
        .unwrap();
    assert!(why_not(&st).await.contains("upload"));
    while !matches!(
        st.transfers.get(&id).unwrap().state,
        crate::transfers::State::Done
    ) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The automatic save backup.
    let held = st.saves_auto.hold(&[PS4]);
    assert!(why_not(&st).await.contains("backup"));
    drop(held);
    // What the helper says it does itself, whoever asked.
    node.set_busy(serde_json::json!({ "saves": 1 }));
    assert!(why_not(&st).await.contains("saves"));
    node.set_busy(serde_json::json!({}));
    // Another device: only looking is no reason, its work is.
    assert_eq!(why_not(&st).await, "");
    node.set_activity(serde_json::json!([{ "kind": "Upload", "title": "A" }]));
    assert!(why_not(&st).await.contains("busy"));
}

/// A save copied by hand is one long request, to either of its two PS4s.
#[tokio::test(flavor = "multi_thread")]
async fn rest_mode_waits_for_a_save_copied_by_hand() {
    use tower::ServiceExt as _;
    let (_node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let wait = Arc::new(tokio::sync::Mutex::new(Some(wait)));
    let app = axum::Router::new()
        .route(
            "/api/ps4/saves/copy-to",
            axum::routing::post(move || {
                let wait = wait.clone();
                async move {
                    let w = wait.lock().await.take().unwrap();
                    let _ = w.await;
                }
            }),
        )
        .layer(axum::middleware::from_fn(crate::audit::record));
    let req = axum::http::Request::post("/api/ps4/saves/copy-to")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(
            r#"{"addr":"192.0.2.9","to":"127.0.0.1"}"#,
        ))
        .unwrap();
    let copy = tokio::spawn(app.oneshot(req));
    while !crate::audit::changing(PS4) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(crate::audit::changing("192.0.2.9:9130"));
    assert!(why_not(&st).await.contains("other work"));
    go.send(()).unwrap();
    copy.await.unwrap().unwrap();
    assert!(!crate::audit::changing(PS4) && !crate::audit::changing("192.0.2.9"));
    assert_eq!(why_not(&st).await, "");
}
