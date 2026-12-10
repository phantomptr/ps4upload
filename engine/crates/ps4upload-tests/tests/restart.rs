//! State that must outlive the engine: the queue, schedules and the upload speed limit are kept
//! in its data folder, so an engine stopped and started again on the same folder finds them.

mod common;
use common::{data, data_dir, Engine};
use ps4upload_ava1::test_node::TestNode;
use serde_json::json;

/// The queue's items, in order, with their states, survive a restart; a paused one stays paused.
#[tokio::test(flavor = "multi_thread")]
async fn the_queue_survives_a_restart() {
    let node = TestNode::start().await;
    let dir = data_dir("queue");
    let a = node.local_file("pc/a.bin", &data(1000));
    let b = node.local_file("pc/b.bin", &data(2000));
    let c = node.local_file("pc/c.bin", &data(3000));
    // A console address nothing answers on: the items wait (the queue checks the PS4 first).
    let addr = "192.0.2.77";
    let ids = {
        let e = Engine::start(&dir, node.client.clone()).await;
        let mut ids = Vec::new();
        for (src, label) in [(&a, "first"), (&b, "second"), (&c, "third")] {
            let (code, v) = e
                .req(
                    "POST",
                    "/api/queue",
                    Some(json!({"addr": addr, "kind": "upload", "label": label,
                                "request": {"src": src, "dest": "/data"}})),
                )
                .await;
            assert_eq!(code, 201, "{v}");
            ids.push(
                v["id"]
                    .as_str()
                    .or(v["item"]["id"].as_str())
                    .unwrap()
                    .to_string(),
            );
        }
        let (code, v) = e
            .req("POST", &format!("/api/queue/{}/pause", ids[1]), None)
            .await;
        assert_eq!(code, 200, "{v}");
        let (code, v) = e
            .req(
                "POST",
                &format!("/api/queue/{}/move", ids[2]),
                Some(json!({"position": 0})),
            )
            .await;
        assert_eq!(code, 200, "{v}");
        e.stop();
        ids
    };

    let e = Engine::start(&dir, node.client.clone()).await;
    let (code, v) = e.req("GET", "/api/queue", None).await;
    assert_eq!(code, 200, "{v}");
    let items = v["items"].as_array().expect("items");
    let order: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(
        order,
        vec![ids[2].as_str(), ids[0].as_str(), ids[1].as_str()],
        "{v}"
    );
    let second = items.iter().find(|i| i["id"] == ids[1].as_str()).unwrap();
    assert_eq!(second["status"], "paused", "{second}");
    let third = items.iter().find(|i| i["id"] == ids[2].as_str()).unwrap();
    assert_eq!(third["label"], "third");
    assert_eq!(third["kind"], "upload");

    // Removing works on the restarted engine too.
    let (code, v) = e
        .req("POST", &format!("/api/queue/{}/remove", ids[0]), None)
        .await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = e.req("GET", "/api/queue", None).await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2, "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With the PS4 answering on the helper's port, the queue runs its uploads in order to the end.
#[tokio::test(flavor = "multi_thread")]
async fn the_queue_runs_its_uploads_in_order() {
    // The queue looks for the helper on 127.0.0.1:9130 before it starts an item. Something else
    // may hold that port on this computer: then there is nothing to check here.
    let Ok(probe) = tokio::net::TcpListener::bind("127.0.0.1:9130").await else {
        eprintln!("127.0.0.1:9130 is taken: skipped");
        return;
    };
    tokio::spawn(async move {
        while let Ok((s, _)) = probe.accept().await {
            drop(s);
        }
    });
    let node = TestNode::start().await;
    let dir = data_dir("queue-run");
    let e = Engine::start(&dir, node.client.clone()).await;
    let mut ids = Vec::new();
    for (i, n) in [(0, 200_000), (1, 300_000), (2, 1000)] {
        let src = node.local_file(&format!("pc/q{i}.bin"), &data(n));
        let (code, v) = e
            .req(
                "POST",
                "/api/queue",
                Some(json!({"addr": "127.0.0.1", "kind": "upload",
                            "request": {"src": src, "dest": "/data/q"}})),
            )
            .await;
        assert_eq!(code, 201, "{v}");
        ids.push(
            v["id"]
                .as_str()
                .or(v["item"]["id"].as_str())
                .unwrap()
                .to_string(),
        );
    }
    let v = e
        .wait_get("/api/queue", |v| {
            v["items"]
                .as_array()
                .is_some_and(|a| a.len() == 3 && a.iter().all(|i| i["status"] == "done"))
        })
        .await;
    let items = v["items"].as_array().unwrap();
    let started: Vec<u64> = ids
        .iter()
        .map(|id| {
            items.iter().find(|i| i["id"] == id.as_str()).unwrap()["started_at_ms"]
                .as_u64()
                .unwrap_or(0)
        })
        .collect();
    assert!(
        started[0] <= started[1] && started[1] <= started[2],
        "{started:?}"
    );
    for (i, n) in [(0, 200_000), (1, 300_000), (2, 1000)] {
        assert_eq!(node.file(&format!("/data/q/q{i}.bin")), Some(data(n)));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Scheduled tasks survive a restart, and one run by hand records how it went.
#[tokio::test(flavor = "multi_thread")]
async fn schedules_survive_a_restart_and_run_by_hand() {
    let node = TestNode::start().await;
    let dir = data_dir("schedules");
    let id = {
        let e = Engine::start(&dir, node.client.clone()).await;
        let (code, v) = e
            .req(
                "POST",
                "/api/schedules",
                Some(json!({"action": "reminder", "label": "Back up the cheats",
                            "repeat": "weekly", "time": "20:30", "weekdays": [1, 3],
                            "tz_offset_min": 60})),
            )
            .await;
        assert_eq!(code, 201, "{v}");
        let id = v["id"]
            .as_str()
            .or(v["task"]["id"].as_str())
            .expect("the task's id")
            .to_string();
        e.stop();
        id
    };
    let e = Engine::start(&dir, node.client.clone()).await;
    let (code, v) = e.req("GET", "/api/schedules", None).await;
    assert_eq!(code, 200, "{v}");
    let task = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id.as_str())
        .unwrap_or_else(|| panic!("the task is gone after a restart: {v}"))
        .clone();
    assert_eq!(task["label"], "Back up the cheats");
    assert_eq!(task["repeat"], "weekly");
    assert_eq!(task["time"], "20:30");
    assert_eq!(task["weekdays"], json!([1, 3]));

    let (code, v) = e
        .req("POST", &format!("/api/schedules/{id}/run"), None)
        .await;
    assert_eq!(code, 202, "{v}");
    let v = e
        .wait_get("/api/schedules", |v| {
            v["tasks"]
                .as_array()
                .and_then(|a| a.iter().find(|t| t["id"] == id.as_str()))
                .is_some_and(|t| !t["last"].is_null())
        })
        .await;
    let t = v["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id.as_str())
        .unwrap();
    assert_eq!(t["last"]["ok"], true, "{t}");

    let (code, _) = e
        .req("POST", &format!("/api/schedules/{id}/remove"), None)
        .await;
    assert_eq!(code, 200);
    e.stop();
    let e = Engine::start(&dir, node.client.clone()).await;
    let (_, v) = e.req("GET", "/api/schedules", None).await;
    assert!(
        v["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["id"] != id.as_str()),
        "a removed task came back: {v}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The upload speed limit is a setting kept across restarts.
#[tokio::test(flavor = "multi_thread")]
async fn the_speed_limit_survives_a_restart() {
    let node = TestNode::start().await;
    let dir = data_dir("speed");
    {
        let e = Engine::start(&dir, node.client.clone()).await;
        let (code, v) = e
            .req(
                "POST",
                "/api/transfers/settings",
                Some(json!({"bandwidth_cap_mbps": 12.5})),
            )
            .await;
        assert_eq!(code, 200, "{v}");
        e.stop();
    }
    let e = Engine::start(&dir, node.client.clone()).await;
    let (_, v) = e.req("GET", "/api/transfers/settings", None).await;
    assert_eq!(v["bandwidth_cap_mbps"].as_f64(), Some(12.5), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A cancelled upload, retried after the engine restarted, resumes from what the PS4 kept.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_resumes_after_a_restart() {
    let node = TestNode::start().await;
    let dir = data_dir("resume");
    let big = data(8 << 20);
    let file = node.local_file("pc/big.bin", &big);
    // The same job id both times: the PS4's journal for it is what makes a resume.
    let job = "00112233445566778899aabbccddeeff";
    {
        let e = Engine::start(&dir, node.client.clone()).await;
        e.req(
            "POST",
            "/api/transfers/settings",
            Some(json!({"bandwidth_cap_mbps": 2})),
        )
        .await;
        let (code, v) = e
            .post(
                "/api/transfers",
                json!({"src": file, "dest": "/data", "job_id": job}),
            )
            .await;
        assert_eq!(code, 200, "{v}");
        let id = v["id"].as_str().unwrap().to_string();
        e.wait_transfer(&id, |t| t["bytes_done"].as_u64().unwrap_or(0) >= 1 << 20)
            .await;
        e.req("POST", &format!("/api/transfers/{id}/cancel"), None)
            .await;
        e.wait_transfer(&id, |t| t["state"] == "cancelled").await;
        e.stop();
    }
    let e = Engine::start(&dir, node.client.clone()).await;
    e.req(
        "POST",
        "/api/transfers/settings",
        Some(json!({"bandwidth_cap_mbps": 0})),
    )
    .await;
    let (code, v) = e
        .post(
            "/api/transfers",
            json!({"src": file, "dest": "/data", "job_id": job}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let t = e.wait_transfer(&id, |t| t["state"] == "done").await;
    assert_eq!(t["bytes_done"].as_u64(), Some(big.len() as u64), "{t}");
    assert_eq!(node.file("/data/big.bin"), Some(big));
    let _ = std::fs::remove_dir_all(&dir);
}
