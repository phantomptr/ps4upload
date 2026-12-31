//! Screenshots and clips, disk usage and cleanup, against the stand-in helper.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn captures_are_listed_read_and_kept_for_thumbnails() {
    let node = TestNode::start().await;
    node.put("/user/av_contents/photo/Game One/a.jpg", data(70_000));
    node.put("/user/av_contents/photo/Game One/notes.txt", b"x".to_vec());
    node.put("/user/av_contents/video/Game One/clip.mp4", data(1000));
    node.put("/mnt/usb0/PS4/SHARE/Screenshots/Game Two/b.png", data(10));
    let dir = TempDir::new("captures");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    let (code, v) = req(a, "GET", "/api/ps4/captures?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{v}");
    let find = |name: &str| items.iter().find(|i| i["name"] == name).unwrap().clone();
    let a_jpg = find("a.jpg");
    assert_eq!(
        (
            a_jpg["kind"].as_str(),
            a_jpg["game"].as_str(),
            a_jpg["location"].as_str(),
            a_jpg["deletable"].as_bool(),
            a_jpg["size"].as_u64()
        ),
        (
            Some("photo"),
            Some("Game One"),
            Some("internal"),
            Some(true),
            Some(70_000)
        )
    );
    assert_eq!(find("clip.mp4")["kind"], "video");
    let b = find("b.png");
    assert_eq!(
        (b["location"].as_str(), b["deletable"].as_bool()),
        (Some("usb"), Some(true))
    );
    assert_eq!(v["truncated"], false);

    // The bytes, as a download.
    let (code, head, bytes) = raw(
        a,
        "GET",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/a.jpg&download=1",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{head}");
    assert!(head.contains("content-type: image/jpeg"), "{head}");
    assert!(head.contains("attachment; filename=\"a.jpg\""), "{head}");
    assert_eq!(bytes, data(70_000));

    // To look at in the page: the same file under its own type, not as a download.
    for (path, kind) in [
        ("photo/Game%20One/a.jpg", "image/jpeg"),
        ("video/Game%20One/clip.mp4", "video/mp4"),
    ] {
        let url = format!("/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/{path}");
        let (code, head, _) = raw(a, "GET", &url, b"").await;
        assert_eq!(code, 200, "{head}");
        assert!(head.contains(&format!("content-type: {kind}")), "{head}");
        assert!(head.contains("content-disposition: inline"), "{head}");
        assert!(head.contains("accept-ranges: bytes"), "{head}");
    }

    // A thumbnail: the picture, kept on this computer.
    let thumb =
        "/api/ps4/captures/thumb?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/a.jpg";
    let (code, head, bytes) = raw(a, "GET", thumb, b"").await;
    assert_eq!(code, 200, "{head}");
    assert_eq!(bytes, data(70_000));
    let kept: Vec<_> = std::fs::read_dir(dir.0.join("capture-thumbs"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(kept.len(), 1);
    std::fs::write(kept[0].path(), b"cached").unwrap();
    let (_, _, bytes) = raw(a, "GET", thumb, b"").await;
    assert_eq!(bytes, b"cached");

    // Only captures, only from the capture folders.
    for bad in [
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/notes.txt",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/data/ps4upload/ava/identity",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/../../../data/a.jpg",
        "/api/ps4/captures/thumb?addr=127.0.0.1&path=/user/av_contents/video/Game%20One/clip.mp4",
    ] {
        let (code, v) = req(a, "GET", bad, b"").await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{bad}"
        );
    }
    let (code, _) = req(a, "GET", "/api/ps4/captures", b"").await;
    assert_eq!(code, 400);
}

/// A screenshot in the PS4's own storage goes with its `.dat` and its small picture (a missing one
/// is fine); a USB copy is the one file; a path that is not a capture is refused, and nothing is
/// asked of the PS4 for it.
#[tokio::test(flavor = "multi_thread")]
async fn captures_are_deleted_with_what_the_ps4_keeps_beside_them() {
    let node = TestNode::start().await;
    let shot = "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.jpg";
    let dat = "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.dat";
    let small = "/user/av_contents/thumbnails/photo/CUSA00001/CUSA00001/1/20261212.jpg.jpg";
    // A second shot with no small picture and no `.dat`.
    let bare = "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261213.jpg";
    let usb = "/mnt/usb0/PS4/SHARE/Screenshots/Game/b.png";
    let other = "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261214.jpg";
    let db = "/system_data/priv/mms/av_content_bg.db";
    for p in [shot, dat, small, bare, usb, other, db] {
        node.put(p, data(10));
    }
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/captures?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["deletable"] == true),
        "{v}"
    );

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/captures/delete",
        &body(json!({"addr": "127.0.0.1", "paths": [
            shot,
            bare,
            usb,
            dat,
            small,
            db,
            "/user/av_contents/photo/../../../system_data/priv/mms/av_content_bg.db",
            "/data/ps4upload/ava/identity",
        ]})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        v["results"],
        json!([
            {"path": shot, "ok": true},
            {"path": bare, "ok": true},
            {"path": usb, "ok": true},
            {"path": dat, "ok": false, "error": "not_allowed"},
            {"path": small, "ok": false, "error": "not_allowed"},
            {"path": db, "ok": false, "error": "not_allowed"},
            {"path": "/user/av_contents/photo/../../../system_data/priv/mms/av_content_bg.db", "ok": false, "error": "not_allowed"},
            {"path": "/data/ps4upload/ava/identity", "ok": false, "error": "not_allowed"},
        ])
    );
    let gone = |p: &str| !node.local_path(p).exists();
    for p in [shot, dat, small, bare, usb] {
        assert!(gone(p), "{p}");
    }
    // What was not asked for, or refused, is still there.
    assert!(!gone(other) && !gone(db));

    for bad in [
        json!({"addr": "127.0.0.1", "paths": []}),
        json!({"addr": "127.0.0.1"}),
        json!({"paths": [shot]}),
    ] {
        let (code, _) = req(a, "POST", "/api/ps4/captures/delete", &body(bad)).await;
        assert_eq!(code, 400);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_captures_is_an_empty_list() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/captures?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["items"], json!([]));
}

/// Polls a scan's status route until it is no longer running.
async fn scan_done(a: SocketAddr, route: &str, id: &str) -> serde_json::Value {
    for _ in 0..400 {
        let (code, v) = req(a, "GET", &format!("{route}/{id}"), b"").await;
        assert_eq!(code, 200, "{v}");
        if v["state"] != "running" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("scan {id} never ended");
}

/// A package the PS4's installer still reads is not offered and not deleted; once the install
/// is over it is a leftover like any other.
#[tokio::test(flavor = "multi_thread")]
async fn cleanup_leaves_a_package_that_is_being_installed() {
    let node = TestNode::start().await;
    let (busy, idle) = (
        "/data/pkg/installing-now.pkg",
        "/data/pkg/installed-before.pkg",
    );
    node.put(busy, data(9_000));
    node.put(idle, data(4_000));
    let st = state(Some(node.client.clone()));
    let run = crate::install_runs::RunHandle::begin(&st, "127.0.0.1", "console", busy);
    let a = start(st).await;
    let offered = || async {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/cleanup/scan",
            &body(json!({"addr": "127.0.0.1"})),
        )
        .await;
        assert_eq!(code, 200, "{v}");
        let v = scan_done(a, "/api/ps4/cleanup/scan", v["id"].as_str().unwrap()).await;
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["path"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(offered().await, [idle]);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/delete",
        &body(json!({"addr": "127.0.0.1", "paths": [busy]})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["jobs"].as_array().unwrap().len(), 0, "{v}");
    assert_eq!(v["refused"][0]["reason"], "busy", "{v}");
    assert!(node.file(busy).is_some());
    run.finish("installed");
    assert_eq!(offered().await, [busy, idle]);
}

#[tokio::test(flavor = "multi_thread")]
async fn disk_usage_sizes_a_folder_largest_first() {
    let node = TestNode::start().await;
    node.put("/data/games/big.pkg", data(50_000));
    node.put("/data/games/small.bin", data(10));
    node.put("/data/homebrew/a/b/c.elf", data(3_000));
    node.put("/data/top.txt", data(5));
    node.put("/data/ps4upload/ava/identity", data(64));
    // A link to another folder is not followed (it would count it twice, or loop).
    std::os::unix::fs::symlink(
        node.local_path("/data/games"),
        node.local_path("/data/link-to-games"),
    )
    .unwrap();
    let a = start(state(Some(node.client.clone()))).await;

    let start_body = body(json!({"addr": "127.0.0.1", "path": "/data/"}));
    let (code, v) = req(a, "POST", "/api/ps4/disk-usage", &start_body).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["path"], "/data");
    let id = v["id"].as_str().unwrap().to_string();
    let v = scan_done(a, "/api/ps4/disk-usage", &id).await;
    assert_eq!(v["state"], "done", "{v}");
    let tree = &v["tree"];
    // The store's file is not counted.
    assert_eq!(tree["bytes"], 53_015, "{tree}");
    assert_eq!(tree["files"], 4);
    let names: Vec<&str> = tree["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["games", "homebrew", "ps4upload"], "{tree}");
    assert_eq!(tree["children"][0]["top_files"][0]["name"], "big.pkg");
    // The helper's trust store is not entered (noted `system`).
    let store = &tree["children"][2]["children"][0];
    assert_eq!(
        (store["name"].as_str(), store["note"].as_str()),
        (Some("ava"), Some("system"))
    );

    // Unknown ids, bad folders.
    let (code, v) = req(a, "GET", "/api/ps4/disk-usage/nope", b"").await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    for path in ["data", "/data/../system", "/dev", "/mnt/sandbox"] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/disk-usage",
            &body(json!({"addr": "127.0.0.1", "path": path})),
        )
        .await;
        assert_eq!(code, 400, "{path}: {v}");
    }
    // A folder that is not there: the walk fails in words.
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/nowhere"})),
    )
    .await;
    let v = scan_done(a, "/api/ps4/disk-usage", v["id"].as_str().unwrap()).await;
    assert_eq!(v["state"], "failed", "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_scan_per_ps4_and_a_cancel_stops_it() {
    let node = TestNode::start().await;
    for i in 0..60 {
        node.put(&format!("/data/many/d{i}/e/f.bin"), data(1));
    }
    let a = start(state(Some(node.client.clone()))).await;
    // The walk cannot list anything until `hold` is dropped: it is running for every check
    // below, whatever the machine's speed.
    let hold = node.hold_lists();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/data"})),
    )
    .await;
    assert_eq!((code, v["state"].as_str()), (200, Some("running")), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    // The same walk again joins it; another folder is refused while it runs.
    let (code, again) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/data"})),
    )
    .await;
    assert_eq!(
        (code, again["state"].as_str(), again["id"].as_str()),
        (200, Some("running"), Some(id.as_str())),
        "{again}"
    );
    let (code, busy) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/user"})),
    )
    .await;
    assert_eq!(
        (code, busy["reason"].as_str()),
        (409, Some("busy")),
        "{busy}"
    );
    assert_eq!(busy["id"], id.as_str());
    let (code, v) = req(a, "POST", &format!("/api/ps4/disk-usage/{id}/cancel"), b"").await;
    assert_eq!(code, 200, "{v}");
    // Cancelled before its first folder came back: it reads that one, then stops.
    drop(hold);
    let v = scan_done(a, "/api/ps4/disk-usage", &id).await;
    assert_eq!(v["state"], "cancelled", "{v}");
    assert!(v["tree"].is_object(), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cleanup_finds_leftovers_and_deletes_only_what_the_rules_allow() {
    let node = TestNode::start().await;
    node.put("/data/pkg/game.pkg", data(9_000));
    node.put("/data/old.PKG", data(4_000));
    node.put("/data/movie.mkv.ava-part", data(300));
    node.put("/data/staged.ava-part/inside.pkg", data(20));
    node.put("/data/keep/notes.txt", data(3));
    node.put("/data/ps4upload/startup.log", data(5));
    node.put("/data/ps4upload/left.pkg", data(5));
    std::fs::create_dir_all(node.local_path("/data/empty")).unwrap();
    std::fs::create_dir_all(node.local_path("/data/ps4upload/emptyhere")).unwrap();
    std::fs::create_dir_all(node.local_path("/data/GoldHEN/plugins")).unwrap();
    node.put("/user/app/CUSA00001/app.pkg", data(5));
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/scan",
        &body(json!({"addr": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["path"], "/data");
    let v = scan_done(a, "/api/ps4/cleanup/scan", v["id"].as_str().unwrap()).await;
    assert_eq!(v["state"], "done", "{v}");
    let found: Vec<(&str, &str, u64)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["path"].as_str().unwrap(),
                i["kind"].as_str().unwrap(),
                i["size"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("/data/pkg/game.pkg", "package", 9_000),
            ("/data/old.PKG", "package", 4_000),
            ("/data/movie.mkv.ava-part", "partial", 300),
            ("/data/staged.ava-part", "partial", 20),
            ("/data/empty", "empty_folder", 0),
        ],
        "{v}"
    );
    assert_eq!(v["total_bytes"], 13_320);

    // A disk usage walk's id is not a cleanup scan's.
    let (code, _) = req(
        a,
        "GET",
        &format!("/api/ps4/disk-usage/{}", v["id"].as_str().unwrap()),
        b"",
    )
    .await;
    assert_eq!(code, 404);

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/delete",
        &body(json!({"addr": "127.0.0.1", "paths": [
            "/data/old.PKG",
            "/data/empty",
            "/data/staged.ava-part",
            "/data/ps4upload/startup.log",
            "/data/ps4upload",
            "/data",
            "/user/app/CUSA00001",
            "/user/app/CUSA00001/app.pkg",
            "/data/../user/app/CUSA00001",
            "/system/common"
        ]})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let jobs: Vec<&str> = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        jobs,
        ["/data/old.PKG", "/data/empty", "/data/staged.ava-part"]
    );
    assert_eq!(v["refused"].as_array().unwrap().len(), 7, "{v}");
    assert!(v["refused"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["reason"] == "not_allowed"));
    for job in v["jobs"].as_array().unwrap() {
        assert_eq!(job["job"].as_str().unwrap().len(), 32);
    }
    let gone = |p: &str| !node.local_path(p).exists();
    for _ in 0..200 {
        if gone("/data/old.PKG") && gone("/data/empty") && gone("/data/staged.ava-part") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(gone("/data/old.PKG") && gone("/data/empty") && gone("/data/staged.ava-part"));
    // A folder that was empty when it was scanned and has files now is left alone.
    node.put("/data/filled/game/eboot.bin", data(9));
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/delete",
        &body(json!({"addr": "127.0.0.1", "paths": ["/data/filled"]})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["jobs"], &v["refused"]),
        (
            &json!([]),
            &json!([{"path": "/data/filled", "reason": "changed"}])
        )
    );
    assert!(!gone("/data/filled/game/eboot.bin"));
    // What the rules refuse is all still there.
    assert!(!gone("/data/ps4upload/startup.log"));
    assert!(!gone("/user/app/CUSA00001/app.pkg"));
    assert!(!gone("/data/pkg/game.pkg"));

    for bad in [
        json!({"addr": "127.0.0.1", "paths": []}),
        json!({"addr": "127.0.0.1"}),
    ] {
        let (code, _) = req(a, "POST", "/api/ps4/cleanup/delete", &body(bad)).await;
        assert_eq!(code, 400);
    }
}

/// The PS4 keeps only so many jobs: with more leftovers than that, each still gets its delete.
/// A leftover says which game it belongs to when its package's header, or a content id in its name,
/// does; a header goes before a name, and anything less certain says nothing.
#[tokio::test(flavor = "multi_thread")]
async fn cleanup_says_which_game_a_leftover_belongs_to() {
    let node = TestNode::start().await;
    let pkg = crate::library::fixture::bytes(&crate::library::fixture::Pkg::default());
    node.put("/data/pkg/any name.pkg", pkg.clone());
    // A package in parts, and a later part whose first one is in another folder.
    node.put("/data/pkg/Big_0.pkg", pkg.clone());
    node.put("/data/pkg/Big_1.pkg", data(5_000));
    node.put("/data/pkg/old/Big_1.pkg", data(5_000));
    node.put("/data/pkg/UP0000-CUSA00001_00-GAMEONE000000000.pkg", pkg);
    let second_part = "/data/pkg/UP0000-CUSA00002_00-GAMETWO000000000_1.pkg";
    node.put(second_part, data(4_000));
    node.put("/data/pkg/CUSA00003.pkg", data(3_000));
    let unfinished = "/data/UP0000-CUSA00004_00-GAMEFOUR00000000.pkg.ava-part";
    node.put(unfinished, data(300));
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/scan",
        &body(json!({"addr": "127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let v = scan_done(a, "/api/ps4/cleanup/scan", v["id"].as_str().unwrap()).await;
    let mut found: Vec<(&str, Option<&str>)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["path"].as_str().unwrap(), i["title_id"].as_str()))
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            (unfinished, Some("CUSA00004")),
            ("/data/pkg/Big_0.pkg", Some("CUSA33878")),
            ("/data/pkg/Big_1.pkg", Some("CUSA33878")),
            ("/data/pkg/CUSA00003.pkg", None),
            (
                "/data/pkg/UP0000-CUSA00001_00-GAMEONE000000000.pkg",
                Some("CUSA33878")
            ),
            (second_part, Some("CUSA00002")),
            ("/data/pkg/any name.pkg", Some("CUSA33878")),
            ("/data/pkg/old/Big_1.pkg", None),
        ],
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cleanup_deletes_more_than_the_ps4_has_room_for_jobs() {
    let node = TestNode::start().await;
    node.set_job_room(8);
    let paths: Vec<String> = (0..40).map(|i| format!("/data/left/g{i}.pkg")).collect();
    for p in &paths {
        node.put(p, data(10));
    }
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cleanup/delete",
        &body(json!({"addr": "127.0.0.1", "paths": paths})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["refused"], json!([]), "{v}");
    assert_eq!(v["jobs"].as_array().unwrap().len(), 40);
    for p in &paths {
        assert!(!node.local_path(p).exists(), "{p}");
    }
}

/// A file is judged new by the clock that stamped it, the PS4's: here it runs an hour behind, and a
/// speed test wrote its file just now.
#[tokio::test(flavor = "multi_thread")]
async fn a_files_age_is_told_by_the_ps4s_clock() {
    let node = TestNode::start().await;
    node.set_clock_ahead(-3600);
    let client = node.client.clone();
    let there = crate::cleanup::ps4_now(&client, "127.0.0.1").await;
    let here = crate::logs::now_ms() / 1000;
    assert!((3590..=3610).contains(&(here - there)), "{there} {here}");

    let file = format!("{}/now.bin", crate::health::SPEEDTEST_DIR);
    node.put(&file, data(10));
    let stamp = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(node.local_path(&file))
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    let st = state(Some(node.client.clone()));
    let found = crate::health::leftovers(&st, &client, "127.0.0.1").await;
    assert!(!found.iter().any(|(p, _)| *p == file), "{found:?}");
    // With the PS4's clock an hour on, it is old.
    node.set_clock_ahead(0);
    let found = crate::health::leftovers(&st, &client, "127.0.0.1").await;
    assert!(found.iter().any(|(p, _)| *p == file), "{found:?}");
}

/// A list the PS4 did not send is no "nothing is missing", and no "there are no captures".
#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_did_not_come_is_an_error() {
    let node = TestNode::start().await;
    let dir = TempDir::new("missing-unsure");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    // Not a folder: the listing fails, and not because it is not there.
    node.put("/user/app", b"x".to_vec());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.join("engine"));
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/ps4/games/missing?addr=127.0.0.1", b"").await;
    assert_ne!(code, 200, "{v}");
}
