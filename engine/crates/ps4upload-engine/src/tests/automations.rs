//! Automations (automations.rs) against the stand-in PS4: the engine's own routes, the PS4's own
//! list of games, and everything that has to keep a PS4 on.

use super::*;
use crate::library::fixture::{self, sfo_with, Pkg};
use std::sync::Mutex as StdMutex;

const PS4: &str = "127.0.0.1";

async fn add(a: SocketAddr, steps: serde_json::Value) -> String {
    add_for(a, PS4, steps).await
}

async fn add_for(a: SocketAddr, ps4: &str, steps: serde_json::Value) -> String {
    let task = json!({"label": "Night", "addr": ps4, "repeat": "daily", "time": "02:00",
                      "tz": "Europe/Berlin", "steps": steps});
    let (code, v) = req(a, "POST", "/api/schedules", &body(task)).await;
    assert_eq!(code, 201, "{v}");
    v["id"].as_str().unwrap().to_string()
}

async fn run(a: SocketAddr, id: &str) {
    let (code, v) = req(a, "POST", &format!("/api/schedules/{id}/run"), b"").await;
    assert_eq!(code, 202, "{v}");
}

fn codes(t: &serde_json::Value) -> Vec<&str> {
    t["last"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect()
}

/// The install routes as the queue calls them: what was asked is kept, and it is done at once.
fn fake_installs(asked: Arc<StdMutex<Vec<serde_json::Value>>>) -> Router {
    let start = move |Json(b): Json<serde_json::Value>| {
        let asked = asked.clone();
        async move {
            asked.lock().unwrap().push(b);
            Json(json!({"ok": true, "task": 7, "title_id": "CUSA33878", "type": "PS4GD"}))
        }
    };
    let status = || async {
        Json(json!({"ok": true, "transferred": 10, "length": 10, "error": "0x00000000"}))
    };
    Router::new()
        .route("/api/ps4/install/stream", post(start))
        .route("/api/ps4/install/status", get(status))
}

fn package(content_id: &str, category: &str) -> Vec<u8> {
    fixture::bytes(&Pkg {
        content_id,
        sfo: sfo_with(&[("CATEGORY", category), ("TITLE", "A game")], &[]),
        ..Pkg::default()
    })
}

/// Writes `bytes` as a file that is an hour old.
fn old_file(dir: &std::path::Path, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(hour_ago).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_night_installs_what_is_new_once_backs_up_and_rests() {
    let node = quiet_ps4().await;
    let dir = TempDir::new("automation-night");
    // CUSA07211 is on the PS4 already.
    let (app_db, _) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put("/user/home/10c8cf6e/savedata/CUSA00003/sdimg_A", data(10));
    node.put("/user/home/10c8cf6e/savedata/CUSA00003/A.bin", data(5));
    let folder = dir.0.join("new");
    std::fs::create_dir_all(&folder).unwrap();
    let new = package("UP0102-CUSA33878_00-SLUS007480000000", "gd");
    old_file(&folder, "new.pkg", &new);
    old_file(
        &folder,
        "there.pkg",
        &package("UP0082-CUSA07211_00-FFVIIREMAKE00000", "gd"),
    );
    // Its last bytes are not in yet, though its date is old; and one written this moment.
    let half = package("UP0102-CUSA44444_00-SLUS007480000000", "gd");
    old_file(&folder, "half.pkg", &half[..half.len() - 1]);
    std::fs::write(
        folder.join("now.pkg"),
        package("UP0102-CUSA55555_00-SLUS007480000000", "gd"),
    )
    .unwrap();

    let engine = dir.0.join("engine");
    std::fs::create_dir_all(&engine).unwrap();
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(engine.clone());
    let asked = Arc::new(StdMutex::new(Vec::new()));
    st.queue
        .attach(fake_installs(asked.clone()), st.transfers.clone());
    let a = start(st).await;
    let saves = dir.0.join("saves");
    req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": saves})),
    )
    .await;

    let id = add(
        a,
        json!([{"do": "wake"}, {"do": "install_folder", "path": folder},
               {"do": "back_up_saves"}, {"do": "rest"}]),
    )
    .await;
    run(a, &id).await;
    let t = schedule_ran(a, &id).await;
    assert_eq!(
        codes(&t),
        ["awake_already", "installed", "backed_up", "resting"],
        "{t}"
    );
    assert_eq!(t["last"]["ok"], true);
    assert_eq!(t["last"]["steps"][1]["detail"], "1");
    assert_eq!(
        t["last"]["steps"][1]["figures"]["left_out"],
        "half.pkg, now.pkg"
    );
    assert_eq!(t["last"]["steps"][2]["figures"]["backed_up"], 1);
    assert_eq!(node.power_calls().last().map(String::as_str), Some("rest"));
    // The new one alone, and never "over" what is there.
    let first = asked.lock().unwrap().clone();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0]["src"], json!(folder.join("new.pkg")));
    assert!(first[0].get("over").is_none(), "{first:?}");
    // What it keeps for itself is not in the answer.
    assert!(t.get("memory").is_none() && t.get("started_ms").is_none());

    // The next night there is nothing to install again.
    let before = t["last"]["at_ms"].clone();
    run(a, &id).await;
    let t = loop {
        let t = schedule_ran(a, &id).await;
        if t["last"]["at_ms"] != before {
            break t;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(t["last"]["steps"][1]["code"], "left_out", "{t}");
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ps4_someone_uses_is_left_on() {
    let node = quiet_ps4().await;
    let a = start(state(Some(node.client.clone()))).await;
    let id = add(a, json!([{"do": "rest"}])).await;
    let mut last = json!(null);
    let mut left_on = async |why: &str| {
        run(a, &id).await;
        let t = loop {
            let t = schedule_ran(a, &id).await;
            if t["last"]["at_ms"] != last {
                break t;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        last = t["last"]["at_ms"].clone();
        assert_eq!(codes(&t), [why], "{t}");
        assert_eq!(t["last"]["ok"], false);
        assert_eq!(t["last"]["reason"], why);
    };
    // A game is open.
    node.set_game(Some("CUSA00001"));
    left_on("game_open").await;
    node.set_game(None);
    // Another device plays through Remote Play (a Play Room is held on one too).
    node.set_activity(json!([{"kind": "Remote Play", "title": ""}]));
    left_on("remote_play").await;
    node.set_activity(json!([]));
    // The PS4 stops answering what it is asked: not guessed about.
    node.refuse(ps4upload_ava1::gen::METHOD_APP_LIFECYCLE, 100, 1);
    left_on("left_on").await;
    assert!(!node.power_calls().iter().any(|p| p == "rest"));
}

#[tokio::test(flavor = "multi_thread")]
async fn this_devices_own_remote_play_and_play_room_keep_a_ps4_on() {
    let node = quiet_ps4().await;
    let st = state(Some(node.client.clone()));
    let a = start(st.clone()).await;
    // Its own name: another test's PS4 must not get the friend.
    let ps4 = "localhost";
    let task = json!({"addr": ps4, "repeat": "daily", "time": "02:00", "steps": [{"do": "rest"}]});
    let (_, v) = req(a, "POST", "/api/schedules", &body(task)).await;
    let id = v["id"].as_str().unwrap().to_string();
    st.rp.test_running(ps4);
    run(a, &id).await;
    assert_eq!(codes(&schedule_ran(a, &id).await), ["remote_play"]);
    crate::join::test_party_with_guest(ps4, "Mia");
    let before = schedule_task(a, &id).await["last"]["at_ms"].clone();
    tokio::time::sleep(Duration::from_millis(5)).await;
    run(a, &id).await;
    for _ in 0..400 {
        if schedule_task(a, &id).await["last"]["at_ms"] != before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let t = schedule_ran(a, &id).await;
    assert_eq!(codes(&t), ["friends_playing"], "{t}");
    assert!(!node.power_calls().iter().any(|p| p == "rest"));
}

#[tokio::test(flavor = "multi_thread")]
async fn work_on_the_ps4_is_waited_for_whoever_does_it() {
    let node = quiet_ps4().await;
    let a = start(state(Some(node.client.clone()))).await;
    let id = add(a, json!([{"do": "rest"}])).await;
    // Another device uploads, and Minion copies saves on the PS4 itself.
    node.set_activity(json!([{"kind": "Upload", "title": "A"}]));
    node.set_busy(json!({"uploads": 0, "install": 0, "extract": 0, "saves": 1}));
    run(a, &id).await;
    let still = async || {
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(schedule_task(a, &id).await["running"], true);
        assert!(!node.power_calls().iter().any(|p| p == "rest"));
    };
    still().await;
    // Another one for the same PS4 has to wait too.
    let (code, v) = req(a, "POST", &format!("/api/schedules/{id}/run"), b"").await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")));
    node.set_activity(json!([]));
    still().await;
    // A request someone made that is still being answered.
    let mine = crate::audit::Changing::begin(["127.0.0.1:9130".to_string()]);
    node.set_busy(json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0}));
    still().await;
    drop(mine);
    assert_eq!(codes(&schedule_ran(a, &id).await), ["resting"]);
    assert_eq!(node.power_calls().last().map(String::as_str), Some("rest"));
}

/// Another device holds the install lock and has not shown its install yet.
#[tokio::test(flavor = "multi_thread")]
async fn another_devices_install_keeps_a_ps4_on_from_its_start() {
    let node = quiet_ps4().await;
    let st = state(Some(node.client.clone()));
    let in_use = async || crate::automations::in_use(&st, PS4).await.unwrap();
    assert_eq!(in_use().await, None);
    node.with_devices(Some("Attic PC"));
    assert_eq!(in_use().await, Some(("busy", "Attic PC".into())));
    node.with_devices(None);
    assert_eq!(in_use().await, None);
    // Packages that wait in Minion's own queue; sending a helper does not stop those.
    let busy = json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0, "queue": 2});
    node.set_busy(busy);
    assert_eq!(in_use().await, Some(("busy", "queue on the PS4".into())));
    assert!(crate::helper_send::replaced(&st, PS4).await.busy.is_empty());
}

/// Between two items of the queue nothing runs for a moment: the PS4 is not free then.
#[tokio::test(flavor = "multi_thread")]
async fn a_queue_with_something_still_in_line_keeps_a_ps4_on() {
    let node = quiet_ps4().await;
    let mut st = state(Some(node.client.clone()));
    // The queue holds its line, as between two items: one waits and none runs.
    st.queue = Arc::new(queue::Queue::build(
        None,
        Arc::new(|_| Box::pin(async { false })),
        queue::Timing::default(),
    ));
    let a = start(st.clone()).await;
    let in_use = async || crate::automations::in_use(&st, PS4).await.unwrap();
    assert_eq!(in_use().await, None);
    let item = json!({"addr": PS4, "kind": "install", "request": {"src": "/pc/a.pkg"}});
    let (code, v) = req(a, "POST", "/api/queue", &body(item)).await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(in_use().await, Some(("busy", "queue".into())));
    // One that is paused waits for a person, and does not keep the PS4 on until they come.
    let id = v["id"].as_str().unwrap();
    let (code, _) = req(a, "POST", &format!("/api/queue/{id}/pause"), b"").await;
    assert_eq!(code, 200);
    assert_eq!(in_use().await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_one_can_be_stopped() {
    let node = quiet_ps4().await;
    let a = start(state(Some(node.client.clone()))).await;
    let id = add(a, json!([{"do": "rest"}])).await;
    let stop = format!("/api/schedules/{id}/stop");
    let (code, v) = req(a, "POST", &stop, b"").await;
    assert_eq!((code, v["stopping"].as_bool()), (200, Some(false)));
    node.set_activity(json!([{"kind": "Upload", "title": "A"}]));
    run(a, &id).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (_, v) = req(a, "POST", &stop, b"").await;
    assert_eq!(v["stopping"], true);
    assert_eq!(codes(&schedule_ran(a, &id).await), ["stopped"]);
    assert!(!node.power_calls().iter().any(|p| p == "rest"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ps4_that_is_not_paired_is_not_woken_and_nothing_else_is_tried() {
    // Not 127.0.0.1: another test's stand-in may listen there on the helper's port.
    const SILENT: &str = "127.0.0.9";
    let dir = TempDir::new("automation-wake");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st.clone()).await;
    let steps = json!([{"do": "wake"}, {"do": "run_queue"}, {"do": "rest"}]);
    let id = add_for(a, SILENT, steps).await;
    run(a, &id).await;
    let t = schedule_ran(a, &id).await;
    assert_eq!(codes(&t), ["not_paired"], "{t}");
    assert!(t["last"]["message"]
        .as_str()
        .unwrap()
        .contains("Remote Play is not paired"));
    // Without the wake: a PS4 that does not answer gets nothing on its line.
    let folder = dir.0.join("new");
    std::fs::create_dir_all(&folder).unwrap();
    old_file(
        &folder,
        "new.pkg",
        &package("UP0102-CUSA33878_00-SLUS007480000000", "gd"),
    );
    let id = add_for(
        a,
        SILENT,
        json!([{"do": "install_folder", "path": folder}, {"do": "rest"}]),
    )
    .await;
    run(a, &id).await;
    assert_eq!(
        codes(&schedule_ran(a, &id).await),
        ["no_answer", "no_answer"]
    );
    assert!(st.queue.items().is_empty());
}
