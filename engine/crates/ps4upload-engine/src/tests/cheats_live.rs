//! Cheats switched in the running game, against the stand-in helper.

use super::*;

const FILE: &str = "/data/GoldHEN/cheats/json/CUSA07211_01.03.json";
const OLD: &str = "/data/GoldHEN/cheats/json/CUSA07211_01.00.json";
const CHEATS: &[u8] = br#"{"name":"FF7R","mods":[
    {"name":"Health","type":"checkbox","memory":[{"offset":"10","on":"9090","off":"7405"}]},
    {"name":"Money","type":"button","memory":[{"offset":"20","on":"01","off":"02"}]}]}"#;

#[tokio::test(flavor = "multi_thread")]
async fn one_cheat_file_goes_and_the_others_keep_their_switches() {
    const SECOND: &str = "/data/GoldHEN/cheats/json/CUSA07211_01.03_2.json";
    const A: &str = "CUSA07211_01.03.json";
    const B: &str = "CUSA07211_01.03_2.json";
    let node = TestNode::start().await;
    let dir = TempDir::new("cheats-remove");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    node.put(FILE, CHEATS.to_vec());
    node.put(SECOND, CHEATS.to_vec());
    node.put("/data/nexHEN/cheats/CUSA07211_01.03.json", CHEATS.to_vec());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let on = || async {
        let url = "/api/ps4/cheats/get?addr=127.0.0.1&title_id=CUSA07211";
        let (_, v) = req(a, "GET", url, b"").await;
        let mods = v["mods"].as_array().unwrap().clone();
        mods.iter()
            .filter(|m| m["on"] == true)
            .map(|m| m["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let toggle = |id: String, on: bool| async move {
        let b = json!({"addr":"127.0.0.1","title_id":"CUSA07211","id":id,"on":on});
        let (code, v) = req(a, "POST", "/api/ps4/cheats/toggle", &body(b)).await;
        assert_eq!(code, 200, "{v}");
    };
    let remove = |file: Option<&'static str>| async move {
        let b = json!({"addr":"127.0.0.1","title_id":"CUSA07211","file":file});
        let (code, v) = req(a, "POST", "/api/ps4/cheats/remove", &body(b)).await;
        (code, v["reason"].as_str().unwrap_or_default().to_string())
    };
    node.set_game(Some("CUSA07211"));
    toggle(format!("{A}#0"), true).await;
    toggle(format!("{B}#0"), true).await;

    // Its cheat is on in the running game: neither it nor all of them go.
    let refused = (409, "cheats_on".to_string());
    assert_eq!(remove(Some(A)).await, refused);
    assert_eq!(remove(None).await, refused);
    assert!(node.file(FILE).is_some() && node.file(SECOND).is_some());

    // Switched off, it goes from both places, though the other file's cheat is on.
    toggle(format!("{A}#0"), false).await;
    assert_eq!(remove(Some(A)).await, (200, String::new()));
    assert!(node.file(FILE).is_none());
    assert!(node
        .file("/data/nexHEN/cheats/CUSA07211_01.03.json")
        .is_none());
    assert!(node.file(SECOND).is_some());
    assert_eq!(on().await, [format!("{B}#0")]);

    // With the game closed it goes too, and its switch with it: added again, it is off.
    node.set_game(None);
    assert_eq!(remove(Some(B)).await, (200, String::new()));
    node.put(SECOND, CHEATS.to_vec());
    assert!(on().await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cheat_is_switched_only_in_its_own_game_and_version() {
    let node = TestNode::start().await;
    let dir = TempDir::new("cheats-live");
    let (app_db, ac) = crate::games::tests::fixture(&dir.0);
    node.put(crate::games::APP_DB, std::fs::read(app_db).unwrap());
    node.put(crate::games::ADDCONT_DB, std::fs::read(ac).unwrap());
    node.put(FILE, CHEATS.to_vec());
    node.put(OLD, CHEATS.to_vec());
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(node.scratch().join("engine-data"));
    let a = start(st).await;
    let get = || {
        req(
            a,
            "GET",
            "/api/ps4/cheats/get?addr=127.0.0.1&title_id=CUSA07211",
            b"",
        )
    };
    let status = || req(a, "GET", "/api/ps4/cheats/status?addr=127.0.0.1", b"");
    let toggle = |id: &'static str, on: bool| async move {
        let b = json!({"addr":"127.0.0.1","title_id":"CUSA07211","id":id,"on":on});
        let (code, v) = req(a, "POST", "/api/ps4/cheats/toggle", &body(b)).await;
        (code, v["reason"].as_str().unwrap_or_default().to_string())
    };
    let ok = (200, String::new());
    let no = |r: &str| (409, r.to_string());

    // What the files hold, with no game running.
    let (code, v) = get().await;
    assert_eq!(code, 200, "{v}");
    let mods = v["mods"].as_array().unwrap();
    assert_eq!(mods.len(), 4, "{v}");
    let m = |v: &serde_json::Value, id: &str| {
        let l = v["mods"].as_array().unwrap();
        l.iter().find(|m| m["id"] == id).unwrap().clone()
    };
    assert_eq!(m(&v, "CUSA07211_01.00.json#0")["other_version"], true);
    let h = m(&v, "CUSA07211_01.03.json#0");
    assert_eq!(
        (&h["other_version"], &h["on"]),
        (&json!(false), &json!(false))
    );
    let (_, v) = status().await;
    assert_eq!(
        (&v["game_running"], &v["enabled"]),
        (&json!(false), &json!(false))
    );

    // No game, another game, another version, no such cheat: nothing reaches the PS4.
    assert_eq!(toggle("CUSA07211_01.03.json#0", true).await, no("no_game"));
    node.set_game(Some("CUSA00001"));
    assert_eq!(
        toggle("CUSA07211_01.03.json#0", true).await,
        no("other_game")
    );
    node.set_game(Some("CUSA07211"));
    assert_eq!(
        toggle("CUSA07211_01.00.json#0", true).await,
        no("other_version")
    );
    assert_eq!(toggle("CUSA07211_01.03.json#9", true).await.0, 404);
    assert_eq!(toggle("nothing", true).await.0, 400);
    assert!(node.cheat_calls().is_empty());

    // Refused by the PS4: not kept as on.
    node.refuse_cheats(Some("mismatch"));
    assert_eq!(toggle("CUSA07211_01.03.json#0", true).await, no("mismatch"));
    let (_, v) = get().await;
    assert_eq!(m(&v, "CUSA07211_01.03.json#0")["on"], false);
    node.refuse_cheats(None);

    // On: the bytes go to the game that runs, and it is kept.
    assert_eq!(toggle("CUSA07211_01.03.json#0", true).await, ok);
    let sent = node.cheat_calls().pop().unwrap();
    assert_eq!(
        sent,
        json!({"title_id":"CUSA07211","pid":80,"on":1,"w":"0:10:9090:7405"})
    );
    let (_, v) = get().await;
    let h = m(&v, "CUSA07211_01.03.json#0");
    assert_eq!((&h["on"], &h["applied"]), (&json!(true), &json!("applied")));
    let (_, v) = status().await;
    assert_eq!(
        (&v["enabled"], &v["game_title_id"], &v["held"]),
        (&json!(true), &json!("CUSA07211"), &json!(false))
    );
    // A button is pressed, not kept.
    assert_eq!(toggle("CUSA07211_01.03.json#1", true).await, ok);
    let (_, v) = get().await;
    assert_eq!(m(&v, "CUSA07211_01.03.json#1")["on"], false);

    // Off when a part of it can't be taken out: refused, and it stays on. When the PS4 can't take
    // the cheat at all, nothing of it can be in the game: only the switch goes off.
    node.refuse_cheats(Some("mismatch"));
    assert_eq!(
        toggle("CUSA07211_01.03.json#0", false).await,
        no("mismatch")
    );
    let (_, v) = get().await;
    assert_eq!(m(&v, "CUSA07211_01.03.json#0")["on"], true);
    node.refuse_cheats(Some("bad_request"));
    assert_eq!(toggle("CUSA07211_01.03.json#0", false).await, ok);
    let (_, v) = get().await;
    assert_eq!(m(&v, "CUSA07211_01.03.json#0")["on"], false);
    node.refuse_cheats(None);
    assert_eq!(toggle("CUSA07211_01.03.json#0", true).await, ok);

    // Again, off, and the switch for all.
    let n = node.cheat_calls().len();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/cheats/reload",
        &body(json!({"addr":"127.0.0.1"})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(node.cheat_calls().len() > n);
    assert_eq!(toggle("CUSA07211_01.03.json#0", false).await, ok);
    assert_eq!(node.cheat_calls().pop().unwrap()["on"], 0);
    let (_, v) = get().await;
    assert_eq!(m(&v, "CUSA07211_01.03.json#0")["on"], false);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/cheats/engine-set",
        &body(json!({"addr":"127.0.0.1","enabled":false})),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(status().await.1["enabled"], false);
}
