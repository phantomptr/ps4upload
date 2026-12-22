//! A restore's saves (save_pairs.rs): never behind uploads, never over what was played since, and
//! whole after the engine stopped in the middle.

use super::*;
use crate::save_pairs::{self, Pair};

const PS4: &str = "127.0.0.1";
const SAVE: &str = "/user/home/10c8cf6e/savedata/CUSA00001";

fn put(node: &TestNode, image: &[u8], key: &[u8]) {
    node.put(&format!("{SAVE}/sdimg_S"), image.to_vec());
    node.put(&format!("{SAVE}/S.bin"), key.to_vec());
}

fn on_ps4(node: &TestNode) -> (Vec<u8>, Vec<u8>) {
    (
        node.file(&format!("{SAVE}/sdimg_S")).unwrap(),
        node.file(&format!("{SAVE}/S.bin")).unwrap(),
    )
}

fn with_folder(node: &TestNode) -> AppState {
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    st
}

/// A backup folder of the save, and the one kept before the restore, as two folders on this
/// computer; the pair a restore makes of them.
async fn pair(node: &TestNode) -> Pair {
    let dir = |name: &str, image: &[u8], key: &[u8]| {
        let d = node.scratch().join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sdimg_S"), image).unwrap();
        std::fs::write(d.join("S.bin"), key).unwrap();
        d
    };
    let new = dir("backup", b"backup image", b"backup key");
    let old = dir("safety", b"own image", b"own key");
    let half = |n: &str| save_pairs::half(new.join(n), old.join(n));
    Pair {
        id: "p1".into(),
        addr: PS4.into(),
        title_id: "CUSA00001".into(),
        user: "10c8cf6e".into(),
        save: "S".into(),
        dest: SAVE.into(),
        image: half("sdimg_S").await.unwrap(),
        key: half("S.bin").await.unwrap(),
        safety: old.clone(),
        at_ms: crate::logs::now_ms(),
        problem: None,
    }
}

fn kept(st: &AppState) -> Vec<Pair> {
    let file = st.data_dir.as_ref().unwrap().join(save_pairs::FILE);
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..800 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_does_not_wait_behind_uploads() {
    let node = TestNode::start().await;
    put(&node, b"own image", b"own key");
    let mut st = with_folder(&node);
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(1 << 20),
        ..Default::default()
    }));
    let a = start(st.clone()).await;
    let ask = |what: &'static str, extra: serde_json::Value| {
        let mut b = json!({"addr": PS4, "title_id": "CUSA00001"});
        b.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        async move { req(a, "POST", what, &body(b)).await }
    };
    let (_, v) = ask("/api/ps4/saves/backup", json!({})).await;
    let folder = v["folder"].clone();
    let big = node.local_file("big.bin", &data(8 << 20));
    let (_, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({"addr": PS4, "src": big, "dest": "/data"})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    put(&node, b"played on", b"own key");
    let (code, v) = ask("/api/ps4/saves/restore", json!({"folder": folder})).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("uploads_running")),
        "{v}"
    );
    // Nothing is queued, and no safety backup was made for nothing.
    assert_eq!(st.transfers.list().len(), 1);
    assert_eq!(on_ps4(&node).0, b"played on");
    st.transfers.cancel(&id);
    wait_for(a, &id, |t| t["state"] == "cancelled").await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (code, v) = ask("/api/ps4/saves/restore", json!({"folder": folder})).await;
    assert_eq!(code, 200, "{v}");
    until("restored", || on_ps4(&node).0 == b"own image").await;
}

/// What was played after the restore was asked for stays, at the first start and with Retry; so
/// does a save while a game runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_played_since_is_left_alone() {
    let node = TestNode::start().await;
    put(&node, b"own image", b"own key");
    let st = with_folder(&node);
    let dir = st.data_dir.clone();
    let c = node.client.clone();
    let send = |p: Pair| save_pairs::send(&st.transfers, &c, dir.as_deref(), p).unwrap();
    let ended = |id: String| {
        let t = st.transfers.clone();
        async move {
            for _ in 0..800 {
                let v = t.get(&id).unwrap();
                if matches!(v.state, transfers::State::Done | transfers::State::Failed) {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("{id} never ended");
        }
    };
    node.set_game(Some("CUSA00001"));
    let sent = send(pair(&node).await);
    let v = ended(sent.image_id.clone()).await;
    assert_eq!(v.reason, Some(save_pairs::GAME_RUNNING), "{v:?}");
    assert!(kept(&st).is_empty(), "nothing went out");
    // The game was played, and closed.
    put(&node, b"played on", b"own key");
    node.set_game(None);
    st.transfers.retry(c.clone(), &sent.image_id);
    let v = ended(sent.image_id.clone()).await;
    assert_eq!(v.reason, Some(save_pairs::SAVE_CHANGED), "{v:?}");
    assert_eq!(
        on_ps4(&node),
        (b"played on".to_vec(), b"own key".to_vec()),
        "what was played is gone"
    );
    assert_eq!(
        ended(sent.key_id.clone()).await.reason,
        Some(transfers::OTHER_HALF)
    );
    // As it was when the restore was asked for: the same Retry goes through.
    put(&node, b"own image", b"own key");
    st.transfers.retry(c.clone(), &sent.image_id);
    assert_eq!(ended(sent.image_id).await.state, transfers::State::Done);
    until("the key", || on_ps4(&node).1 == b"backup key").await;
}

/// The engine stopped between a save's two files: the next one finishes the save.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_cut_in_the_middle_is_finished() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    save_pairs::put(st.data_dir.as_deref(), &pair(&node).await).unwrap();
    assert_eq!(
        save_pairs::titles_under_way(st.data_dir.as_deref(), PS4),
        ["CUSA00001"]
    );
    // Not under a game.
    node.set_game(Some("CUSA00001"));
    let _a = start(st.clone()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(on_ps4(&node).1, b"own key");
    node.set_game(None);
    until("whole", || {
        on_ps4(&node) == (b"backup image".to_vec(), b"backup key".to_vec())
    })
    .await;
    until("settled", || kept(&st).is_empty()).await;
}

/// The backup is gone meanwhile: the save from before goes back.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_cannot_be_finished_is_undone() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    let p = pair(&node).await;
    save_pairs::put(st.data_dir.as_deref(), &p).unwrap();
    std::fs::remove_file(&p.key.new).unwrap();
    let _a = start(st.clone()).await;
    until("undone", || {
        on_ps4(&node) == (b"own image".to_vec(), b"own key".to_vec())
    })
    .await;
    until("settled", || kept(&st).is_empty()).await;
}

/// Neither can be told any more: nothing is written, and the person is told where the save from
/// before is, over a restart too.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_can_be_neither_is_said() {
    let node = TestNode::start().await;
    put(&node, b"played on", b"own key");
    let st = with_folder(&node);
    let p = pair(&node).await;
    save_pairs::put(st.data_dir.as_deref(), &p).unwrap();
    let safety = p.safety.display().to_string();
    for _ in 0..2 {
        let st = with_folder(&node);
        let a = start(st.clone()).await;
        until("said", || {
            st.transfers
                .list()
                .iter()
                .any(|t| t.error.as_deref().is_some_and(|e| e.contains(&safety)))
        })
        .await;
        let (_, v) = req(a, "GET", "/api/ps4/saves/backups", b"").await;
        let c = &v["cut_off"][0];
        assert_eq!(
            (&c["title_id"], c["safety_backup"].as_str()),
            (&json!("CUSA00001"), Some(safety.as_str())),
            "{v}"
        );
    }
    assert_eq!(on_ps4(&node).0, b"played on");
    // The safety backup removed: nothing left to say.
    std::fs::remove_dir_all(&p.safety).unwrap();
    let st = with_folder(&node);
    let _a = start(st.clone()).await;
    until("forgotten", || kept(&st).is_empty()).await;
}
