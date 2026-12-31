//! Match another PS4 (console_match.rs), between two stand-in PS4s: `node` at `127.0.0.1` and
//! `other` at `localhost`. The games are real packages of made-up files (ps4upload-fpkg's
//! fixtures), so what tells a package any PS4 can use from a store's is the real check.

use super::*;
use std::sync::OnceLock;

const A: &str = "127.0.0.1";
const B: &str = "localhost";
const GAME: &str = "/user/app/CUSA99990/app.pkg";
const UPDATE: &str = "/user/patch/CUSA99990/patch.pkg";
const ADDON: &str = "/user/addcont/CUSA99990/DLCDATA000000001/ac.pkg";
const LICENCE: &str = "/user/addcont/CUSA99990/DLCLICENSE000001/ac.pkg";
/// The stand-in's second user, the one with an account.
const USER: &str = "10000002";
const ACCOUNT: &str = "1111111111111111";

fn unpacked(gz: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(gz)
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn game_pkg() -> Vec<u8> {
    static P: OnceLock<Vec<u8>> = OnceLock::new();
    P.get_or_init(|| {
        unpacked(include_bytes!(
            "../../../ps4upload-fpkg/tests/fixtures/ps4/synthetic.pkg.gz"
        ))
    })
    .clone()
}

/// A game like the store's: a whole package whose image no other PS4 can open.
fn store_pkg() -> Vec<u8> {
    crate::library::fixture::bytes(&crate::library::fixture::Pkg::default())
}

/// The home screen of a PS4 with these games: (title, name).
fn home_screen(node: &TestNode, games: &[(&str, &str)]) {
    let path = node.scratch().join("app.db");
    let _ = std::fs::remove_file(&path);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE tbl_appbrowse_1 (titleId TEXT, titleName TEXT, metaDataPath TEXT, uiCategory TEXT,
           contentSize INT, installDate DATETIME, folderInfo TEXT, hddLocation INT);
         CREATE TABLE tbl_appinfo (titleId TEXT, key TEXT, val TEXT);",
    )
    .unwrap();
    for (id, name) in games {
        db.execute(
            "INSERT INTO tbl_appbrowse_1 VALUES (?1, ?2, '/user/appmeta/' || ?1, 'game', 1, '2026', NULL, 0)",
            [id, name],
        )
        .unwrap();
    }
    drop(db);
    node.put(crate::games::APP_DB, std::fs::read(path).unwrap());
}

/// The two PS4s, the first with a game any PS4 can use (its update and add-ons too), one from the
/// store, and one both have.
async fn two() -> (TestNode, TestNode, AppState) {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    home_screen(
        &node,
        &[
            ("CUSA99990", "Made up"),
            ("CUSA33878", "From the store"),
            ("CUSA00001", "Both have it"),
            ("CUSA00002", "Its files are gone"),
        ],
    );
    home_screen(&other, &[("CUSA00001", "Both have it")]);
    node.put(GAME, game_pkg());
    node.put(
        UPDATE,
        unpacked(include_bytes!(
            "../../../ps4upload-fpkg/tests/fixtures/ps4/update.pkg.gz"
        )),
    );
    node.put(
        ADDON,
        unpacked(include_bytes!(
            "../../../ps4upload-fpkg/tests/fixtures/ps4/addon.pkg.gz"
        )),
    );
    node.put(
        LICENCE,
        unpacked(include_bytes!(
            "../../../ps4upload-fpkg/tests/fixtures/ps4/licence.pkg.gz"
        )),
    );
    node.put("/user/app/CUSA33878/app.pkg", store_pkg());
    node.put("/user/app/CUSA00001/app.pkg", store_pkg());
    let mut st = state(Some(both));
    st.data_dir = Some(node.scratch().join("engine-data"));
    (node, other, st)
}

async fn compare(a: SocketAddr) -> serde_json::Value {
    let url = format!("/api/ps4/match?addr={A}&to={B}");
    let (code, v) = req(a, "GET", &url, b"").await;
    assert_eq!(code, 200, "{v}");
    v
}

fn src(path: &str) -> String {
    format!("ps4://{A}{path}")
}

async fn install(a: SocketAddr, path: &str) -> (u16, serde_json::Value) {
    let b = body(json!({"addr": B, "src": src(path)}));
    req(a, "POST", "/api/ps4/install/stream", &b).await
}

#[tokio::test(flavor = "multi_thread")]
async fn it_says_what_can_be_copied_and_what_has_to_be_installed_again() {
    let (node, other, st) = two().await;
    let a = start(st).await;
    let v = compare(a).await;
    let games = v["games"].as_array().unwrap();
    let ids: Vec<&str> = games
        .iter()
        .map(|g| g["title_id"].as_str().unwrap())
        .collect();
    // What can be copied first; the game both have is not in it.
    assert_eq!(ids[0], "CUSA99990", "{v}");
    assert_eq!(ids.len(), 3, "{v}");
    assert_eq!(games[0]["state"], "copy");
    let parts: Vec<(&str, &str)> = games[0]["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["kind"].as_str().unwrap(), p["src"].as_str().unwrap()))
        .collect();
    let (game, update, addon) = (src(GAME), src(UPDATE), src(ADDON));
    assert_eq!(
        parts,
        [
            ("game", game.as_str()),
            ("update", update.as_str()),
            ("addon", addon.as_str())
        ],
        "{v}"
    );
    // An add-on that is only a licence: nothing in it tells whether it works there.
    let left = games[0]["left_out"].as_array().unwrap();
    assert_eq!(left.len(), 1, "{v}");
    assert_eq!(left[0]["kind"], "addon");
    let why = |id: &str| {
        let g = games.iter().find(|g| g["title_id"] == id).unwrap();
        assert_eq!(g["state"], "install_again", "{g}");
        assert!(g["packages"].as_array().unwrap().is_empty(), "{g}");
        g["why"].as_str().unwrap().to_string()
    };
    assert_eq!(why("CUSA33878"), "locked");
    assert_eq!(why("CUSA00002"), "not_found");
    assert_eq!(v["free_bytes"], json!(900u64 << 20));

    // On a drive there, only not on its home screen: it has it.
    other.put("/mnt/ext0/user/app/CUSA99990/app.pkg", b"x".to_vec());
    let v = compare(a).await;
    assert!(!v.to_string().contains("CUSA99990/app.pkg"), "{v}");
    // Cut off: never called a copy.
    let mut cut = game_pkg();
    cut.truncate(cut.len() - 1);
    node.put(GAME, cut);
    std::fs::remove_dir_all(other.local_path("/mnt/ext0")).unwrap();
    let v = compare(a).await;
    let g = v["games"].as_array().unwrap().iter();
    let g = g
        .into_iter()
        .find(|g| g["title_id"] == "CUSA99990")
        .unwrap();
    assert_eq!(g["why"], "incomplete", "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_ps4_is_not_matched_with_itself_and_the_one_away_is_named() {
    let (_node, _other, st) = two().await;
    let a = start(st).await;
    let ask = |to: &'static str| async move {
        let url = format!("/api/ps4/match?addr={A}&to={to}");
        req(a, "GET", &url, b"").await
    };
    assert_eq!(ask(A).await.0, 400);
    assert_eq!(ask("").await.0, 400);
    let (code, v) = ask("127.0.0.2").await;
    // (127.0.0.2 is the first stand-in's port on this computer: the same PS4, or not there.)
    assert!(code == 400 || v["reason"] == "copy_to_gone", "{code} {v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_goes_to_the_other_ps4s_installer_byte_for_byte() {
    let (node, other, st) = two().await;
    other.take_link_installs();
    let a = start(st.clone()).await;
    let (code, v) = install(a, GAME).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["title_id"], &v["type"]),
        (&json!("CUSA99990"), &json!("PS4GD"))
    );
    assert!(node.link_installs().is_empty());
    let asked = other.link_installs();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0]["over"], &asked[0]["patch"]),
        (&json!("0"), &json!("0"))
    );
    let url = v["url"].as_str().unwrap().to_string();
    let port: u16 = url.split(':').nth(2).unwrap()[..]
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let path = format!("/{}", url.splitn(4, '/').nth(3).unwrap());
    let fetch = |range: Option<(usize, usize)>| {
        let path = path.clone();
        async move {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let r = range.map_or(String::new(), |(a, b)| format!("Range: bytes={a}-{b}\r\n"));
            let q = format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{r}\r\n");
            s.write_all(q.as_bytes()).await.unwrap();
            let mut out = Vec::new();
            s.read_to_end(&mut out).await.unwrap();
            let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            (
                String::from_utf8_lossy(&out[..at]).to_string(),
                out.split_off(at),
            )
        }
    };
    let whole = game_pkg();
    // In pieces, as an installer that goes on after a break asks.
    let (head, part) = fetch(Some((1_000_000, 6_000_000))).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert!(part == whole[1_000_000..=6_000_000]);

    // The engine starts again in the middle: the same link gives the same package.
    let file = st.data_dir.as_ref().unwrap().join(crate::pkg_host::FILE);
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap_or_else(|_| b"[]".to_vec())).unwrap();
    // (`state()` keeps no file: the registration is written by one that does.)
    assert_eq!(kept, json!([]));
    let host = Arc::new(crate::pkg_host::PkgHost::with_file(file.clone()));
    let c = st.client.clone().unwrap();
    let source = crate::console_source::ConsoleSource::open(c.clone(), A, GAME)
        .await
        .unwrap();
    let token = host.register_src(
        crate::pkg_host::Src::Console(Arc::new(source)),
        whole.len() as u64,
    );
    host.describe(&token, "http://x/y", "Made up");
    drop(host);
    let again = Arc::new(crate::pkg_host::PkgHost::with_file(file));
    again.go_on(Some(&c)).await;
    let list = again.list();
    assert_eq!((list.len(), list[0].id.as_str()), (1, token.as_str()));
    assert_eq!(
        (list[0].src.as_str(), list[0].size),
        (src(GAME).as_str(), whole.len() as u64)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_there_is_replaced_and_what_does_not_fit_or_work_is_not_sent() {
    let (node, other, st) = two().await;
    other.take_link_installs();
    let a = start(st.clone()).await;
    let reason = |(code, v): (u16, serde_json::Value)| {
        assert!(code >= 400, "{v}");
        v["reason"].as_str().unwrap_or_default().to_string()
    };
    // Not a file this may read: no save, no other file.
    for no in [
        "/data/a.pkg",
        "/user/home/10000002/x.pkg",
        "/user/app/CUSA99990/../x.pkg",
    ] {
        assert_eq!(reason(install(a, no).await), "bad_request", "{no}");
    }
    assert_eq!(
        reason(install(a, "/user/app/CUSA33878/app.pkg").await),
        "match_locked"
    );
    assert_eq!(
        reason(install(a, "/user/app/CUSA00002/app.pkg").await),
        "not_found"
    );
    // Its game has to be there first.
    assert_eq!(reason(install(a, UPDATE).await), "match_needs_game");
    assert_eq!(reason(install(a, ADDON).await), "match_needs_game");
    other.set_usable(1000);
    assert_eq!(reason(install(a, GAME).await), "no_room");
    other.set_usable(900 << 20);
    // Never over what is there, asked for or not.
    let b = body(json!({"addr": B, "src": src(GAME), "over": true}));
    assert_eq!(
        reason(req(a, "POST", "/api/ps4/install/stream", &b).await),
        "exists"
    );
    other.put(GAME, b"its own".to_vec());
    assert_eq!(reason(install(a, GAME).await), "exists");
    std::fs::remove_file(other.local_path(GAME)).unwrap();
    home_screen(&other, &[("CUSA99990", "Made up")]);
    assert_eq!(reason(install(a, GAME).await), "exists");
    assert!(other.link_installs().is_empty());
    // With the game there its update and add-on go, unless there is one.
    assert_eq!(install(a, UPDATE).await.0, 200);
    assert_eq!(install(a, ADDON).await.0, 200);
    other.put(UPDATE, b"its own".to_vec());
    other.put(ADDON, b"its own".to_vec());
    assert_eq!(reason(install(a, UPDATE).await), "exists");
    assert_eq!(reason(install(a, ADDON).await), "exists");
    assert_eq!(other.link_installs().len(), 2);
    // Onto the PS4 it is on.
    let b = body(json!({"addr": A, "src": src(GAME)}));
    assert_eq!(
        reason(req(a, "POST", "/api/ps4/install/stream", &b).await),
        "bad_request"
    );
    assert!(node.link_installs().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_installs_a_game_and_what_belongs_to_it_and_never_reinstalls() {
    let (_node, other, st) = two().await;
    other.take_link_installs();
    let a = start(st).await;
    let add = |request: serde_json::Value| async move {
        let b = body(json!({"addr": B, "kind": "install", "request": request}));
        req(a, "POST", "/api/queue", &b).await
    };
    assert_eq!(add(json!({"src": "ps4://x/data/a.pkg"})).await.0, 400);
    assert_eq!(add(json!({"src": src(GAME), "over": true})).await.0, 400);
    let (code, v) = add(json!({"src": src(UPDATE)})).await;
    assert_eq!(code, 201, "{v}");
    assert_eq!(v["label"], "CUSA99990");
    let id = v["id"].as_str().unwrap().to_string();
    let mut last = json!(null);
    for _ in 0..800 {
        let (_, v) = req(a, "GET", &format!("/api/queue/{id}"), b"").await;
        last = v;
        if last["status"] == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(last["code"], "match_needs_game", "{last}");
    // Asked to uninstall what is there first: refused, whatever the item says.
    for how in ["reinstall", "over"] {
        let b = body(json!({ how: true }));
        let (code, v) = req(a, "POST", &format!("/api/queue/{id}/resume"), &b).await;
        assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    }
}

// ---- saves ----

fn save(user: &str, title: &str, name: &str) -> String {
    format!("/user/home/{user}/savedata/{title}/{name}")
}

/// The first PS4's user has two slots of a game; the other PS4's `there` ones.
fn put_saves(node: &TestNode, other: &TestNode, there: &[&str]) {
    for (n, who, slots) in [(node, "his", &["ONE", "TWO"][..]), (other, "hers", there)] {
        for s in slots {
            n.put(
                &save(USER, "CUSA00001", &format!("sdimg_{s}")),
                format!("{who} image {s}").into(),
            );
            n.put(
                &save(USER, "CUSA00001", &format!("{s}.bin")),
                format!("{who} key {s}").into(),
            );
        }
    }
}

async fn copy_save(a: SocketAddr, usb: Option<&str>) -> (u16, serde_json::Value) {
    let mut b = json!({"addr": A, "to": B, "title_id": "CUSA00001", "user": USER});
    let mut url = "/api/ps4/match/saves";
    if let Some(u) = usb {
        b["usb"] = json!(u);
        url = "/api/ps4/match/saves/usb";
    }
    req(a, "POST", url, &body(b)).await
}

async fn all_done(a: SocketAddr, v: &serde_json::Value) {
    for id in v["transfers"].as_array().unwrap() {
        wait_for(a, id.as_str().unwrap(), |t| t["state"] == "done").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_slots_that_are_missing_go_and_the_others_stay() {
    let (node, other, st) = two().await;
    put_saves(&node, &other, &["ONE"]);
    // The PS4's own backup copy of a slot, and half a save: neither is one to copy.
    node.put(&save(USER, "CUSA00001", "sdimg_sce_bu_ONE"), b"b".to_vec());
    node.put(&save(USER, "CUSA00001", "sce_bu_ONE.bin"), b"b".to_vec());
    node.put(&save(USER, "CUSA00001", "sdimg_HALF"), b"h".to_vec());
    let a = start(st.clone()).await;
    let v = compare(a).await;
    assert_eq!(
        v["saves"],
        json!([{"title_id": "CUSA00001", "user": USER, "state": "copy", "slots": ["TWO"], "size": 24}]),
        "{v}"
    );
    let (code, v) = copy_save(a, None).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["slots"], json!(["TWO"]));
    all_done(a, &v).await;
    let has = |n: &str| other.file(&save(USER, "CUSA00001", n));
    assert_eq!(has("sdimg_TWO").unwrap(), b"his image TWO");
    assert_eq!(has("TWO.bin").unwrap(), b"his key TWO");
    assert_eq!(has("sdimg_ONE").unwrap(), b"hers image ONE");
    assert_eq!(has("ONE.bin").unwrap(), b"hers key ONE");
    assert!(has("sdimg_HALF").is_none() && has("sdimg_sce_bu_ONE").is_none());
    // The first PS4's stay too, and there is nothing left to copy.
    assert!(node.file(&save(USER, "CUSA00001", "sdimg_TWO")).is_some());
    assert_eq!(compare(a).await["saves"], json!([]));
    let (code, v) = copy_save(a, None).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_is_left_alone_while_a_game_runs_or_there_is_no_room() {
    let (node, other, st) = two().await;
    put_saves(&node, &other, &["ONE"]);
    let a = start(st.clone()).await;
    let backups = st.data_dir.as_ref().unwrap().join("save-backups/CUSA00001");
    let refused = |r: (u16, serde_json::Value), why: &str| {
        assert_eq!((r.0, r.1["reason"].as_str()), (409, Some(why)), "{}", r.1);
        assert!(st.transfers.list().is_empty());
        // Nothing half-used is left on this computer.
        let left = std::fs::read_dir(&backups).into_iter().flatten().count();
        assert_eq!(left, 0, "{why}");
        assert!(other.file(&save(USER, "CUSA00001", "sdimg_TWO")).is_none());
    };
    other.set_game(Some("CUSA00001"));
    refused(copy_save(a, None).await, "game_running");
    other.set_game(None);
    node.set_game(Some("CUSA00001"));
    refused(copy_save(a, None).await, "match_from_game");
    node.set_game(None);
    other.set_usable(1000);
    refused(copy_save(a, None).await, "no_room");
}

/// The slot was made there after the comparison: what is there stays, also with Retry.
#[tokio::test(flavor = "multi_thread")]
async fn a_slot_that_appears_meanwhile_is_not_replaced() {
    let (node, other, mut st) = two().await;
    put_saves(&node, &other, &["ONE"]);
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let c = st.client.clone().unwrap();
    let dir = node.scratch().join("one");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sdimg_TWO"), b"his image TWO").unwrap();
    std::fs::write(dir.join("TWO.bin"), b"his key TWO").unwrap();
    let half = |n: &str| crate::save_pairs::half(dir.join(n), dir.join("none").join(n));
    let pair = crate::save_pairs::Pair {
        id: "p".into(),
        addr: B.into(),
        title_id: "CUSA00001".into(),
        user: USER.into(),
        save: "TWO".into(),
        dest: format!("/user/home/{USER}/savedata/CUSA00001"),
        image: half("sdimg_TWO").await.unwrap(),
        key: half("TWO.bin").await.unwrap(),
        safety: dir.clone(),
        at_ms: crate::logs::now_ms(),
        going_back: false,
        problem: None,
    };
    other.put(&save(USER, "CUSA00001", "sdimg_TWO"), b"played".to_vec());
    let a = start(st.clone()).await;
    let sent = crate::save_pairs::send(&st.transfers, &c, st.data_dir.as_deref(), pair).unwrap();
    for _ in 0..2 {
        let t = wait_for(a, &sent.image_id, |t| t["state"] == "failed").await;
        assert_eq!(t["reason"], "save_changed", "{t}");
        st.transfers.retry(c.clone(), &sent.image_id);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        other.file(&save(USER, "CUSA00001", "sdimg_TWO")).unwrap(),
        b"played"
    );
    assert!(other.file(&save(USER, "CUSA00001", "TWO.bin")).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_never_saved_there_goes_to_a_usb_drive() {
    let (node, other, st) = two().await;
    put_saves(&node, &other, &[]);
    // A user with no account: nobody there to give it to.
    node.put(&save("10000001", "CUSA00001", "sdimg_X"), b"x".to_vec());
    node.put(&save("10000001", "CUSA00001", "X.bin"), b"x".to_vec());
    let a = start(st).await;
    let v = compare(a).await;
    let states: Vec<_> = v["saves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].clone())
        .collect();
    assert_eq!(states, ["no_user", "first_save"], "{v}");
    assert_eq!(v["usb"], json!([]));
    // The helper writes into no save folder the PS4 did not make.
    let (code, v) = copy_save(a, None).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("no_target_save")),
        "{v}"
    );
    let (code, v) = copy_save(a, Some("/mnt/usb0")).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    other.set_drives(&["/user", "/mnt/usb0"]);
    assert_eq!(compare(a).await["usb"], json!(["/mnt/usb0"]));
    let (code, v) = copy_save(a, Some("/mnt/usb0/../../data")).await;
    assert_eq!(code, 400, "{v}");
    let (code, v) = copy_save(a, Some("/mnt/usb0")).await;
    assert_eq!(code, 200, "{v}");
    all_done(a, &v).await;
    let on = |n: &str| other.file(&format!("/mnt/usb0/PS4/SAVEDATA/{ACCOUNT}/CUSA00001/{n}"));
    assert_eq!(on("ONE").unwrap(), b"his image ONE");
    assert_eq!(on("ONE.bin").unwrap(), b"his key ONE");
    assert_eq!(on("TWO").unwrap(), b"his image TWO");
    assert!(other.file(&save(USER, "CUSA00001", "sdimg_ONE")).is_none());
    // What the drive has stays.
    other.put(
        &format!("/mnt/usb0/PS4/SAVEDATA/{ACCOUNT}/CUSA00001/ONE"),
        b"older".to_vec(),
    );
    let (code, v) = copy_save(a, Some("/mnt/usb0")).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    assert_eq!(on("ONE").unwrap(), b"older");
}
