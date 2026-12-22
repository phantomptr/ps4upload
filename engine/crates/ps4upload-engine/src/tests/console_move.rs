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
