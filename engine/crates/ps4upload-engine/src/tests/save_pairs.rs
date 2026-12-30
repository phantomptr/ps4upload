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
        going_back: false,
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

/// An image never goes under a game; the key of one that is there already does, as long as the old
/// key is still next to it.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_key_of_an_image_that_arrived_goes_under_a_game() {
    let node = TestNode::start().await;
    let st = with_folder(&node);
    let p = pair(&node).await;
    let ask = |key: bool| {
        let look = save_pairs::guard(&node.client, st.data_dir.clone(), &p, key);
        async move { look().await.err().map(|e| e.reason) }
    };
    node.set_game(Some("CUSA00001"));
    let (game, changed) = (
        Some(save_pairs::GAME_RUNNING),
        Some(save_pairs::SAVE_CHANGED),
    );
    for (image, key, wanted) in [
        ("backup image", "own key", None),
        ("backup image", "backup key", game),
        ("backup image", "played on", changed),
        ("own image", "own key", changed),
        ("played on", "own key", changed),
    ] {
        put(&node, image.as_bytes(), key.as_bytes());
        assert_eq!(ask(true).await, wanted, "{image}, {key}");
        assert_eq!(ask(false).await, game, "{image}, {key}: the image");
    }
}

/// A restore whose image is on the PS4 and is not known to have arrived, with a game that was
/// opened since. The image's transfer, once the engine knows what is there.
async fn cut_by_a_game(node: &TestNode, st: &AppState, p: Pair) -> String {
    node.set_game(Some("CUSA00001"));
    let dir = st.data_dir.clone();
    save_pairs::put(dir.as_deref(), &p).unwrap();
    let c = node.client.clone();
    let sent = save_pairs::send(&st.transfers, &c, dir.as_deref(), p).unwrap();
    let image = sent.image_id.clone();
    tokio::spawn(save_pairs::watch(st.transfers.clone(), c, dir, vec![sent]));
    image
}

/// The transfer that puts the image from before back.
fn going_back(st: &AppState) -> Option<transfers::View> {
    let all = st.transfers.list();
    all.into_iter().find(|t| t.src.contains("safety"))
}

/// The image from before goes back once the game is closed, and neither half of the backup is sent
/// again over it.
#[tokio::test(flavor = "multi_thread")]
async fn the_old_image_goes_back_when_the_game_is_closed() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    let image = cut_by_a_game(&node, &st, pair(&node).await).await;
    until("refused under the game", || {
        going_back(&st).is_some_and(|t| t.reason == Some(save_pairs::GAME_RUNNING))
    })
    .await;
    assert_eq!(on_ps4(&node).0, b"backup image");
    assert_eq!(
        st.transfers.retry(node.client.clone(), &image),
        transfers::Change::NotNow(transfers::State::Failed),
        "the backup's image alone can be sent again"
    );
    node.set_game(None);
    until("the save from before", || {
        on_ps4(&node) == (b"own image".to_vec(), b"own key".to_vec())
    })
    .await;
    until("settled", || kept(&st).is_empty()).await;
}

/// The app stops after it said that the image from before goes back: the next one puts it back too,
/// and does not finish the restore instead.
#[tokio::test(flavor = "multi_thread")]
async fn the_old_image_goes_back_after_a_restart_too() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    cut_by_a_game(&node, &st, pair(&node).await).await;
    until("going back", || going_back(&st).is_some()).await;
    let left = kept(&st);

    // (Another PS4 and engine as they were then: the first engine still runs here.)
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    save_pairs::put(st.data_dir.as_deref(), &left[0]).unwrap();
    let _a = start(st.clone()).await;
    until("settled", || kept(&st).is_empty()).await;
    assert_eq!(on_ps4(&node), (b"own image".to_vec(), b"own key".to_vec()));
}

/// Neither half can go any more: it is said, and the game's saves are backed up again.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_stuck_while_the_engine_runs_is_said() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"own key");
    let st = with_folder(&node);
    let dir = st.data_dir.clone();
    cut_by_a_game(&node, &st, pair(&node).await).await;
    until("refused under the game", || {
        going_back(&st).is_some_and(|t| t.state == transfers::State::Failed)
    })
    .await;
    assert!(save_pairs::cut_off(dir.as_deref()).is_empty(), "too soon");
    assert_eq!(
        save_pairs::titles_under_way(dir.as_deref(), PS4),
        ["CUSA00001"]
    );
    put(&node, b"backup image", b"played on");
    node.set_game(None);
    until("said", || save_pairs::cut_off(dir.as_deref()).len() == 1).await;
    assert!(save_pairs::titles_under_way(dir.as_deref(), PS4).is_empty());
    assert_eq!(
        on_ps4(&node),
        (b"backup image".to_vec(), b"played on".to_vec())
    );
}

/// Both halves are there and only the last answers were lost: the save is whole, nothing goes back.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_arrived_whole_is_not_undone() {
    let node = TestNode::start().await;
    put(&node, b"backup image", b"backup key");
    let st = with_folder(&node);
    cut_by_a_game(&node, &st, pair(&node).await).await;
    until("settled", || kept(&st).is_empty()).await;
    assert!(going_back(&st).is_none());
    assert_eq!(
        on_ps4(&node),
        (b"backup image".to_vec(), b"backup key".to_vec())
    );
}

/// The PS4 had no such save: there is nothing to put back, so it is finished.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_save_cut_in_the_middle_is_finished() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_S"), b"backup image".to_vec());
    let st = with_folder(&node);
    let mut p = pair(&node).await;
    (p.image.old_hash, p.key.old_hash) = (None, None);
    cut_by_a_game(&node, &st, p).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let key = || node.file(&format!("{SAVE}/S.bin"));
    assert!(key().is_none());
    node.set_game(None);
    until("whole", || key().as_deref() == Some(&b"backup key"[..])).await;
    until("settled", || kept(&st).is_empty()).await;
}

/// A restore cut in the middle goes to the PS4's new address, known to be the same PS4 or not (its
/// helper seldom runs yet), and is shown when it waits long.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_in_the_middle_follows_its_ps4() {
    let node = TestNode::start().await;
    let mut st = with_folder(&node);
    st.client = None;
    let dir = st.data_dir.clone();
    let mut p = pair(&node).await;
    save_pairs::put(dir.as_deref(), &p).unwrap();
    let a = start(st.clone()).await;
    let b = body(json!({"from": PS4, "to": "192.0.2.61"}));
    let (code, v) = req(a, "POST", "/api/consoles/move", &b).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    assert_eq!(kept(&st)[0].addr, "192.0.2.61");
    assert!(save_pairs::cut_off(dir.as_deref()).is_empty());
    p.at_ms -= 2 * 3600 * 1000;
    save_pairs::put(dir.as_deref(), &p).unwrap();
    assert_eq!(save_pairs::cut_off(dir.as_deref())[0]["save"], "S");
}

/// A restore whose request ends early (the app was closed) has sent nothing yet, or everything with
/// the watch that puts a save right: never some saves on their way with nobody looking after them.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_ends_early_leaves_no_save_unwatched() {
    let node = TestNode::start().await;
    put(&node, b"own image", b"own key");
    node.put(&format!("{SAVE}/sdimg_T"), b"other image".to_vec());
    node.put(&format!("{SAVE}/T.bin"), b"other key".to_vec());
    let st = with_folder(&node);
    let titles = crate::saves::collect_all(&node.client, PS4).await.unwrap();
    let folder = node.scratch().join("b/CUSA00001/20261208-000000");
    let stamp = "20261208-000000";
    crate::saves::backup_titles(&node.client, PS4, "CUSA00001", &titles, &folder, stamp)
        .await
        .unwrap();
    let ask = json!({"addr": PS4, "title_id": "CUSA00001", "folder": folder});
    let ask = axum::Json(serde_json::from_value(ask).unwrap());
    let restore = crate::saves::restore(axum::extract::State(st.clone()), ask);
    tokio::pin!(restore);
    // Looked at each time it waits for something.
    let answer = std::future::poll_fn(|cx| {
        let r = std::future::Future::poll(restore.as_mut(), cx);
        if r.is_pending() {
            let sent = st.transfers.list().len();
            assert_eq!(sent, 0, "it waits with saves on their way");
        }
        r
    })
    .await;
    assert_eq!(answer.status(), 200);
    assert_eq!(st.transfers.list().len(), 4);
    until("settled", || {
        let all = st.transfers.list();
        all.iter().all(|t| t.state == transfers::State::Done) && kept(&st).is_empty()
    })
    .await;
}
