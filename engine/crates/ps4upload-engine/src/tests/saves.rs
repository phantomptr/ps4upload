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
    // Named for the app, and in the checklist somebody reads before a reset.
    assert_eq!(last["saves_missing"], json!(["CUSA00002"]), "{last}");
    assert_eq!(kept["saves_missing"], json!(["CUSA00002"]));
    let restore = std::fs::read_to_string(folder.join("RESTORE.md")).unwrap();
    assert!(
        restore.contains("Not in this backup: the saves of CUSA00002."),
        "{restore}"
    );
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

// ── What a backup shows (save_moments.rs) ───────────────────────────────

const META: &str = "/user/home/10c8cf6e/savedata_meta/user/CUSA00001";
/// 2026-12-23.
const DAY: u64 = 1_798_000_000;

fn dated(node: &TestNode, path: &str, body: Vec<u8>, at: u64) {
    node.put(path, body);
    let f = std::fs::File::options()
        .write(true)
        .open(node.local_path(path))
        .unwrap();
    f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(at))
        .unwrap();
}

fn picture(shade: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 36, image::Rgb([shade; 3])))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// The game saves: the image, its key, and what it says about the save.
fn game_saves(node: &TestNode, image: Vec<u8>, says: &str, at: u64) {
    dated(node, &format!("{SAVE}/sdimg_SAVE0"), image, at);
    dated(node, &format!("{SAVE}/SAVE0.bin"), data(96), DAY - 9000);
    let sfo = crate::library::fixture::sfo(&[("SUBTITLE", says)]);
    dated(node, &format!("{META}/SAVE0.sfo"), sfo, at);
    dated(node, &format!("{META}/SAVE0_icon0.png"), picture(9), at);
}

/// Every file under `dir`, with what is in it.
fn all_files(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    crate::saves_extra::files_under(dir)
        .into_iter()
        .map(|(n, p)| (n, std::fs::read(p).unwrap()))
        .collect()
}

async fn listed(a: SocketAddr) -> Vec<serde_json::Value> {
    let (code, v) = req(a, "GET", "/api/ps4/saves/backups?title_id=CUSA00001", b"").await;
    assert_eq!(code, 200, "{v}");
    v["backups"].as_array().unwrap().clone()
}

/// The backup in `folder` as the list has it, once its moment is there.
async fn with_moment(a: SocketAddr, folder: &str) -> serde_json::Value {
    for _ in 0..400 {
        let list = listed(a).await;
        let row = list.into_iter().find(|b| b["folder"] == folder);
        if let Some(row) = row.filter(|r| r["moment"].is_object()) {
            return row;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no moment for {folder}");
}

fn picture_url(row: &serde_json::Value) -> String {
    let esc = |v: &serde_json::Value| {
        let s = v.as_str().unwrap().bytes();
        s.map(|b| format!("%{b:02X}")).collect::<String>()
    };
    format!(
        "/api/ps4/saves/backups/picture?folder={}&name={}",
        esc(&row["folder"]),
        esc(&row["moment"]["picture"])
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_shows_the_moment_it_was_made_and_the_ps4_stays_as_it_was() {
    let node = TestNode::start().await;
    game_saves(&node, data(3000), "The Old <b>Town</b>", DAY);
    let shots = "/user/av_contents/photo/CUSA00001/1";
    dated(&node, &format!("{shots}/a.png"), picture(200), DAY - 300);
    dated(&node, &format!("{shots}/b.png"), picture(100), DAY - 90_000);
    let console = all_files(&node.local_path("/"));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/backup",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"})),
    )
    .await;
    assert_eq!((code, &v["files"]), (200, &json!(2)), "{v}");
    let folder = v["folder"].as_str().unwrap();
    let row = with_moment(a, folder).await;
    let m = &row["moment"];
    assert_eq!(m["words"], "The Old <b>Town</b>");
    assert_eq!(
        (&m["saved_at"], &m["screenshot"]),
        (&json!(DAY), &json!(true))
    );
    assert!(m["play_secs"].is_null(), "nothing was seen running: {m}");
    let (code, head, jpeg) = raw(a, "GET", &picture_url(&row), b"").await;
    assert_eq!(code, 200);
    assert!(head.contains("content-type: image/jpeg") && head.contains("nosniff"));
    let shown = image::load_from_memory(&jpeg).unwrap().to_rgb8();
    assert!(shown.get_pixel(5, 5)[0].abs_diff(200) < 8, "the near one");
    // The backup is what it always was, and nothing was written to the PS4.
    let names: Vec<String> = all_files(std::path::Path::new(folder))
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(
        names,
        ["10c8cf6e/SAVE0.bin", "10c8cf6e/sdimg_SAVE0", "backup.json"]
    );
    assert_eq!(all_files(&node.local_path("/")), console);

    // Only the pictures of listed backups are served.
    let name = m["picture"].as_str().unwrap();
    for (f, n) in [
        (folder, "backup.json"),
        (folder, "../20261208/backup.json"),
        ("/etc/CUSA00001/x", name),
        ("", name),
    ] {
        let url = picture_url(&json!({"folder": f, "moment": {"picture": n}}));
        assert_eq!(raw(a, "GET", &url, b"").await.0, 404, "{f} {n}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_never_waits_for_its_moment_nor_fails_without_one() {
    let node = TestNode::start().await;
    dated(&node, &format!("{SAVE}/sdimg_SAVE0"), data(3000), DAY);
    dated(&node, &format!("{SAVE}/SAVE0.bin"), data(96), DAY);
    // What the PS4 has beside it is broken: a folder that is a file, then files that are junk.
    node.put(META, b"x".to_vec());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st.clone()).await;
    let backup = body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"}));
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup).await;
    assert_eq!((code, &v["files"]), (200, &json!(2)), "{v}");
    std::fs::remove_file(node.local_path(META)).unwrap();
    dated(&node, &format!("{META}/SAVE0.sfo"), data(500), DAY);
    dated(&node, &format!("{META}/SAVE0_icon0.png"), data(500), DAY);

    // The PS4 answers nothing more about folders: the backup is whole, and the call returns.
    let titles = crate::saves::collect_all(&node.client, "127.0.0.1")
        .await
        .unwrap();
    let hold = node.hold_lists();
    let folder = node.scratch().join("engine/save-backups/CUSA00001/late");
    let started = std::time::Instant::now();
    let made = crate::saves::backup_titles(
        &node.client,
        "127.0.0.1",
        "CUSA00001",
        &titles,
        &folder,
        "20261209-000000",
    )
    .await
    .unwrap();
    crate::save_moments::note_later(&st, "127.0.0.1", "CUSA00001", &titles, &folder);
    assert_eq!(made, (2, 3096));
    assert!(started.elapsed() < Duration::from_secs(5));
    let list = listed(a).await;
    assert_eq!(list.len(), 2);
    drop(hold);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let list = listed(a).await;
    assert!(list.iter().all(|b| b.get("moment").is_none()), "{list:?}");
}

/// Backups with a moment and without one go through everything a backup goes through; one that is
/// put back brings its own moment with it, not that of what was played since.
#[tokio::test(flavor = "multi_thread")]
async fn moments_change_nothing_about_putting_back_copying_and_removing() {
    let node = TestNode::start().await;
    game_saves(&node, data(3000), "Chapter 1", DAY);
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let dir = node.scratch().join("engine/save-backups");
    let first = one_backup(a, &dir).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"keep": 2, "console_drive": "/mnt/usb0"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let one = with_moment(a, &first).await;
    assert_eq!(one["moment"]["words"], "Chapter 1");
    assert!(one["moment"].get("screenshot").is_none(), "the icon");

    let mut later = data(3000);
    later[0] ^= 1;
    game_saves(&node, later.clone(), "Chapter 2", DAY + 5000);
    let last = auto_pass(a).await;
    let second = last["backed_up"][0]["folder"].as_str().unwrap().to_string();
    let two = with_moment(a, &second).await;
    assert_eq!(two["moment"]["words"], "Chapter 2");
    // The copy on the drive has the backup's own files and no more.
    let there = node.local_path("/mnt/usb0/ps4upload/save-backups/CUSA00001");
    let copied = all_files(&there);
    assert!(!copied.is_empty());
    assert!(copied
        .iter()
        .all(|(n, _)| !n.contains("moment")
            && (n.ends_with("backup.json") || n.contains("/10c8cf6e/"))));

    // Chapter 1 is put back.
    node.set_game(None);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        &body(json!({"addr": "127.0.0.1", "pid": 80})),
    )
    .await;
    assert_eq!(code, 200);
    let meta = all_files(&node.local_path(META));
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/restore",
        &body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "folder": first})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["transfers"].as_array().unwrap().len(), 2, "{v}");
    let safety = v["safety_backup"].as_str().unwrap().to_string();
    for _ in 0..400 {
        if node.file(&format!("{SAVE}/sdimg_SAVE0")) == Some(data(3000)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(all_files(&node.local_path(SAVE)).len(), 2);
    assert_eq!(all_files(&node.local_path(META)), meta);
    // The copy from before it is of Chapter 2.
    let safe = with_moment(a, &safety).await;
    assert_eq!(safe["moment"]["words"], "Chapter 2");
    // What the PS4 has beside the save still says Chapter 2; the save is Chapter 1's.
    // A pass while the restore still writes the key leaves the game to the next one.
    let mut passes = Vec::new();
    let third = loop {
        let last = auto_pass(a).await;
        if let Some(folder) = last["backed_up"][0]["folder"].as_str() {
            break folder.to_string();
        }
        passes.push(last);
        assert!(passes.len() < 40, "never backed up: {passes:?}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    let three = with_moment(a, &third).await;
    assert_eq!(three["moment"], one["moment"]);

    // Two are kept: the first went, and its moment with it, and the picture is still shown.
    assert!(!std::path::Path::new(&first).exists());
    let kept = |folder: &str| {
        let f = std::path::Path::new(folder);
        let name = f.file_name().unwrap().to_str().unwrap();
        f.parent().unwrap().join(format!(".moments/{name}.json"))
    };
    assert!(!kept(&first).exists() && kept(&third).is_file());
    assert_eq!(raw(a, "GET", &picture_url(&three), b"").await.0, 200);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/saves/backups/delete",
        &body(json!({ "folder": second })),
    )
    .await;
    assert_eq!(code, 200);
    assert!(!kept(&second).exists());
}

/// A backup an older version made, put back: what the PS4 has beside the save is of later play.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_put_back_from_a_backup_without_a_moment_gets_none() {
    let node = TestNode::start().await;
    game_saves(&node, data(3000), "Chapter 1", DAY);
    let titles = crate::saves::collect_all(&node.client, "127.0.0.1")
        .await
        .unwrap();
    let dir = node.scratch().join("engine/save-backups/CUSA00001");
    let old = dir.join("20261201-000000");
    crate::saves::backup_titles(
        &node.client,
        "127.0.0.1",
        "CUSA00001",
        &titles,
        &old,
        "20261201-000000",
    )
    .await
    .unwrap();
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let backup = body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"}));
    // Not played since: the same save, as the game wrote it.
    let (_, v) = req(a, "POST", "/api/ps4/saves/backup", &backup).await;
    let folder = v["folder"].as_str().unwrap().to_string();
    let row = with_moment(a, &folder).await;
    assert_eq!(row["moment"]["words"], "Chapter 1");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/saves/backups/delete",
        &body(json!({ "folder": folder })),
    )
    .await;
    assert_eq!(code, 200);
    // Played on, and put back since (its date is the day it was put back).
    game_saves(&node, data(3000), "Chapter 2", DAY + 5000);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup).await;
    assert_eq!(code, 200, "{v}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let list = listed(a).await;
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|b| b.get("moment").is_none()), "{list:?}");
}

/// The play time is counted from the answers any window gets, once.
#[tokio::test(flavor = "multi_thread")]
async fn the_play_time_is_what_the_engine_saw() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    st.play = Arc::new(crate::play_history::PlayHistory::from_data_dir(
        st.data_dir.as_deref(),
    ));
    let a = start(st).await;
    let list = "/api/ps4/process/list?addr=127.0.0.1";
    let history = "/api/ps4/play-history?addr=127.0.0.1";
    let (code, v) = req(a, "GET", history, b"").await;
    assert_eq!(
        (code, v),
        (
            200,
            json!({"titles": [], "kept": false, "since": null, "hours": []})
        )
    );
    let total = "/api/ps4/play-history/total";
    let set = |secs: serde_json::Value| {
        body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "secs": secs}))
    };
    let (code, v) = req(a, "POST", total, &set(json!(5))).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("not_seen")));
    let started = std::time::Instant::now();
    // Three devices at once, for a while.
    for _ in 0..12 {
        let looks = (0..3).map(|_| req(a, "GET", list, b""));
        for (code, v) in futures_util::future::join_all(looks).await {
            assert_eq!((code, &v["ok"]), (200, &json!(true)));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let took = started.elapsed().as_secs();
    let (_, v) = req(a, "GET", history, b"").await;
    let t = &v["titles"][0];
    assert_eq!(t["title_id"], "CUSA00001");
    let secs = t["secs"].as_u64().unwrap();
    assert!((1..=took).contains(&secs), "{secs} of {took}");
    let hour = &v["hours"][0];
    assert_eq!(hour["at"].as_u64().unwrap() % 3600, 0);
    assert!(hour["secs"]["CUSA00001"].is_u64() && v["since"].is_u64());
    let last_year = format!("{history}&to=1700000000");
    assert_eq!(req(a, "GET", &last_year, b"").await.1["titles"], json!([]));
    // The whole time set by hand, and back to what was counted.
    let (_, v) = req(a, "GET", history, b"").await;
    assert_eq!(
        (&v["kept"], &v["titles"][0]["chosen"]),
        (&json!(true), &json!(false))
    );
    let (code, v) = req(a, "POST", total, &set(json!(360_000))).await;
    assert_eq!((code, &v["chosen"]), (200, &json!(true)), "{v}");
    let (_, v) = req(a, "GET", history, b"").await;
    assert!(v["titles"][0]["total_secs"].as_u64().unwrap() >= 360_000);
    assert!(v["titles"][0]["secs"].as_u64().unwrap() < 360_000);
    let (code, v) = req(a, "POST", total, &set(json!(null))).await;
    assert_eq!((code, &v["chosen"]), (200, &json!(false)), "{v}");
    assert!(v["total_secs"].as_u64().unwrap() < 360_000);
    let bad_id = body(json!({"addr": "127.0.0.1", "title_id": "../x"}));
    assert_eq!(req(a, "POST", total, &bad_id).await.0, 400);
    let too_long = set(json!(360_000_001));
    assert_eq!(req(a, "POST", total, &too_long).await.0, 400);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/play-history/reset",
        &body(json!({"addr": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(req(a, "GET", history, b"").await.1["since"], json!(null));
}

/// A backup that was cut short is the newest folder of its game: a restore takes the whole one
/// before it, and says which it took.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_never_takes_a_backup_that_was_cut_short() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{SAVE}/SAVE0.bin"), data(96));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let dest = node.scratch().join("backups");
    let ask = json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "dest": dest});
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &body(ask)).await;
    assert_eq!(code, 200, "{v}");
    let whole = v["folder"].clone();
    let game = dest.join("CUSA00001");
    let cut = game.join(format!(
        "{}x",
        whole.as_str().unwrap().rsplit(['/', '\\']).next().unwrap()
    ));
    std::fs::create_dir_all(cut.join("10c8cf6e")).unwrap();
    std::fs::write(cut.join("10c8cf6e/sdimg_SAVE0"), data(10)).unwrap();
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(4000));

    let restore = |folder: &std::path::Path| {
        body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001", "folder": folder}))
    };
    let (code, v) = req(a, "POST", "/api/ps4/saves/restore", &restore(&cut)).await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("wrong_title")));
    let (code, v) = req(a, "POST", "/api/ps4/saves/restore", &restore(&game)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["folder"], whole, "{v}");
    for id in v["transfers"].as_array().unwrap() {
        wait_for(a, id.as_str().unwrap(), |t| t["state"] == "done").await;
    }
    assert_eq!(node.file(&format!("{SAVE}/sdimg_SAVE0")), Some(data(3000)));
}

/// What the PS4 can't read (a failing drive) is never left out of a backup without a word. The list on
/// the screen goes on with the other games.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_save_fails_the_backup_and_not_the_list() {
    let node = TestNode::start().await;
    let other = SAVE.replace("CUSA00001", "CUSA00002");
    for at in [SAVE, &other] {
        for s in ["SAVE0", "SAVE1"] {
            node.put(&format!("{at}/sdimg_{s}"), data(3000));
            node.put(&format!("{at}/{s}.bin"), data(96));
        }
    }
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let shown = async || {
        let (code, v) = req(a, "GET", "/api/ps4/saves?addr=127.0.0.1", b"").await;
        assert_eq!(code, 200, "{v}");
        let titles = v["titles"].as_array().unwrap();
        titles
            .iter()
            .map(|t| t["title_id"].to_string())
            .collect::<Vec<_>>()
    };
    let backup = body(json!({"addr": "127.0.0.1", "title_id": "CUSA00001"}));
    // One save, both of its files.
    node.damage(&format!("{SAVE}/sdimg_SAVE1"));
    node.damage(&format!("{SAVE}/SAVE1.bin"));
    assert_eq!(shown().await.len(), 2);
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup).await;
    assert_ne!(code, 200, "{v}");
    // All of the game.
    node.damage(SAVE);
    assert_eq!(shown().await, ["\"CUSA00002\""]);
    let (code, v) = req(a, "POST", "/api/ps4/saves/backup", &backup).await;
    assert_ne!(code, 200, "{v}");
    assert!(crate::saves::collect_all(&node.client, "127.0.0.1")
        .await
        .is_err());
    // An automatic run: the damaged game says so in its row, the other one is backed up.
    req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"dir": node.scratch().join("b"), "add_console": "127.0.0.1"})),
    )
    .await;
    let last = auto_pass(a).await;
    assert!(last["error"].is_null(), "{last}");
    assert_eq!(last["backed_up"].as_array().unwrap().len(), 1, "{last}");
    assert_eq!(last["backed_up"][0]["title_id"], "CUSA00002", "{last}");
    assert_eq!(last["waiting"][0]["title_id"], "CUSA00001", "{last}");
    assert_eq!(last["waiting"][0]["why"], "unreadable", "{last}");
}

/// A backup whose task ends in the middle of a file (Cancel) leaves no folder that looks like one.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_that_is_dropped_leaves_nothing() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(64 << 20));
    node.put(&format!("{SAVE}/SAVE0.bin"), data(96));
    let titles = crate::saves::collect_all(&node.client, "127.0.0.1")
        .await
        .unwrap();
    let folder = node.scratch().join("b/CUSA00001/20261208-000000");
    let p = crate::saves::Progress::default();
    let begun = async {
        while p.bytes_done.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(folder.is_dir());
    };
    tokio::select! {
        _ = crate::saves::backup_titles_counted(
            &node.client, "127.0.0.1", "CUSA00001", &titles, &folder, "20261208-000000", Some(&p),
        ) => panic!("it was not cut"),
        () = begun => {}
    }
    assert!(!folder.exists());
}

/// A backed-up folder that was emptied on the PS4: no zip of nothing takes the place of the last
/// one that holds something.
#[tokio::test(flavor = "multi_thread")]
async fn an_emptied_folder_pushes_out_no_backup() {
    let node = TestNode::start().await;
    node.put(&format!("{SAVE}/sdimg_SAVE0"), data(3000));
    node.put(&format!("{SAVE}/SAVE0.bin"), data(96));
    node.put("/data/emu/saves/a.srm", data(500));
    let a = start(state(Some(node.client.clone()))).await;
    let dir = node.scratch().join("backups");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"folders": ["/data/emu/saves"], "console_drive": "/mnt/usb0"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    one_backup(a, &dir).await;
    let zips = || {
        let mut all = all_files(&dir.join("Folders"));
        all.extend(all_files(
            &node.local_path("/mnt/usb0/ps4upload/save-backups/Folders"),
        ));
        all
    };
    let first = zips();
    assert_eq!(first.len(), 2, "here and on the drive");
    std::fs::remove_file(node.local_path("/data/emu/saves/a.srm")).unwrap();
    auto_pass(a).await;
    assert!(zips() == first);
    let (_, v) = req(a, "GET", "/api/ps4/saves/auto/runs", b"").await;
    let row = &v["run"]["items"][0];
    assert_eq!(
        (&row["kind"], &row["step"]),
        (&json!("folder"), &json!("skipped")),
        "{v}"
    );
}

/// A year shows games that are gone by now, and may be looked at while the PS4 is off.
#[tokio::test(flavor = "multi_thread")]
async fn a_games_pictures_stay_when_they_are_gone_from_the_ps4() {
    let node = TestNode::start().await;
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine"));
    let a = start(st).await;
    let png = |what: &str| format!("\u{89}PNG {what}").into_bytes();
    let meta = "/user/appmeta/CUSA00001";
    node.put(&format!("{meta}/icon0.png"), png("icon"));
    node.put(&format!("{meta}/pic1.png"), png("back"));
    node.put("/user/appmeta/external/CUSA00002/icon0.png", png("two"));
    let icon = |id: &str| format!("/api/ps4/games/icon?addr=127.0.0.1&title_id={id}");
    let back = |id: &str| format!("{}&kind=back", icon(id));
    let get = |path: String| async move {
        let (code, _, body) = raw(a, "GET", &path, b"").await;
        (code, body)
    };
    for _ in 0..2 {
        assert_eq!(get(icon("CUSA00001")).await, (200, png("icon")));
        assert_eq!(get(back("CUSA00001")).await, (200, png("back")));
        // The second time round the PS4 has neither.
        let _ = std::fs::remove_dir_all(node.local_path(meta));
    }
    // A game without a large picture is not given its icon instead.
    assert_eq!(get(icon("CUSA00002")).await, (200, png("two")));
    assert_eq!(get(back("CUSA00002")).await.0, 404);
}
