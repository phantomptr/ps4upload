//! Cheat repositories against made-up ones on loopback (no internet) and the stand-in helper.

use super::*;
use crate::cheat_repos::{Repo, TEST_REPOS};

/// One repository with index files (as GoldHEN's) and one listed by its git tree (as the HEN
/// collection), served on loopback.
async fn repos_on_loopback() -> SocketAddr {
    let app = axum::Router::new().fallback(|uri: axum::http::Uri| async move {
        let body: &[u8] = match uri.path() {
            "/idx/json.txt" => b"# index\nCUSA07211_01.03.json=FINAL FANTASY VII REMAKE\nCUSA07211_01.00.json=FINAL FANTASY VII REMAKE\nPPSA01234_01.00.json=A PS5 game\n",
            "/idx/shn.txt" => b"CUSA00127_01.10.shn=Netflix\n",
            "/idx/mc4.txt" => b"",
            "/idx/json/CUSA07211_01.03.json" => br#"{"name":"FF7R","mods":[]}"#,
            "/tree" => br#"{"tree":[
                {"type":"blob","path":"cheats/json/CUSA07211_01.03.json"},
                {"type":"blob","path":"cheats/mc4/CUSA07211_01.03_2.mc4"},
                {"type":"blob","path":"cheats/json/README.md"},
                {"type":"tree","path":"cheats/json"}]}"#,
            _ => return axum::http::StatusCode::NOT_FOUND.into_response(),
        };
        body.to_vec().into_response()
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

#[tokio::test(flavor = "multi_thread")]
async fn cheat_files_are_found_for_the_installed_games_and_added() {
    let w = repos_on_loopback().await;
    *TEST_REPOS.lock().unwrap() = Some(vec![
        Repo {
            id: "goldhen".into(),
            name: "Index repo".into(),
            url: "https://example.org/a".into(),
            raw_base: format!("http://{w}/idx/"),
            index_files: vec!["json.txt".into(), "shn.txt".into(), "mc4.txt".into()],
            content_base: format!("http://{w}/idx/"),
            tree_api: String::new(),
            tree_prefix: String::new(),
        },
        Repo {
            id: "henmix".into(),
            name: "Tree repo".into(),
            url: "https://example.org/b".into(),
            raw_base: format!("http://{w}/tree-raw/"),
            index_files: Vec::new(),
            content_base: format!("http://{w}/tree-raw/cheats/"),
            tree_api: format!("http://{w}/tree"),
            tree_prefix: "cheats/".into(),
        },
    ]);
    let node = TestNode::start().await;
    let dir = TempDir::new("cheat-repos");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    let a = start(state(Some(node.client.clone()))).await;

    // A search: PS4 files only, a name listed twice counted once.
    let (code, v) = req(a, "GET", "/api/cheats/repos/search?q=cusa07211", b"").await;
    assert_eq!(code, 200, "{v}");
    let files: Vec<_> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["filename"].as_str().unwrap(),
                e["repo_id"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ("CUSA07211_01.03.json", "goldhen"),
            ("CUSA07211_01.00.json", "goldhen"),
            ("CUSA07211_01.03_2.mc4", "henmix"),
        ]
    );
    let (_, v) = req(a, "GET", "/api/cheats/repos/search?q=ps5", b"").await;
    assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");

    // For the installed games: FF7R is 01.03 on the PS4.
    let (code, v) = req(a, "GET", "/api/ps4/cheats/available?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let games = v["games"].as_array().unwrap();
    let ff = games.iter().find(|g| g["title_id"] == "CUSA07211").unwrap();
    assert_eq!(ff["entries"][0]["matches"], true, "{v}");
    assert!(ff["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["game_version"] == "01.00" && e["matches"] == false));
    assert!(games.iter().any(|g| g["title_id"] == "CUSA00127"));

    // Downloaded and queued to where GoldHEN reads it.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cheats/download",
        &body(json!({"addr":"127.0.0.1","repo_id":"goldhen","filename":"CUSA07211_01.03.json"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["dest"], "/data/GoldHEN/cheats/json");
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(
        node.file("/data/GoldHEN/cheats/json/CUSA07211_01.03.json")
            .unwrap(),
        br#"{"name":"FF7R","mods":[]}"#
    );
    // A name GoldHEN would not read, a repository that is not there.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cheats/download",
        &body(json!({"addr":"127.0.0.1","repo_id":"goldhen","filename":"../x.json"})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_name")));
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/cheats/download",
        &body(json!({"addr":"127.0.0.1","repo_id":"nope","filename":"CUSA07211_01.03.json"})),
    )
    .await;
    assert_eq!(code, 404);
    *TEST_REPOS.lock().unwrap() = None;
}
