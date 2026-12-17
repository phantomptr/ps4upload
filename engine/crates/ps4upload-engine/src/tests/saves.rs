//! Save backups: when a game closes, and the names and removal of the ones kept.

use super::*;

const SAVE: &str = "/user/home/10c8cf6e/savedata/CUSA00001";

async fn one_backup(a: SocketAddr, dir: &std::path::Path) -> String {
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": dir, "keep": 1, "add_console": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let last = auto_pass(a).await;
    last["backed_up"][0]["folder"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_that_closes_has_its_saves_backed_up() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{SAVE}/SAVE0.bin"), data(96));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("backups");
    one_backup(a, &dir).await;
    let before = auto_state(a).await["consoles"][0]["last_pass_ms"]
        .as_u64()
        .unwrap();
    // On, and only for a game that closes: the next check by time is a week away.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"enabled": true, "when_seen": false, "interval_minutes": 10080})),
    )
    .await;
    assert_eq!((code, &v["settings"]["when_closed"]), (200, &json!(true)));
    // The game runs on, and writes its save: nothing yet.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(4000));
    let v = auto_state(a).await;
    assert_eq!(
        v["consoles"][0]["last_pass_ms"].as_u64(),
        Some(before),
        "{v}"
    );
    // It closes.
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        &body(json!({"addr": "127.0.0.1", "pid": 80})),
    )
    .await;
    assert_eq!(code, 200);
    let last = auto_pass_after(a, before).await;
    assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
    // Once.
    let at = last["at_ms"].as_u64();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let v = auto_state(a).await;
    assert_eq!(v["consoles"][0]["last_pass_ms"].as_u64(), at, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_can_be_named_and_removed_and_nothing_else_can() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{SAVE}/SAVE0.bin"), data(96));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("backups");
    let folder = one_backup(a, &dir).await;
    let name = |f: &str, n: &str| body(json!({"folder": f, "name": n}));
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backups/name",
        &name(&folder, "  Before the\nboss "),
    )
    .await;
    assert_eq!((code, &v["name"]), (200, &json!("Before theboss")), "{v}");
    let list = || async {
        let (_, v) = req(a, "GET", "/api/ps4/saves/backups?title_id=CUSA00001", b"").await;
        v["backups"].as_array().unwrap().clone()
    };
    assert_eq!(list().await[0]["name"], "Before theboss");
    // It stays when a newer one comes, past what is kept.
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(3001));
    auto_pass(a).await;
    assert_eq!(list().await.len(), 2);
    let (code, v) = req(a, "POST", "/api/ps4/saves/backups/name", &name(&folder, "")).await;
    assert_eq!((code, &v["name"]), (200, &serde_json::Value::Null));

    // Only a backup of the list: not its game's folder, not another one, not one spelled
    // another way.
    let other = node.scratch().join("other").join("CUSA00001").join("x");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("backup.json"), "{}").unwrap();
    let title = dir.join("CUSA00001");
    for bad in [
        title.display().to_string(),
        other.display().to_string(),
        format!("{}/../CUSA00001", title.display()),
        format!("{folder}/10c8cf6e"),
        String::new(),
    ] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/saves/backups/delete",
            &body(json!({ "folder": bad })),
        )
        .await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (404, Some("not_found")),
            "{bad}"
        );
    }
    assert!(other.join("backup.json").is_file());
    assert_eq!(list().await.len(), 2);

    let del = body(json!({ "folder": folder }));
    let (code, v) = req(a, "POST", "/api/ps4/saves/backups/delete", &del).await;
    assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
    assert!(!std::path::Path::new(&folder).exists());
    assert_eq!(list().await.len(), 1);
    let (code, _) = req(a, "POST", "/api/ps4/saves/backups/delete", &del).await;
    assert_eq!(code, 404);
}

/// The game of a room's card: what runs on the PS4, by the name it has there.
#[tokio::test(flavor = "multi_thread")]
async fn the_game_that_runs_is_known_by_its_name() {
    let node = TestNode::start().await;
    let dir = TempDir::new("running-title");
    let (app_db, _) = crate::games::tests::fixture(&dir.0);
    rusqlite::Connection::open(&app_db)
        .unwrap()
        .execute_batch(
            "UPDATE tbl_appbrowse_0281595758 SET titleId='CUSA00001' WHERE titleId='CUSA07211'",
        )
        .unwrap();
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.join("engine"));
    let title = crate::room_env::running_title(&st, "127.0.0.1").await;
    assert_eq!(
        title,
        Some(("CUSA00001".into(), "FINAL FANTASY VII REMAKE".into()))
    );
}

/// One game's saves that cannot be read cost the others nothing: they are said to be left out.
/// (Part of console_tools.rs's backup test: a PS4 has one such backup at a time.)
#[cfg(unix)]
pub(super) async fn a_console_backup_goes_on_past_saves_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let node = TestNode::start().await;
    let bad = "/user/home/10c8cf6e/savedata/CUSA00002/sdimg_SAVE0";
    for (p, n) in [
        (format!("{SAVE}/sdimg_SAVE0"), 3000),
        (format!("{SAVE}/SAVE0.bin"), 96),
        (bad.to_string(), 100),
    ] {
        node.put(&p, data(n));
    }
    std::fs::set_permissions(node.local_path(bad), std::fs::Permissions::from_mode(0o000)).unwrap();
    let dir = TempDir::new("console-backup-bad");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, v) = req(a, "POST", "/api/ps4/backup", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 202, "{v}");
    let mut last = v;
    for _ in 0..200 {
        let id = last["id"].as_str().unwrap().to_string();
        last = req(a, "GET", &format!("/api/ps4/backup/{id}"), b"").await.1;
        if last["state"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(last["state"], "done", "{last}");
    assert!(
        last["skipped"]
            .as_array()
            .unwrap()
            .contains(&json!("saves of CUSA00002")),
        "{last}"
    );
    let folder = std::path::PathBuf::from(last["folder"].as_str().unwrap());
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.join("backup.json")).unwrap()).unwrap();
    assert_eq!(kept["saves_titles"], json!(["CUSA00001"]));
    assert!(folder.join("saves/CUSA00001").is_dir());
}

/// A save put into the same user's save of another version: the save there is kept first, only
/// that user's is touched, and nothing happens without a save to put it into.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_goes_into_another_version_of_the_game() {
    let node = TestNode::start().await;
    let at = |user: &str, tid: &str, f: &str| format!("/user/home/{user}/savedata/{tid}/{f}");
    let (me, other) = ("10c8cf6e", "10c8cf6f");
    let (disc, digital) = ("CUSA00881", "CUSA00882");
    node.put(&at(me, disc, "sdimg_SAVE0"), data(3000));
    node.put(&at(me, disc, "SAVE0.bin"), data(96));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let ask =
        || body(json!({"addr": "127.0.0.1", "user": me, "title_id": disc, "to_title": digital}));
    let (code, v) = req(a, "POST", "/api/ps4/saves/convert", &ask()).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("no_target_save")),
        "{v}"
    );

    for user in [me, other] {
        node.put(&at(user, digital, "sdimg_SAVE0"), b"old image".to_vec());
        node.put(&at(user, digital, "SAVE0.bin"), b"old key".to_vec());
    }
    let (code, v) = req(a, "POST", "/api/ps4/saves/convert", &ask()).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["users"], json!([me]), "{v}");
    for id in v["transfers"].as_array().unwrap() {
        wait_for(a, id.as_str().unwrap(), |t| t["state"] == "done").await;
    }
    assert_eq!(
        node.file(&at(me, digital, "sdimg_SAVE0")).unwrap(),
        data(3000)
    );
    assert_eq!(node.file(&at(me, digital, "SAVE0.bin")).unwrap(), data(96));
    // The other user's save, and the one it came from, are as they were.
    assert_eq!(
        node.file(&at(other, digital, "sdimg_SAVE0")).unwrap(),
        b"old image"
    );
    assert_eq!(node.file(&at(me, disc, "sdimg_SAVE0")).unwrap(), data(3000));
    let kept = std::path::PathBuf::from(v["safety_backup"].as_str().unwrap());
    assert_eq!(
        std::fs::read(kept.join(me).join("sdimg_SAVE0")).unwrap(),
        b"old image"
    );
}
