//! Installs step by step: the reach check, the steps of an install and each PS4's history.

use super::*;

async fn history_until(
    a: SocketAddr,
    id: &str,
    ok: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    history_of("localhost", a, id, ok).await
}

async fn history_of(
    addr: &str,
    a: SocketAddr,
    id: &str,
    ok: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let route = format!("/api/ps4/install/history?addr={addr}");
    let mut last = serde_json::Value::Null;
    // Up to 150 s: on a busy CI machine one lost call waits out its whole timeout before the next.
    for _ in 0..6000 {
        let (code, v) = req(a, "GET", &route, b"").await;
        assert_eq!(code, 200, "{v}");
        if let Some(r) = v["runs"].as_array().unwrap().iter().find(|r| r["id"] == id) {
            if ok(r) {
                return r.clone();
            }
            last = r.clone();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("install {id} never got there; last seen: {last}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_on_the_ps4_goes_through_its_steps_and_is_kept() {
    // An address of its own: it clears the history there, and another test's ended install must
    // not go with it before that test has seen it.
    const CLEARED: &str = "127.0.0.1";
    let node = TestNode::start().await;
    // The stand-in's installer says CUSA00001 (a game): its folder is there afterwards.
    node.put("/user/app/CUSA00001/eboot.bin", b"x".to_vec());
    let dir = TempDir::new("install-history");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install",
        &body(json!({"addr": CLEARED, "path": "/data/pkg/game.pkg"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    // The answer is as before, with the run's id beside it.
    assert_eq!(v["title_id"], "CUSA00001");
    let id = v["install_id"].as_str().unwrap().to_string();
    let r = history_of(CLEARED, a, &id, |r| r["state"] != "running").await;
    assert_eq!(r["state"], "done", "{r}");
    assert_eq!(r["source"], "console");
    assert_eq!(r["verified"], "/user/app/CUSA00001");
    let steps: Vec<(&str, &str)> = r["phases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap(), p["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        steps,
        [
            ("resolve", "done"),
            ("deliver", "skipped"),
            ("install", "done"),
            ("verify", "done")
        ]
    );
    // Kept on this computer, per PS4.
    let kept = crate::install_runs::read_history(&dir.0, CLEARED, 10);
    assert_eq!(kept[0].id, id);
    // Cleared: nothing is left of it, and clearing again is no error.
    for _ in 0..2 {
        let b = body(json!({"addr": CLEARED}));
        let (code, v) = req(a, "POST", "/api/ps4/install/history/clear", &b).await;
        assert_eq!(code, 200, "{v}");
        let (_, v) = req(a, "GET", "/api/ps4/install/history?addr=127.0.0.1", b"").await;
        assert!(!v["runs"].as_array().unwrap().iter().any(|r| r["id"] == id));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_install_is_over() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    // The route says so to whoever follows it.
    let a = start(st.clone()).await;
    let b = body(json!({"addr": "127.0.0.1", "task": 7}));
    let (code, v) = req(a, "POST", "/api/ps4/install/cancel", &b).await;
    assert_eq!(code, 200, "{v}");
    assert!(st.queue.install_was_stopped("127.0.0.1", 7));
    // Its run ends as cancelled, at once.
    let run = crate::install_runs::RunHandle::begin(&st, "127.0.0.1", "console", "/data/x.pkg");
    run.update(|r| r.task = Some("7".into()));
    crate::install_runs::follow(st.clone(), run.clone());
    for _ in 0..400 {
        if run.snapshot().state != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let r = run.snapshot();
    assert_eq!(
        (r.state.as_str(), r.reason.as_deref()),
        ("failed", Some("cancelled"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_whose_folder_is_missing_is_not_verified() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/install",
        &body(json!({"addr": "localhost", "path": "/data/pkg/game.pkg"})),
    )
    .await;
    let id = v["install_id"].as_str().unwrap().to_string();
    let r = history_until(a, &id, |r| r["state"] != "running").await;
    assert_eq!(
        (
            r["state"].as_str(),
            r["reason"].as_str(),
            r["phase"].as_str()
        ),
        (Some("failed"), Some("not_verified"), Some("verify")),
        "{r}"
    );
}

/// A failed install is taken off the PS4's list at once, and whoever asks after that (the queue, an
/// agent) still hears why it failed, not that the PS4 does not know it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_install_says_why_also_after_it_left_the_list() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let start_it = body(json!({"addr": "localhost", "path": "/data/pkg/full.pkg"}));
    let (code, v) = req(a, "POST", "/api/ps4/install", &start_it).await;
    assert_eq!((code, v["task"].as_i64()), (200, Some(9)), "{v}");
    let id = v["install_id"].as_str().unwrap().to_string();
    let r = history_until(a, &id, |r| r["state"] != "running").await;
    assert_eq!(r["reason"], "install_failed", "{r}");
    assert_eq!(r["ps4_code"], "0x80990036", "{r}");
    for addr in ["localhost", "LOCALHOST"] {
        let route = format!("/api/ps4/install/status?addr={addr}&task=9");
        let (code, v) = req(a, "GET", &route, b"").await;
        assert_eq!((code, &v["error"]), (200, &json!("0x80990036")), "{v}");
    }
}

/// The PS4 says the install ended a moment before the game's folder is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_comes_late_is_still_found() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/install",
        &body(json!({"addr": "localhost", "path": "/data/pkg/game.pkg"})),
    )
    .await;
    let id = v["install_id"].as_str().unwrap().to_string();
    history_until(a, &id, |r| {
        r["phase"] == "verify" && r["state"] == "running"
    })
    .await;
    node.put("/user/app/CUSA00001/eboot.bin", b"x".to_vec());
    let r = history_until(a, &id, |r| r["state"] != "running").await;
    assert_eq!(r["state"], "done", "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_on_an_external_drive_or_not_seen_is_no_failure() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let install = || async move {
        let (_, v) = req(
            a,
            "POST",
            "/api/ps4/install",
            &body(json!({"addr": "localhost", "path": "/data/pkg/game.pkg"})),
        )
        .await;
        let id = v["install_id"].as_str().unwrap().to_string();
        history_until(a, &id, |r| r["state"] != "running").await
    };
    node.put("/mnt/ext0/user/app/CUSA00001/app.pkg", b"x".to_vec());
    let r = install().await;
    assert_eq!(r["state"], "done", "{r}");
    assert_eq!(r["verified"], "/mnt/ext0/user/app/CUSA00001");
    // The PS4 could not say (here: its folder is not one): not a failure, and not verified.
    std::fs::remove_dir_all(node.local_path("/mnt/ext0")).unwrap();
    node.put("/user/app", b"x".to_vec());
    let r = install().await;
    assert_eq!(r["state"], "done", "{r}");
    assert!(r["verified"].is_null(), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_install_is_kept_with_its_reason() {
    let a = start(state(None)).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install",
        &body(json!({"addr": "localhost", "path": "/data/pkg/game.pkg"})),
    )
    .await;
    assert_eq!(code, 503, "{v}");
    let (_, h) = req(a, "GET", "/api/ps4/install/history?addr=localhost", b"").await;
    assert!(
        h["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["state"] == "failed" && r["phase"] == "install"),
        "{h}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reach_check_connects_from_both_sides() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/install/reach?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["engine_ok"], true, "{v}");
    assert_eq!(v["console"], "ok", "{v}");
    assert_eq!(v["ok"], true, "{v}");
    let (code, v) = req(a, "GET", "/api/ps4/install/reach", b"").await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
}

/// Whoever follows a stream install hears how it goes, for as long as the PS4 fetches it here.
#[tokio::test(flavor = "multi_thread")]
async fn the_status_of_a_stream_install_says_how_it_went_lately() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    let token = st
        .pkg_host
        .register(std::path::Path::new("/x/game.pkg"), 10);
    let says = crate::serve_pace::Lately {
        bytes_per_sec: 11_000_000,
        reading: false,
    };
    st.pkg_host.say_lately(&token, says);
    // Task 9 stands at 4 of 10 on the stand-in, task 7 is over.
    let run = crate::install_runs::RunHandle::begin(&st, "localhost", "stream", "/x/game.pkg");
    for (task, told) in [(9, json!(says)), (7, serde_json::Value::Null)] {
        run.update(|r| {
            r.task = Some(task.to_string());
            r.url = Some(format!("http://127.0.0.1:1/pkg-host/{token}/game.pkg"));
        });
        let route = format!("/api/ps4/install/status?addr=localhost&task={task}");
        let (code, v) = req(a, "GET", &route, b"").await;
        assert_eq!(code, 200, "{v}");
        assert_eq!(v["lately"], told, "{v}");
    }
    run.finish("over");
}
