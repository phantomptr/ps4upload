//! The Collection's routes: folders of made-up packages on this computer and a stand-in PS4 with
//! a games list.

use super::*;
use crate::library::fixture;

/// A home screen database with RE2 at 01.04 and one game that has no package here.
fn app_db(dir: &std::path::Path) -> Vec<u8> {
    let path = dir.join("app.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE tbl_appbrowse_0281595758 (titleId TEXT NOT NULL PRIMARY KEY, titleName TEXT, \
           metaDataPath TEXT, uiCategory TEXT, contentSize INT, installDate DATETIME, folderInfo TEXT, \
           hddLocation INT);
         CREATE TABLE tbl_appinfo (titleId TEXT, key TEXT, val TEXT);
         INSERT INTO tbl_appbrowse_0281595758 VALUES
           ('CUSA33878','Resident Evil 2','/user/appmeta/CUSA33878','game',1000,'2026-01-15 08:12:34.710',NULL,0),
           ('CUSA07211','Only On The PS4','/user/appmeta/CUSA07211','game',2000,'2026-01-14 08:12:34.710',NULL,0);
         INSERT INTO tbl_appinfo VALUES ('CUSA33878','APP_VER','01.04'),('CUSA07211','APP_VER','01.03');",
    )
    .unwrap();
    drop(db);
    std::fs::read(&path).unwrap()
}

fn update(version: &str) -> fixture::Pkg<'static> {
    fixture::Pkg {
        flags: 0x0040_0000,
        sfo: fixture::sfo(&[
            ("TITLE", "Resident Evil 2"),
            ("TITLE_ID", "CUSA33878"),
            ("APP_VER", version),
            ("CATEGORY", "gp"),
        ]),
        icon: None,
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_collection_groups_compares_and_tidies() {
    let node = TestNode::start().await;
    let work = TempDir::new("collection");
    node.put(crate::games::APP_DB, app_db(&work.0));
    node.put(
        "/user/appmeta/CUSA07211/icon0.png",
        b"\x89PNG\r\n\x1a\nps4 icon".to_vec(),
    );
    let a_dir = work.0.join("a");
    let b_dir = work.0.join("b");
    let game = fixture::write(&a_dir, "re2.pkg", &fixture::Pkg::default());
    let copy = fixture::write(&b_dir, "re2 (copy).pkg", &fixture::Pkg::default());
    let old = fixture::write(&a_dir, "re2-u2.pkg", &update("01.02"));
    let new = fixture::write(&b_dir, "re2-u9.pkg", &update("01.09"));
    let data = work.0.join("data");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(data.clone());
    let a = start(st).await;

    // Settings: a relative folder is refused; the folders are kept; online covers off.
    let (code, v) = req(
        a,
        "PUT",
        "/api/collection/settings",
        br#"{"folders":["games"]}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let body = json!({
        "folders": [a_dir.display().to_string(), b_dir.display().to_string(), work.0.join("gone").display().to_string()],
        "online_covers": false,
    });
    let (code, v) = req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/collection/settings", b"").await;
    assert_eq!(v["folders"].as_array().unwrap().len(), 3);
    assert_eq!(v["online_covers"], false);
    assert!(v["trash"].is_boolean());

    // Without a PS4: grouped, nothing compared.
    let (code, v) = req(a, "GET", "/api/collection/library", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["ps4"], false);
    assert_eq!(v["missing_folders"].as_array().unwrap().len(), 1);
    let titles = v["titles"].as_array().unwrap();
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0]["state"], "unknown");
    assert_eq!(titles[0]["copies"].as_array().unwrap().len(), 4);

    // With the PS4.
    let (code, v) = req(a, "GET", "/api/collection/library?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["ps4"], true, "{v}");
    let titles = v["titles"].as_array().unwrap();
    assert_eq!(titles.len(), 2, "{v}");
    let re2 = titles
        .iter()
        .find(|t| t["title_id"] == "CUSA33878")
        .unwrap();
    assert_eq!(re2["state"], "update_available");
    assert_eq!(re2["installed"]["version"], "01.04");
    assert_eq!(re2["newest_version"], "01.09");
    assert_eq!(re2["install_next"], json!([new.display().to_string()]));
    assert_eq!(re2["merge"]["update"], new.display().to_string());
    let copies = re2["copies"].as_array().unwrap();
    let by = |p: &std::path::Path| {
        copies
            .iter()
            .find(|c| c["path"] == p.display().to_string())
            .unwrap()
            .clone()
    };
    assert_eq!(by(&copy)["extra"], "same");
    assert_eq!(by(&copy)["kept"], game.display().to_string());
    assert_eq!(by(&old)["extra"], "older");
    assert_eq!(by(&new)["on_ps4"], "newer");
    assert_eq!(by(&game)["origin"], "folder");
    assert_eq!(v["totals"]["on_ps4_only"], 1);
    assert_eq!(v["totals"]["update_available"], 1);
    let only = titles
        .iter()
        .find(|t| t["title_id"] == "CUSA07211")
        .unwrap();
    assert_eq!(only["state"], "on_ps4_only");

    // One title; an unknown one is 404.
    let (code, v) = req(
        a,
        "GET",
        "/api/collection/games/cusa33878?addr=127.0.0.1",
        b"",
    )
    .await;
    assert_eq!(
        (code, v["name"].as_str()),
        (200, Some("Resident Evil 2")),
        "{v}"
    );
    let (code, _) = req(a, "GET", "/api/collection/games/CUSA99999", b"").await;
    assert_eq!(code, 404);

    // Covers: the package's icon, the PS4's, none; a bad ID is refused.
    let (code, head, body) = raw(a, "GET", "/api/collection/games/CUSA33878/cover", b"").await;
    assert_eq!(code, 200);
    assert!(head.contains("content-type: image/png"));
    assert_eq!(body, fixture::ICON);
    let (code, _, body) = raw(
        a,
        "GET",
        "/api/collection/games/CUSA07211/cover?addr=127.0.0.1",
        b"",
    )
    .await;
    assert_eq!((code, body), (200, b"\x89PNG\r\n\x1a\nps4 icon".to_vec()));
    let (code, _) = req(a, "GET", "/api/collection/games/CUSA07211/cover", b"").await;
    assert_eq!(code, 404);
    let (code, _) = req(a, "GET", "/api/collection/games/x/cover", b"").await;
    assert_eq!(code, 400);

    // Export.
    let (code, head, body) = raw(
        a,
        "GET",
        "/api/collection/export?format=csv&addr=127.0.0.1",
        b"",
    )
    .await;
    assert_eq!(code, 200);
    assert!(head.contains("text/csv"), "{head}");
    assert!(head.contains("ps4-games.csv"), "{head}");
    let csv = String::from_utf8(body).unwrap();
    assert_eq!(csv.lines().count(), 3, "{csv}");
    assert!(
        csv.contains("CUSA07211,Only On The PS4,on_ps4_only,01.03"),
        "{csv}"
    );
    let (code, v) = req(a, "GET", "/api/collection/export?format=json", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["titles"].as_array().unwrap().len(), 1);
    let (code, _) = req(a, "GET", "/api/collection/export?format=xml", b"").await;
    assert_eq!(code, 400);

    let (code, _, body) = raw(a, "GET", "/api/collection/export?format=md", b"").await;
    assert_eq!(code, 200);
    assert!(String::from_utf8(body)
        .unwrap()
        .contains("| Resident Evil 2 | CUSA33878 |"));

    // A copy checked: only one in the collection.
    let (code, _) = req(
        a,
        "POST",
        "/api/collection/check",
        br#"{"paths":["/not/in/it.pkg"]}"#,
    )
    .await;
    assert_eq!(code, 404);
    let ask = json!({ "paths": [game.display().to_string()] });
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/check",
        ask.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["path"] == game.display().to_string()));

    // Extra copies: listed; only those can go, never the copy kept.
    let (code, v) = req(a, "GET", "/api/collection/extras", b"").await;
    assert_eq!(code, 200, "{v}");
    let sets = v["sets"].as_array().unwrap();
    assert_eq!(sets.len(), 2, "{v}");
    assert_eq!(sets[0]["reason"], "same");
    assert_eq!(sets[1]["reason"], "older");
    assert!(v["same_bytes"].as_u64().unwrap() > 0);
    let ask = json!({
        "paths": [copy.display().to_string(), game.display().to_string(), "/not/in/it.pkg"],
        "for_good": true,
    });
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/extras/remove",
        ask.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["mode"], "delete");
    assert_eq!(v["removed"], json!([copy.display().to_string()]));
    assert_eq!(v["failed"].as_array().unwrap().len(), 2);
    assert!(!copy.exists() && game.exists());
    // Any copy can go through copies/remove, but only a copy.
    let ask = json!({
        "paths": [old.display().to_string(), "/not/in/it.pkg"],
        "for_good": true,
    });
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/copies/remove",
        ask.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["removed"], json!([old.display().to_string()]));
    assert!(!old.exists());
    let (code, _) = req(
        a,
        "POST",
        "/api/collection/extras/remove",
        br#"{"paths":[]}"#,
    )
    .await;
    assert_eq!(code, 400);
}

/// A copy a job uses, or waits to, stays where it is and keeps its name: for "extra copies" and
/// Library's Rename as for removing any copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_in_the_queue_is_neither_removed_nor_renamed() {
    let work = TempDir::new("collection-used");
    let dir = work.0.join("games");
    fixture::write(&dir.join("a"), "re2.pkg", &fixture::Pkg::default());
    fixture::write(&dir.join("b"), "re2 b.pkg", &fixture::Pkg::default());
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st.clone()).await;
    let folders = json!({ "folders": [dir] });
    let (code, _) = req(a, "PUT", "/api/collection/settings", &body(folders)).await;
    assert_eq!(code, 200);
    let (_, v) = req(a, "GET", "/api/collection/extras", b"").await;
    let extra = v["sets"][0]["extra"][0]["path"].as_str().unwrap();
    let job = json!({"addr": "192.0.2.10", "kind": "install", "paused": true,
                     "request": {"src": extra}});
    let (code, v) = req(a, "POST", "/api/queue", &body(job)).await;
    assert_eq!(code, 201, "{v}");
    let gone = json!({"paths": [extra], "for_good": true});
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/extras/remove",
        &body(gone.clone()),
    )
    .await;
    assert_eq!((code, &v["removed"]), (200, &json!([])), "{v}");
    assert!(std::path::Path::new(extra).is_file());
    let name = json!({"paths": [extra], "apply": true, "folders": true});
    let (_, v) = req(a, "POST", "/api/library/rename", &body(name)).await;
    assert_eq!(v["items"][0]["state"], "in_use", "{v}");
    assert!(std::path::Path::new(extra).is_file());
    // So does one in a folder that waits to be sent.
    let id = st.queue.items()[0].id.clone();
    req(a, "POST", &format!("/api/queue/{id}/remove"), b"{}").await;
    let folder = std::path::Path::new(extra).parent().unwrap();
    let job = json!({"addr": "192.0.2.10", "kind": "upload", "paused": true,
                     "request": {"src": folder, "dest": "/data"}});
    let (code, v) = req(a, "POST", "/api/queue", &body(job)).await;
    assert_eq!(code, 201, "{v}");
    let remove = "/api/collection/extras/remove";
    let (_, v) = req(a, "POST", remove, &body(gone.clone())).await;
    assert_eq!(v["removed"], json!([]), "{v}");
    assert!(std::path::Path::new(extra).is_file());
    // Out of the queue, it goes.
    let id = st.queue.items()[0].id.clone();
    req(a, "POST", &format!("/api/queue/{id}/remove"), b"{}").await;
    let (_, v) = req(a, "POST", "/api/collection/extras/remove", &body(gone)).await;
    assert_eq!(v["removed"], json!([extra]), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_same_copy_that_changed_is_not_removed() {
    let work = TempDir::new("collection-changed");
    let a_dir = work.0.join("a");
    let b_dir = work.0.join("b");
    fixture::write(&a_dir, "re2.pkg", &fixture::Pkg::default());
    let copy = fixture::write(&b_dir, "re2.pkg", &fixture::Pkg::default());
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let body = json!({ "folders": [a_dir.display().to_string(), b_dir.display().to_string()] });
    req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    // Same content ID, version and size, but its header differs: not the same file.
    let mut bytes = std::fs::read(&copy).unwrap();
    bytes[0x100] ^= 0xFF;
    std::fs::write(&copy, bytes).unwrap();
    let ask = json!({ "paths": [copy.display().to_string()], "for_good": true });
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/extras/remove",
        ask.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["removed"].as_array().unwrap().is_empty(), "{v}");
    assert!(v["failed"][0]["why"]
        .as_str()
        .unwrap()
        .contains("not the same file"));
    assert!(copy.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_network_source_folder_that_does_not_answer_is_named() {
    let work = TempDir::new("collection-remote");
    fixture::write(&work.0.join("a"), "re2.pkg", &fixture::Pkg::default());
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let body = json!({
        "folders": [work.0.join("a").display().to_string(), "remote://no-such-source/games"],
    });
    let (code, v) = req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = req(a, "GET", "/api/collection/library", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        v["titles"].as_array().unwrap().len(),
        1,
        "the folder here still counts"
    );
    assert_eq!(
        v["source_errors"][0]["folder"], "remote://no-such-source/games",
        "{v}"
    );
    assert!(v["source_errors"][0]["why"]
        .as_str()
        .is_some_and(|w| !w.is_empty()));
}

/// An NFS source as a watched folder: its packages are in the Collection, and a game page's
/// Rename of them follows the source's rules (refused while renaming is off, never over a file).
#[tokio::test(flavor = "multi_thread")]
async fn an_nfs_source_is_watched_and_its_packages_renamed_only_when_allowed() {
    let pkg = fixture::bytes(&fixture::Pkg::default());
    crate::sources::pool::testing::install_global(&[("/coll-nfs/games/re2.pkg", pkg.as_slice())]);
    let work = TempDir::new("collection-nfs");
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let form = |allow: bool| {
        json!({ "source": {"name": "Linux box", "protocol": "nfs", "host": "192.0.2.30",
                           "share": "/srv", "user": "1000:1000", "allow_rename": allow} })
    };
    let (code, v) = req(
        a,
        "POST",
        "/api/sources",
        form(false).to_string().as_bytes(),
    )
    .await;
    assert_eq!((code, v["protocol"].as_str()), (200, Some("nfs")), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let folder = format!("remote://{id}/coll-nfs/games");
    let body = json!({ "folders": [folder], "online_covers": false });
    let (code, v) = req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = req(a, "GET", "/api/collection/library", b"").await;
    assert_eq!(code, 200, "{v}");
    let copy = v["titles"][0]["copies"][0]["path"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(copy, format!("{folder}/re2.pkg"), "{v}");

    // The game page's Rename is Library's: off for this source until allowed.
    let ask = json!({ "paths": [copy], "apply": true }).to_string();
    let (_, v) = req(a, "POST", "/api/library/rename", ask.as_bytes()).await;
    assert_eq!(v["items"][0]["state"], "not_allowed", "{v}");
    let (code, _) = req(
        a,
        "PUT",
        &format!("/api/sources/{id}"),
        form(true).to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200);
    let (_, v) = req(a, "POST", "/api/library/rename", ask.as_bytes()).await;
    assert_eq!(v["items"][0]["state"], "renamed", "{v}");
    let (_, v) = req(a, "GET", "/api/collection/library", b"").await;
    assert!(
        v["titles"][0]["copies"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("[Game].pkg"),
        "{v}"
    );
}

/// A copy on a saved server: deleted there only for good, only when nothing uses it, and never a
/// file outside the watched folders.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_on_a_server_is_deleted_there() {
    let pkg = fixture::bytes(&fixture::Pkg::default());
    crate::sources::pool::testing::install_global(&[
        ("/coll-del/games/re2.pkg", pkg.as_slice()),
        ("/coll-del/other/re2.pkg", pkg.as_slice()),
    ]);
    let work = TempDir::new("collection-del");
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let form = json!({ "source": {"name": "NAS", "protocol": "nfs", "host": "192.0.2.31",
                                  "share": "/srv", "user": "1000:1000"} });
    let (code, v) = req(a, "POST", "/api/sources", form.to_string().as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let folder = format!("remote://{id}/coll-del/games");
    let body = json!({ "folders": [folder], "online_covers": false });
    req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    let copy = format!("{folder}/re2.pkg");
    let outside = format!("remote://{id}/coll-del/other/re2.pkg");
    let ask = |paths: &[&String], for_good: bool| {
        json!({ "paths": paths, "for_good": for_good }).to_string()
    };
    let route = "/api/collection/copies/remove";
    // No trash on a server: said, nothing done. (A computer without one is refused before that.)
    let (code, v) = req(a, "POST", route, ask(&[&copy], false).as_bytes()).await;
    if code == 200 {
        assert_eq!(v["failed"][0]["code"], "needs_for_good", "{v}");
    }
    let (_, v) = req(a, "POST", route, ask(&[&outside], true).as_bytes()).await;
    assert_eq!(v["removed"], json!([]), "{v}");
    let (code, v) = req(a, "POST", route, ask(&[&copy], true).as_bytes()).await;
    assert_eq!((code, &v["removed"]), (200, &json!([copy])), "{v}");
    assert_eq!(v["freed"], pkg.len(), "{v}");
    let (_, v) = req(a, "GET", "/api/collection/library", b"").await;
    assert_eq!(v["titles"], json!([]), "{v}");
    let (_, v) = req(a, "POST", route, ask(&[&copy], true).as_bytes()).await;
    assert_eq!(v["failed"][0]["code"], "gone", "{v}");
}

/// A game folder in a watched folder goes whole, but never a watched folder, one that holds
/// another copy, or a folder that is not a copy; a link in it is not followed.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_folder_is_deleted_whole() {
    let work = TempDir::new("collection-folder");
    let root = work.0.join("games");
    let game = |name: &str| {
        let dir = root.join(name);
        super::fpkg::game_folder(&dir, "gd", "01.00", &[("eboot.bin", b"x".to_vec())]);
        dir
    };
    let plain = game("Plain");
    let holder = game("Holder");
    fixture::write(&holder.join("more"), "re2.pkg", &fixture::Pkg::default());
    let outside = work.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), b"x").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, plain.join("link")).unwrap();
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let body = json!({ "folders": [root.display().to_string()], "online_covers": false });
    req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    let ask = json!({
        "paths": [plain.display().to_string(), holder.display().to_string(),
                  root.display().to_string(), outside.display().to_string()],
        "for_good": true,
    });
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/copies/remove",
        ask.to_string().as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["removed"], json!([plain.display().to_string()]), "{v}");
    assert_eq!(v["failed"].as_array().unwrap().len(), 3, "{v}");
    assert_eq!(v["failed"][0]["code"], "holds_others", "{v}");
    assert!(!plain.exists() && holder.exists() && outside.join("keep.txt").exists());
}

/// Rename… on a copy: the name Organize gives it is offered, the file keeps its extension and
/// its folder, a taken name (in any letter case) is refused and nothing is replaced, a bad name
/// is refused, and a game folder gets a new folder name.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_renamed_where_it_is_and_never_over_another_file() {
    let work = TempDir::new("collection-rename");
    let root = work.0.join("games");
    let pkg = fixture::write(&root.join("a"), "dl_8231.pkg", &fixture::Pkg::default());
    std::fs::write(root.join("a/Taken.pkg"), b"someone else's").unwrap();
    let folder = root.join("Game");
    super::fpkg::game_folder(&folder, "gd", "01.00", &[("eboot.bin", b"x".to_vec())]);
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let body = json!({ "folders": [root.display().to_string()], "online_covers": false });
    req(
        a,
        "PUT",
        "/api/collection/settings",
        body.to_string().as_bytes(),
    )
    .await;
    let path = pkg.display().to_string();
    let enc = |s: &str| {
        s.replace('%', "%25")
            .replace(' ', "%20")
            .replace('/', "%2F")
    };
    let (code, v) = req(
        a,
        "GET",
        &format!("/api/collection/rename?path={}", enc(&path)),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["stem"], "dl_8231");
    assert_eq!(v["extension"], ".pkg");
    assert_eq!(v["folder"], false);
    assert_eq!(
        v["canonical"],
        "Resident Evil 2 [CUSA33878] [v01.00] [Game]"
    );

    let ask = |path: &str, name: &str| json!({ "path": path, "name": name }).to_string();
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask(&path, "taken").as_bytes(),
    )
    .await;
    assert_eq!((code, v["code"].as_str()), (409, Some("exists")), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask(&path, "a:b").as_bytes(),
    )
    .await;
    assert_eq!((code, v["code"].as_str()), (400, Some("bad_name")), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask("/not/in/it.pkg", "x").as_bytes(),
    )
    .await;
    assert_eq!((code, v["code"].as_str()), (409, Some("changed")), "{v}");
    assert!(pkg.is_file());
    assert_eq!(
        std::fs::read(root.join("a/Taken.pkg")).unwrap(),
        b"someone else's"
    );

    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask(&path, " Resident Evil 2 [CUSA33878] [v01.00] [Game] ").as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["changed"], true);
    let renamed = root.join("a/Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg");
    assert_eq!(v["path"], renamed.display().to_string());
    assert!(renamed.is_file() && !pkg.exists());
    // The Collection finds it under its new name; the same name again changes nothing.
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask(
            &renamed.display().to_string(),
            "Resident Evil 2 [CUSA33878] [v01.00] [Game]",
        )
        .as_bytes(),
    )
    .await;
    assert_eq!((code, v["changed"].as_bool()), (200, Some(false)), "{v}");

    // A game folder: a new folder name, no extension.
    let fpath = folder.display().to_string();
    let (code, v) = req(
        a,
        "GET",
        &format!("/api/collection/rename?path={}", enc(&fpath)),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["folder"].as_bool(), v["extension"].as_str()),
        (Some(true), Some(""))
    );
    assert_eq!(v["canonical"], "TEST00042 - Package Test");
    let (code, v) = req(
        a,
        "POST",
        "/api/collection/rename",
        ask(&fpath, "TEST00042 - Package Test").as_bytes(),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(root
        .join("TEST00042 - Package Test/sce_sys/param.sfo")
        .is_file());
    assert!(!folder.exists());
}
