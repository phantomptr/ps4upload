//! PS4Upload's own PS4 apps (play_app_install.rs) against the stand-in helper: PS4Upload Minion
//! through the same routes as PS4Upload Play, each seeing only its own title.

use super::*;

/// A PS4 whose app.db lists PS4Upload Minion at `minion_ver` (and not PS4Upload Play).
async fn ps4_with_minion(minion_ver: &str) -> (TestNode, TempDir, SocketAddr) {
    let node = TestNode::start().await;
    let dir = TempDir::new("console-apps");
    let (app_db, _) = crate::games::tests::fixture(&dir.0);
    rusqlite::Connection::open(&app_db)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO tbl_appbrowse_0281595758 VALUES
               ('FAKE99266','PS4Upload Minion','/user/appmeta/FAKE99266','game',1000,
                '2026-12-01 00:00:00.000',NULL,0);
             INSERT INTO tbl_appinfo VALUES ('FAKE99266','APP_VER','{minion_ver}');"
        ))
        .unwrap();
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.join("engine"));
    let a = start(st).await;
    (node, dir, a)
}

#[tokio::test(flavor = "multi_thread")]
async fn minion_is_installed_like_play_under_its_own_title() {
    let (_node, _dir, a) = ps4_with_minion("00.01").await;
    let v = crate::VERSION;
    let ver = crate::play_app_install::app_ver(v).unwrap();
    let (code, m) = req(a, "GET", "/api/minion/app/installed?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{m}");
    assert_eq!(m["title_id"], "FAKE99266");
    assert_eq!(m["installed"]["version"], "00.01");
    assert_eq!(m["installed"]["name"], "PS4Upload Minion");
    assert_eq!(m["bundled"]["app_ver"], ver.as_str());
    if std::env::var("PS4UPLOAD_MINION_PKG").is_err() {
        assert_eq!(
            m["bundled"]["src"],
            format!(
                "https://github.com/phantomptr/ps4upload/releases/download/v{v}/PS4Upload-Minion-{v}-ps4.pkg"
            )
        );
    }
    assert_eq!(
        m["action"],
        if ver.as_str() > "00.01" {
            "update"
        } else {
            "none"
        }
    );
    // Play's route sees Play only: not on this PS4.
    let (code, p) = req(a, "GET", "/api/play/app/installed?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{p}");
    assert_eq!(p["title_id"], "FAKE99264");
    assert!(p["installed"].is_null(), "{p}");
    assert_eq!(p["action"], "install");
    // No address: asked for.
    let (code, _) = req(a, "GET", "/api/minion/app/installed", b"").await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_minion_is_not_replaced_without_asking() {
    let (_node, _dir, a) = ps4_with_minion("99.99").await;
    let (code, v) = req(
        a,
        "POST",
        "/api/minion/app/install",
        br#"{"addr": "127.0.0.1"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("not_newer")),
        "{v}"
    );
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .starts_with("PS4Upload Minion 99.99"),
        "{v}"
    );
    let (code, _) = req(a, "POST", "/api/minion/app/install", br#"{}"#).await;
    assert_eq!(code, 400);
}
