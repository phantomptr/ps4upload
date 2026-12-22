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

/// The fan setting, the cheats that are on, the name of the PS4's own storage and what waits in its
/// queue go along; where the new address has its own, both stay.
#[tokio::test(flavor = "multi_thread")]
async fn a_ps4s_small_settings_and_its_queue_go_along() {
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
        for store in ["fan", "cheats", "drive_names", "queue"] {
            assert_eq!(v["stores"][store], how, "{store}: {v}");
        }
    };
    let (code, v) = go(a, from, to).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    small(&v, "moved");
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
    assert_eq!((item.console.as_str(), item.addr.as_str()), (to, to));

    // Back again, where a fan setting, a name and an item are already.
    write(crate::fan::FILE, json!({from: 70, to: 65})).unwrap();
    write(
        crate::drive_names::FILE,
        json!({"names": {format!("internal@{from}"): "A", format!("internal@{to}"): "B"}}),
    )
    .unwrap();
    assert_eq!(add(from).await.0, 201);
    let (_, v) = go(a, to, from).await;
    for store in ["fan", "drive_names", "queue"] {
        assert_eq!(v["stores"][store], "refused", "{store}: {v}");
    }
    assert_eq!(v["stores"]["cheats"], "moved", "{v}");
    assert_eq!(v["left"][0]["why"], "exists", "{v}");
    assert_eq!(read(crate::fan::FILE)[to], 65, "nothing is merged");
}
