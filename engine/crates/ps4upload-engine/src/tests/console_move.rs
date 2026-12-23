//! `POST /api/consoles/move`: what the engine keeps by a PS4's address, when that changes.

use super::*;

const FROM: &str = "127.0.0.1";
const TO: &str = "localhost";

async fn give(a: SocketAddr, addr: &str) {
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"add_console": addr})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let task = json!({"label": "Rest", "action": "rest", "addr": addr, "repeat": "daily",
                      "time": "03:00"});
    let (code, v) = req(a, "POST", "/api/schedules", &body(task)).await;
    assert_eq!(code, 201, "{v}");
}

fn pairing() -> ps4upload_rp::Credentials {
    ps4upload_rp::Credentials {
        regist_key: "0011".into(),
        ..Default::default()
    }
}

async fn go(a: SocketAddr, from: &str, to: &str) -> (u16, serde_json::Value) {
    let b = body(json!({"from": from, "to": to}));
    req(a, "POST", "/api/consoles/move", &b).await
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_kept_for_a_ps4_goes_to_its_new_address() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    let dir = node.scratch().join("engine-data");
    st.data_dir = Some(dir.clone());
    let a = start(st.clone()).await;
    node.client.node_status(FROM).await.unwrap();
    give(a, FROM).await;
    crate::rp::save(&dir, FROM, &pairing()).unwrap();
    let (code, v) = go(a, FROM, TO).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    assert_eq!(
        v["stores"],
        json!({"save_backups": "moved", "schedules": "moved", "remote_play": "moved",
               "fan": "none", "cheats": "none", "drive_names": "none", "queue": "none",
               "mesh_drives": "none"}),
        "{v}"
    );
    assert_eq!(st.saves_auto.settings().consoles, [TO]);
    let (_, v) = req(a, "GET", "/api/schedules", b"").await;
    assert_eq!(v["tasks"][0]["addr"], TO, "{v}");
    assert!(crate::rp::load(&dir, TO).is_some() && crate::rp::load(&dir, FROM).is_none());
    // Again: there is nothing left to move.
    let (_, v) = go(a, FROM, TO).await;
    assert_eq!(v["stores"]["schedules"], "none", "{v}");

    // What the new address already has is not merged with what the old one had.
    give(a, FROM).await;
    let (code, v) = go(a, FROM, TO).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["stores"]["save_backups"], &v["stores"]["schedules"]),
        (&json!("refused"), &json!("refused")),
        "{v}"
    );
    assert_eq!(v["left"][0]["why"], "exists");
    assert_eq!(st.saves_auto.settings().consoles, [TO, FROM]);

    let (code, _) = go(a, FROM, "127.0.0.1:9130").await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_to_another_ps4() {
    let node = TestNode::start().await;
    let (_other, both) = node.start_second().await;
    let st = state(Some(both.clone()));
    let a = start(st.clone()).await;
    both.node_status(FROM).await.unwrap();
    give(a, FROM).await;
    let (code, v) = go(a, FROM, TO).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("other_console")),
        "{v}"
    );
    assert_eq!(st.saves_auto.settings().consoles, [FROM]);
}

/// The fan setting, the cheats that are on and the name of the PS4's own storage go along; where the
/// new address has its own, both stay. What waits in the queue stays: this engine cannot tell that
/// it is the same PS4.
#[tokio::test(flavor = "multi_thread")]
async fn a_ps4s_small_settings_go_along_and_an_unchecked_queue_stays() {
    let node = TestNode::start().await;
    let dir = node.scratch().join("engine-data");
    std::fs::create_dir_all(&dir).unwrap();
    let on = |addr: &str| {
        json!({"addr": addr, "enabled": true,
               "on": {"CUSA00001": [{"file": "a.json", "index": 0, "name": "x"}]}})
    };
    let write = |name: &str, v: serde_json::Value| std::fs::write(dir.join(name), v.to_string());
    let (from, to) = ("192.0.2.71", "192.0.2.72");
    write(
        crate::cheats_live::FILE,
        json!({"consoles": {from: on(from)}}),
    )
    .unwrap();
    write(crate::fan::FILE, json!({from: 65})).unwrap();
    write(
        crate::drive_names::FILE,
        json!({"names": {format!("internal@{from}"): "Pro", "ufs-1-2": "Extern"}}),
    )
    .unwrap();
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let mut st = state(None);
    st.data_dir = Some(dir.clone());
    st.cheats_live = Arc::new(crate::cheats_live::Live::from_data_dir(Some(&dir)));
    st.queue = Arc::new(crate::queue::Queue::quick());
    let a = start(st.clone()).await;
    let add = |addr: &'static str| {
        let b = json!({"addr": addr, "kind": "install", "paused": true,
                       "request": {"path": "/data/pkg/a.pkg"}});
        async move { req(a, "POST", "/api/queue", &body(b)).await }
    };
    assert_eq!(add(from).await.0, 201);
    let small = |v: &serde_json::Value, how: &str| {
        for store in ["fan", "cheats", "drive_names"] {
            assert_eq!(v["stores"][store], how, "{store}: {v}");
        }
    };
    let (code, v) = go(a, from, to).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    small(&v, "moved");
    assert_eq!(v["stores"]["queue"], "refused", "{v}");
    assert_eq!(
        v["left"],
        json!([{"store": "queue", "why": "not_checked"}]),
        "{v}"
    );
    assert_eq!(read(crate::fan::FILE)[to], 65);
    assert!(read(crate::fan::FILE)[from].is_null());
    let names = read(crate::drive_names::FILE)["names"].clone();
    assert_eq!(names[format!("internal@{to}")], "Pro", "{names}");
    assert_eq!(names["ufs-1-2"], "Extern");
    let cheats = read(crate::cheats_live::FILE)["consoles"].clone();
    assert_eq!(
        (&cheats[to]["addr"], &cheats[from]),
        (&json!(to), &json!(null))
    );
    let item = st.queue.items().remove(0);
    assert_eq!((item.console.as_str(), item.addr.as_str()), (from, from));

    // Back again, where a fan setting and a name are already.
    write(crate::fan::FILE, json!({from: 70, to: 65})).unwrap();
    write(
        crate::drive_names::FILE,
        json!({"names": {format!("internal@{from}"): "A", format!("internal@{to}"): "B"}}),
    )
    .unwrap();
    let (_, v) = go(a, to, from).await;
    for store in ["fan", "drive_names"] {
        assert_eq!(v["stores"][store], "refused", "{store}: {v}");
    }
    assert_eq!(v["stores"]["cheats"], "moved", "{v}");
    assert_eq!(v["left"][0]["why"], "exists", "{v}");
    assert_eq!(read(crate::fan::FILE)[to], 65, "nothing is merged");
}

/// What waits in the queue, and what failed and can be resumed, goes to the address where the same
/// PS4 is known to be; what is done stays, and so does all of it where the new address has a line.
#[tokio::test(flavor = "multi_thread")]
async fn the_queue_follows_the_same_ps4() {
    let node = TestNode::start().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    node.client.node_status(FROM).await.unwrap();
    let add = |addr: &'static str, name: &'static str, paused: bool| {
        let src = node.local_file(name, b"x");
        let b = json!({"addr": addr, "kind": "upload", "paused": paused,
                       "request": {"src": src, "dest": "/data"}});
        async move {
            let (code, v) = req(a, "POST", "/api/queue", &body(b)).await;
            assert_eq!(code, 201, "{v}");
            v["id"].as_str().unwrap().to_string()
        }
    };
    let done = add(FROM, "done.bin", false).await;
    queue_wait(a, &done, |v| v["status"] == "done").await;
    let failed = add(FROM, "gone.bin", true).await;
    std::fs::remove_file(node.scratch().join("gone.bin")).unwrap();
    req(a, "POST", &format!("/api/queue/{failed}/resume"), b"").await;
    queue_wait(a, &failed, |v| v["status"] == "failed").await;

    // Only what failed is left: that goes too.
    let (code, v) = go(a, FROM, TO).await;
    assert_eq!((code, &v["stores"]["queue"]), (200, &json!("moved")), "{v}");
    let v = queue_item(a, &failed).await;
    assert_eq!((&v["console"], &v["addr"]), (&json!(TO), &json!(TO)), "{v}");
    assert_eq!(v["status"], "failed", "it is not started by itself");
    assert_eq!(queue_item(a, &done).await["console"], FROM);

    let waits = add(FROM, "waits.bin", true).await;
    let (_, v) = go(a, FROM, TO).await;
    assert_eq!(v["stores"]["queue"], "moved", "{v}");
    assert_eq!(queue_item(a, &waits).await["addr"], TO);
    // Now `TO` has a line of its own.
    let later = add(FROM, "later.bin", true).await;
    let (_, v) = go(a, FROM, TO).await;
    assert_eq!(v["stores"]["queue"], "refused", "{v}");
    assert_eq!(queue_item(a, &later).await["addr"], FROM);
    // Resumed, it goes to the new address.
    let (code, _) = req(a, "POST", &format!("/api/queue/{waits}/resume"), b"").await;
    assert_eq!(code, 200);
    queue_wait(a, &waits, |v| v["status"] == "done").await;
}
