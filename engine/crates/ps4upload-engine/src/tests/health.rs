//! A PS4's health, unfinished uploads and the upload preview, against the stand-in helper.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn health_finds_what_is_broken_and_fixes_what_it_can() {
    let node = TestNode::start().await;
    let dir = TempDir::new("health");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    // CUSA07211 is listed and installed; CUSA11111 is listed with no folder anywhere.
    node.put("/user/app/CUSA07211/eboot.bin", b"x".to_vec());
    node.put("/user/app/CUSA05555/eboot.bin", b"x".to_vec());
    node.put("/user/patch/CUSA09999/patch.bin", b"x".to_vec());
    node.put("/user/addcont/CUSA08888/DLC/a.bin", b"x".to_vec());
    node.put("/data/pkg/a.pkg.ava-part", data(100));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;

    let (code, v) = req(a, "GET", "/api/ps4/health/scan?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let ids: Vec<&str> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    for want in [
        "broken_entry:CUSA11111",
        "missing_from_home:CUSA05555",
        "orphan_patch:CUSA09999",
        "orphan_addcont:CUSA08888",
        "leftover:/data/pkg/a.pkg.ava-part",
    ] {
        assert!(ids.contains(&want), "{want} not in {ids:?}");
    }
    assert!(!ids.iter().any(|i| i.ends_with("CUSA07211")), "{ids:?}");
    // The PS4 says CUSA11111 is on an external drive: unplugged is no reason to uninstall it.
    let broken = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "broken_entry:CUSA11111")
        .unwrap();
    assert!(broken["fix"].is_null(), "{broken}");

    let (code, v) = req(a, "GET", "/api/ps4/health/junk?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["total_bytes"], 100);

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/health/fix",
        &body(json!({"addr": "127.0.0.1", "ids": [
            "leftover:/data/pkg/a.pkg.ava-part", "orphan_addcont:CUSA08888", "nope"
        ]})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let r = v["results"].as_array().unwrap();
    assert_eq!(
        (r[0]["ok"].as_bool(), r[0]["fix"].as_str()),
        (Some(true), Some("delete")),
        "{v}"
    );
    assert_eq!(r[1]["error"], "no_fix");
    assert_eq!(r[2]["error"], "not_found");
}

/// Screens that ask at the same moment each get the whole list: never one read while another
/// request was writing its copy.
#[tokio::test(flavor = "multi_thread")]
async fn the_games_list_is_whole_for_everyone_who_asks_at_once() {
    let node = TestNode::start().await;
    let dir = TempDir::new("games-at-once");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.join("engine"));
    let a = start(st).await;
    for _ in 0..8 {
        let asks: Vec<_> = (0..4)
            .map(|_| {
                tokio::spawn(async move {
                    req(a, "GET", "/api/ps4/games?addr=127.0.0.1&refresh=1", b"").await
                })
            })
            .collect();
        for ask in asks {
            let (code, v) = ask.await.unwrap();
            assert_eq!(code, 200, "{v}");
            assert_eq!(v["games"].as_array().map(Vec::len), Some(3), "{v}");
        }
    }
    // The copies are gone again.
    let left = std::fs::read_dir(dir.0.join("engine/games/127.0.0.1"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".db")
        })
        .count();
    assert_eq!(left, 0);
    // A file cut short is an error, not a PS4 with no games.
    node.put(crate::games::APP_DB, Vec::new());
    let (code, _) = req(a, "GET", "/api/ps4/games?addr=127.0.0.1&refresh=1", b"").await;
    assert_eq!(code, 502);
}

/// A list that did not come back is a failed scan, not "no game is installed"; and an upload that
/// is only paused is no leftover.
#[tokio::test(flavor = "multi_thread")]
async fn health_never_offers_to_remove_what_it_could_not_see_or_is_in_use() {
    let node = TestNode::start().await;
    let dir = TempDir::new("health-unsure");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    // A folder that cannot be listed (here: it is not one).
    node.put("/user/app", b"x".to_vec());
    node.put("/data/mine.bin.ava-part", data(100));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(1 << 20),
        ..Default::default()
    }));
    let a = start(st.clone()).await;
    let (code, v) = req(a, "GET", "/api/ps4/health/scan?addr=127.0.0.1", b"").await;
    assert_eq!(code, 422, "{v}");

    let file = node.local_file("mine.bin", &data(8 << 20));
    let id = st
        .transfers
        .add(
            node.client.clone(),
            "127.0.0.1".into(),
            file,
            "/data".into(),
        )
        .unwrap();
    st.transfers.pause(&id);
    wait_for(a, &id, |t| t["state"] == "paused").await;
    let (code, v) = req(a, "GET", "/api/ps4/health/junk?addr=127.0.0.1", b"").await;
    assert_eq!((code, &v["findings"]), (200, &json!([])), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unfinished_uploads_are_listed_and_a_bad_id_is_refused() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/unfinished?addr=127.0.0.1", b"").await;
    assert!(
        (code == 200 && v["jobs"].is_array()) || (code == 501),
        "{code} {v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/unfinished/discard",
        &body(json!({"addr": "127.0.0.1", "job_id": "nothex"})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
}

/// Right after a cancel the PS4 still closes the upload and says busy for a moment.
#[tokio::test(flavor = "multi_thread")]
async fn a_discard_waits_for_an_upload_that_is_still_closing() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let id = "0".repeat(32);
    let b = body(json!({ "addr": "127.0.0.1", "job_id": id }));
    let way = "/api/ps4/unfinished/discard";
    let (plain, first) = req(a, "POST", way, &b).await;
    let busy = ava1::gen::ERR_BUSY;
    node.refuse(ava1::gen::METHOD_JOB_DISCARD, 3, busy);
    let (code, v) = req(a, "POST", way, &b).await;
    assert_eq!((code, &v), (plain, &first), "as if it had never been busy");
    // One that stays busy is said in the end.
    node.refuse(ava1::gen::METHOD_JOB_DISCARD, 1000, busy);
    let (code, v) = req(a, "POST", way, &b).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_diff_says_what_an_upload_would_change() {
    let node = TestNode::start().await;
    node.put("/data/game/same.bin", data(10));
    node.put("/data/game/sub/changed.bin", data(5));
    node.put("/data/game/old.bin", data(3));
    let local = TempDir::new("diff");
    std::fs::create_dir_all(local.0.join("sub")).unwrap();
    std::fs::write(local.0.join("same.bin"), data(10)).unwrap();
    std::fs::write(local.0.join("sub/changed.bin"), data(7)).unwrap();
    std::fs::write(local.0.join("new.bin"), data(4)).unwrap();
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/diff",
        &body(json!({"addr": "127.0.0.1", "src": local.0, "dest": "/data/game"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["new"], json!([{"path": "new.bin", "size": 4}]), "{v}");
    assert_eq!(
        v["changed"],
        json!([{"path": "sub/changed.bin", "size": 7, "ps4_size": 5}])
    );
    assert_eq!(v["only_on_ps4"], json!([{"path": "old.bin", "size": 3}]));
    assert_eq!(
        (v["same"].as_u64(), v["bytes_to_send"].as_u64()),
        (Some(1), Some(11))
    );
    // A folder the PS4 does not have yet: everything is new.
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/fs/diff",
        &body(json!({"addr": "127.0.0.1", "src": local.0, "dest": "/data/none"})),
    )
    .await;
    assert_eq!(v["new"].as_array().map(Vec::len), Some(3), "{v}");
}
