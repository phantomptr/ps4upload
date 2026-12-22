//! Share end to end, in one process: what the engine refuses with the page bypassed, the
//! protocol over an in-memory pair, two engines' sides over a real WebRTC data channel on
//! loopback with a fake hub (as join.rs's internet tests do), and a received save and cheats put
//! on a stand-in PS4. No real hub, STUN server or PS4.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::{Path as P, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use ps4upload_ava1::test_node::TestNode;
use serde_json::{json, Value};

use super::manifest::tests::tmp;
use super::*;

async fn body(r: Response) -> (StatusCode, Value) {
    let s = r.status();
    let b = to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

/// A folder with a screenshot, a picture and a clip.
fn shots() -> PathBuf {
    let d = tmp("shots");
    std::fs::write(d.join("a.jpg"), vec![7u8; 300_000]).unwrap();
    std::fs::write(
        d.join("b.png"),
        (0..200_000u32).map(|i| i as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    std::fs::write(d.join("c.mp4"), b"clip").unwrap();
    d
}

/// The files of a folder, by name.
fn files_of(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_type().unwrap().is_file())
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Every file of a folder on this computer, as a screenshots item.
fn media(dir: &Path) -> Value {
    json!({"kind": "media", "paths": files_of(dir)})
}

/// The same files, by name and content.
fn same(a: &Path, b: &Path) {
    let read = |d: &Path| -> Vec<(String, Vec<u8>)> {
        files_of(d)
            .into_iter()
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read(&p).unwrap())
            })
            .collect()
    };
    assert!(read(a) == read(b), "{} and {}", a.display(), b.display());
}

fn create_body(items: Value) -> ShareCreateBody {
    serde_json::from_value(json!({"from": "Sam", "title": "My Game", "items": items})).unwrap()
}

fn state() -> State<AppState> {
    State(crate::tests::state(None))
}

async fn built(items: Value) -> Result<Vec<Item>, String> {
    build_all(None, &create_body(items), &tmp("st"))
        .await
        .map_err(|e| e.1)
}

/// Only pictures, clips, cheat files, saves and a note go, whatever the page named.
#[tokio::test]
async fn nothing_but_what_a_kind_holds_is_shared() {
    let d = shots();
    assert_eq!(built(json!([media(&d)])).await.unwrap()[0].files.len(), 3);
    // Any other file of this computer, and a package or a program under a picture's name.
    for (name, bytes) in [
        ("secret.txt", &b"x"[..]),
        ("game.pkg", b"\x7fCNT"),
        ("pic.jpg", b"\x7fCNT...."),
        ("prog.png", b"\x7fELF"),
        ("arch.mp4", b"PK\x03\x04"),
    ] {
        let p = tmp("bad").join(name);
        std::fs::write(&p, bytes).unwrap();
        for kind in ["media", "cheats"] {
            let e = built(json!([{"kind": kind, "paths": [p]}])).await;
            assert!(e.unwrap_err().contains("can't be shared"), "{name}");
        }
    }
    // Files of two folders, a relative path, nothing at all, a note with no words.
    let other = shots().join("a.jpg");
    for bad in [
        json!([{"kind": "media", "paths": [d.join("a.jpg"), other]}]),
        json!([{"kind": "media", "paths": ["a.jpg"]}]),
        json!([{"kind": "media"}]),
        json!([{"kind": "note", "text": "  "}]),
        // A save is read from a PS4, by its user and game.
        json!([{"kind": "save", "paths": [d.join("a.jpg")]}]),
        json!([{"kind": "save", "console": "10.0.0.9", "title_id": "../x", "user": "10c8cf6e"}]),
        json!([{"kind": "save", "console": "10.0.0.9", "title_id": "CUSA00001", "user": "../.."}]),
    ] {
        assert!(built(bad.clone()).await.is_err(), "{bad}");
    }
    // There is no item for a game or an app.
    assert!(serde_json::from_value::<ShareCreateBody>(
        json!({"items": [{"kind": "app", "paths": ["/x"]}]})
    )
    .is_err());
    // The route says which item, and makes nothing.
    let b = create_body(json!([media(&d), {"kind": "media", "paths": ["/nope/x.txt"]}]));
    let (s, v) = body(create(state(), HeaderMap::new(), Json(b)).await).await;
    assert_eq!((s, &v["item"]), (StatusCode::BAD_REQUEST, &json!(1)), "{v}");
}

/// On a PS4, only the capture and cheat folders are read for those items.
#[tokio::test(flavor = "multi_thread")]
async fn a_ps4s_other_files_are_never_shared() {
    let node = TestNode::start().await;
    node.put("/data/secret.jpg", b"x".to_vec());
    node.put("/data/GoldHEN/config.ini", b"x".to_vec());
    for (kind, path) in [
        ("media", "/data/secret.jpg"),
        ("media", "/user/av_contents/photo/../../../data/secret.jpg"),
        ("cheats", "/data/GoldHEN/config.ini"),
        ("cheats", "/data/CUSA00001.xml"),
    ] {
        let b = create_body(json!([{"kind": kind, "console": "127.0.0.1", "paths": [path]}]));
        let r = build_all(Some(&node.client), &b, &tmp("st")).await;
        assert!(r.unwrap_err().1.contains("can't be shared"), "{path}");
    }
    node.put("/user/av_contents/photo/Game/a.jpg", b"pic".to_vec());
    let b = create_body(json!([{"kind": "media", "console": "127.0.0.1",
        "paths": ["/user/av_contents/photo/Game/a.jpg"]}]));
    let items = build_all(Some(&node.client), &b, &tmp("st")).await.unwrap();
    let got = manifest::read_at(&items[0], &items[0].files[0], 1, 10).await;
    assert_eq!(got.unwrap(), b"ic");
}

/// An item of a kind this build does not know (a newer sender's, or none at all) is left out of
/// the offer: the receiving page named it by its kind and stopped with an error.
#[test]
fn an_offered_item_of_an_unknown_kind_is_left_out() {
    let items = wire::offered(&json!({"items": [
        {"id": "i1", "kind": "trophy", "name": "A", "size": 1, "files": 1},
        {"id": "i2", "name": "B"},
        {"id": "i3", "kind": "App", "name": "C"},
        {"id": "i4", "kind": "note", "name": "D"},
    ]}));
    assert_eq!(items.len(), 1);
    assert_eq!(
        (items[0].id.as_str(), items[0].kind.as_str()),
        ("i4", "note")
    );
}

/// Waits until the receive's state is `want` (10 s).
async fn until_rx(sh: &Arc<Mutex<RxShared>>, want: &str) {
    for _ in 0..400 {
        if sh.lock().unwrap().state == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("receive never got to {want}: {:?}", sh.lock().unwrap());
}

/// Waits until share `id` has a request in `state`; its id.
async fn until_request(id: &str, state: &str) -> u64 {
    for _ in 0..400 {
        if let Some(r) = with_share(id, |e| {
            e.m.requests
                .iter()
                .find(|r| r.state.word() == state)
                .map(|r| r.rid)
        })
        .flatten()
        {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no request {state} on {id}");
}

async fn decide_on(id: &str, rid: u64, allow: bool) -> StatusCode {
    decide(
        P(id.to_string()),
        Json(ShareDecideBody {
            request: rid,
            allow,
        }),
    )
    .await
    .status()
}

/// A share made directly in the registry (no hub): its id and room.
async fn share_of(items: Value, one_use: bool) -> (String, String) {
    let mut b = create_body(items);
    b.one_use = Some(one_use);
    let built = build_all(None, &b, &tmp("staging")).await.unwrap();
    let v = register(&b, built, None, None, None).unwrap();
    (
        v["id"].as_str().unwrap().to_string(),
        v["room"].as_str().unwrap().to_string(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_accept_allow_then_the_files_and_nothing_before() {
    let app = shots();
    let (id, room) = share_of(
        json!([
            media(&app),
            {"kind": "note", "text": "Have fun"},
            {"kind": "note", "name": "Other", "text": "Not taken"},
        ]),
        true,
    )
    .await;
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sh2 = sh.clone();
    let room2 = room.clone();
    let task = tokio::spawn(async move { wire::receive(link, &room2, "Alex", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    {
        let s = sh.lock().unwrap();
        assert_eq!(s.from, "Sam");
        assert_eq!(s.items.len(), 3);
        assert_eq!(s.items[0].name, "My Game screenshots and clips");
        assert!(s.items[0].size > 400_000);
    }
    // Nothing on the sender's side until the friend accepts.
    assert!(with_share(&id, |e| e.m.requests.is_empty()).unwrap());
    let dest = tmp("dest");
    tx.send(RxCmd::Accept {
        items: vec!["i1".into(), "i2".into()],
        dest: dest.clone(),
    })
    .unwrap();
    let rid = until_request(&id, "asking").await;
    until_rx(&sh, "asking").await;
    // Still nothing written before the Allow.
    assert!(std::fs::read_dir(&dest).unwrap().next().is_none());
    assert_eq!(decide_on(&id, rid, true).await, StatusCode::OK);
    assert_eq!(task.await.unwrap(), wire::RxEnd::Done);
    until_request(&id, "done").await;
    let s = sh.lock().unwrap();
    assert_eq!(s.state, "done");
    let app_dir = &s.received.iter().find(|r| r.0 == "i1").unwrap().1;
    same(&app, app_dir);
    let note_dir = &s.received.iter().find(|r| r.0 == "i2").unwrap().1;
    assert_eq!(
        std::fs::read_to_string(note_dir.join("note.txt")).unwrap(),
        "Have fun"
    );
    assert!(
        s.received.iter().all(|r| r.0 != "i3"),
        "an item not accepted"
    );
    // One-use: the link is used.
    assert_eq!(with_share(&id, |e| e.m.state).unwrap(), ShareState::Used);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_decline_and_a_cancel_and_a_used_link() {
    let app = shots();
    let (id, room) = share_of(json!([media(&app)]), true).await;
    // Declined.
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (sh2, room2) = (sh.clone(), room.clone());
    let t = tokio::spawn(async move { wire::receive(link, &room2, "A", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: tmp("d1"),
    })
    .unwrap();
    let rid = until_request(&id, "asking").await;
    assert_eq!(decide_on(&id, rid, false).await, StatusCode::OK);
    t.await.unwrap();
    assert_eq!(sh.lock().unwrap().state, "declined");
    // The receiver cancels while asking.
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (sh2, room2) = (sh.clone(), room.clone());
    let t = tokio::spawn(async move { wire::receive(link, &room2, "B", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: tmp("d2"),
    })
    .unwrap();
    let rid_b = until_request(&id, "asking").await;
    tx.send(RxCmd::Cancel).unwrap();
    t.await.unwrap();
    assert_eq!(sh.lock().unwrap().state, "cancelled");
    // The sender reads the cancel, also when the link closed right after it.
    let over = |s: ReqState| s == ReqState::Cancelled;
    for _ in 0..200 {
        if over(with_share(&id, |e| e.m.request(rid_b).unwrap().state).unwrap()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let st = with_share(&id, |e| e.m.request(rid_b).unwrap().state).unwrap();
    assert!(over(st), "{st:?}");
    // The sender cancels the share: a new friend is refused.
    let _ = cancel(P(id.clone())).await;
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (_tx, mut rx) = mpsc::unbounded_channel();
    let (sh2, room2) = (sh.clone(), room.clone());
    wire::receive(link, &room2, "C", sh2, &mut rx).await;
    let s = sh.lock().unwrap();
    assert_eq!(s.state, "refused");
    assert_eq!(s.error.as_deref(), Some("cancelled"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_sender_cancels_mid_transfer_and_the_receiver_stops() {
    let big = tmp("big");
    std::fs::write(big.join("huge.mp4"), vec![1u8; 64 * 1024 * 1024]).unwrap();
    let (id, room) = share_of(json!([media(&big)]), true).await;
    // The sender stops after two pieces until the cancel below is in: on a fast machine the
    // whole 64 MiB used to arrive before the cancel did.
    let (sock, link, go) = wire::mem_pair_held(2);
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (sh2, room2) = (sh.clone(), room.clone());
    let t = tokio::spawn(async move { wire::receive(link, &room2, "A", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    let dest = tmp("d");
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: dest.clone(),
    })
    .unwrap();
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    until_rx(&sh, "receiving").await;
    let _ = cancel(P(id.clone())).await;
    go.notify_one();
    let end = tokio::time::timeout(Duration::from_secs(10), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(end, wire::RxEnd::Over);
    assert_eq!(sh.lock().unwrap().state, "cancelled");
    assert!(sh.lock().unwrap().bytes_done < 64 * 1024 * 1024);
    // The 64 MiB file and what arrived of it.
    let _ = std::fs::remove_dir_all(&big);
    let _ = std::fs::remove_dir_all(&dest);
}

/// A receiver that asks for what it was not given: every such request is refused, and nothing
/// outside the share is read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_accepted_manifest_is_served() {
    let app = shots();
    let secret = tmp("secret");
    std::fs::write(secret.join("passwords.txt"), b"hunter2").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(secret.join("passwords.txt"), app.join("link.jpg")).unwrap();
    let (id, room) = share_of(json!([media(&app), {"kind": "note", "text": "n"}]), false).await;
    let (sock, mut link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    use wire::Link;
    link.raw(json!({"hello": {"v": 1, "room": room, "name": "Mallory"}}))
        .await;
    let offer = link.recv().await.unwrap();
    assert!(matches!(offer, wire::In::Text(ref t) if t.contains("\"offer\"")));
    // A get before the Allow is not answered with data.
    link.raw(json!({"get": {"n": 1, "item": "i1", "path": "a.jpg", "offset": 0}}))
        .await;
    link.raw(json!({"accept": {"items": ["i2"]}})).await;
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let mut allowed = None;
    while let Some(m) = link.recv().await {
        if let wire::In::Text(t) = m {
            if t.contains("\"allowed\"") {
                allowed = Some(t);
                break;
            }
            assert!(!t.contains("\"eof\""));
        } else {
            panic!("data before the Allow");
        }
    }
    let allowed: Value = serde_json::from_str(&allowed.unwrap()).unwrap();
    let files = allowed["allowed"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "only the accepted note");
    for (n, item, path) in [
        (2, "i1", "a.jpg"),                // an item not accepted
        (3, "i2", "../../etc/passwd"),     // traversal
        (4, "i2", "/etc/passwd"),          // absolute
        (5, "i2", "note.txt/../note.txt"), // traversal that lands on the list
        (6, "i2", "other.txt"),            // not on the list
        (7, "i1", "link.jpg"),             // a link, never listed
        (8, "i9", "note.txt"),             // no such item
    ] {
        link.raw(json!({"get": {"n": n, "item": item, "path": path, "offset": 0}}))
            .await;
        match link.recv().await.unwrap() {
            wire::In::Text(t) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                assert_eq!(v["error"]["n"], n, "{t}");
                assert!(
                    ["not_in_manifest", "unsafe_path"]
                        .contains(&v["error"]["why"].as_str().unwrap()),
                    "{t}"
                );
            }
            wire::In::Binary(_) => panic!("{path} was served"),
        }
    }
    // The note itself is served.
    link.raw(json!({"get": {"n": 9, "item": "i2", "path": "note.txt", "offset": 0}}))
        .await;
    match link.recv().await.unwrap() {
        wire::In::Binary(b) => {
            let (n, off, data) = wire::parse_data(&b).unwrap();
            assert_eq!((n, off, data), (9, 0, &b"n"[..]));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_transfer_resumes_with_its_token_and_a_one_use_link_takes_no_one_else() {
    let app = shots();
    std::fs::write(
        app.join("big.mp4"),
        (0..3_000_000u32)
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let (id, room) = share_of(json!([media(&app)]), true).await;
    let (sock, mut link) = wire::mem_pair();
    let sess = tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    use wire::Link;
    link.raw(json!({"hello": {"v": 1, "room": room, "name": "A"}}))
        .await;
    link.recv().await.unwrap();
    link.raw(json!({"accept": {"items": ["i1"]}})).await;
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let token = loop {
        if let Some(wire::In::Text(t)) = link.recv().await {
            if t.contains("\"allowed\"") {
                let v: Value = serde_json::from_str(&t).unwrap();
                break v["allowed"]["token"].as_str().unwrap().to_string();
            }
        }
    };
    // Part of big.mp4 arrives, then the connection drops.
    link.raw(json!({"get": {"n": 1, "item": "i1", "path": "big.mp4", "offset": 0}}))
        .await;
    let first = link.recv().await.unwrap();
    let wire::In::Binary(b) = first else { panic!() };
    let got = wire::parse_data(&b).unwrap().2.len();
    let dest = tmp("resume");
    let dir = dest.join("My Game screenshots and clips");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("big.mp4.part"), &b[wire::HEADER..]).unwrap();
    drop(link);
    let _ = tokio::time::timeout(Duration::from_secs(5), sess).await;
    assert_eq!(
        with_share(&id, |e| e.m.request(rid).unwrap().state).unwrap(),
        ReqState::Allowed,
        "kept for the resume"
    );
    // Someone new: the link is used.
    let (sock, mut other) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    other
        .raw(json!({"hello": {"v": 1, "room": room, "name": "B"}}))
        .await;
    match other.recv().await.unwrap() {
        wire::In::Text(t) => assert!(t.contains("used"), "{t}"),
        _ => panic!(),
    }
    // The same friend carries on: the part is kept, the rest arrives.
    let sh = Arc::new(Mutex::new(RxShared {
        state: "reconnecting",
        token: Some(token),
        dest: Some(dest.clone()),
        accepted: vec!["i1".into()],
        items: vec![wire::Offered {
            id: "i1".into(),
            kind: "media".into(),
            name: "My Game screenshots and clips".into(),
            title_id: None,
            size: files_of(&app)
                .iter()
                .map(|f| f.metadata().unwrap().len())
                .sum(),
            files: 4,
        }],
        ..RxShared::default()
    }));
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let (_tx, mut rx) = mpsc::unbounded_channel();
    let end = wire::receive(link, &room, "A", sh.clone(), &mut rx).await;
    assert_eq!(end, wire::RxEnd::Done, "{:?}", sh.lock().unwrap());
    same(&app, &dir);
    assert!(got > 0);
}

/// The friend's first link went quiet and they connected again with their token before the
/// sender noticed: when the old link finally ends, the resumed transfer carries on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_end_of_the_old_link_does_not_stop_the_resumed_transfer() {
    let app = shots();
    std::fs::write(app.join("big.mp4"), vec![7u8; 400_000]).unwrap();
    let (id, room) = share_of(json!([media(&app)]), true).await;
    use wire::Link;
    async fn allowed(link: &mut wire::MemLink) -> String {
        loop {
            match link.recv().await {
                Some(wire::In::Text(t)) if t.contains("\"allowed\"") => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    return v["allowed"]["token"].as_str().unwrap().to_string();
                }
                Some(_) => {}
                None => panic!("closed before the allow"),
            }
        }
    }
    let (sock, mut old) = wire::mem_pair();
    let old_sess = tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    old.raw(json!({"hello": {"v": 1, "room": room, "name": "A"}}))
        .await;
    old.recv().await.unwrap();
    old.raw(json!({"accept": {"items": ["i1"]}})).await;
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let token = allowed(&mut old).await;
    // The old link stays open but says nothing; a new one carries on with the token.
    let (sock, mut new) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    new.raw(json!({"hello": {"v": 1, "room": room, "name": "A", "resume": token}}))
        .await;
    allowed(&mut new).await;
    // Now the old link ends.
    drop(old);
    tokio::time::timeout(Duration::from_secs(5), old_sess)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        with_share(&id, |e| e.m.request(rid).unwrap().state).unwrap(),
        ReqState::Sending
    );
    new.raw(json!({"get": {"n": 1, "item": "i1", "path": "big.mp4", "offset": 0}}))
        .await;
    match tokio::time::timeout(Duration::from_secs(5), new.recv())
        .await
        .unwrap()
    {
        Some(wire::In::Binary(b)) => assert_eq!(wire::parse_data(&b).unwrap().0, 1),
        other => panic!("the resumed transfer was stopped: {other:?}"),
    }
}

/// Two engines' sides over a real WebRTC data channel (loopback, the fake hub introducing them):
/// screenshots and a note, from the link to the files on disk, with the history on both sides.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_engines_share_screenshots_and_a_note_over_webrtc() {
    let hub = crate::join_net::tests::FakeHub::start().await;
    let app = shots();
    let b = create_body(json!([media(&app), {"kind": "note", "text": "Have fun"}]));
    let items = build_all(None, &b, &tmp("staging")).await.unwrap();
    let v = register(&b, items, None, None, Some(hub.url.clone())).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    // The room on the hub, then the link.
    let mut url = String::new();
    for _ in 0..200 {
        let (_, v) = body(get_one(P(id.clone())).await).await;
        if v["works"] == "anywhere" && v["hub_state"] == "hosted" {
            url = v["url"].as_str().unwrap().to_string();
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        url.starts_with(&crate::join_net::Kind::Share.page()),
        "{url}"
    );
    assert!(!url.contains("k="), "no secret in the link");
    // The friend's engine opens it.
    let (_, r) = body(
        receive_open(Json(ShareOpenBody {
            link: url,
            name: Some("Alex".into()),
        }))
        .await,
    )
    .await;
    let rid_rx = r["id"].as_str().unwrap().to_string();
    let rx_view = || async { body(receive_get(P(rid_rx.clone())).await).await.1 };
    let mut view = Value::Null;
    for _ in 0..400 {
        view = rx_view().await;
        if view["state"] == "offered" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(view["state"], "offered", "{view}");
    assert_eq!(view["from"], "Sam");
    assert_eq!(view["items"].as_array().unwrap().len(), 2);
    // While the person looks at the offer, the connection rests (it went round and round, a
    // whole processor core, from the moment it was open).
    let turns = || client::TURNS.load(Ordering::Relaxed);
    let before = turns();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let went = turns() - before;
    assert!(went < 700, "{went} turns in half a second");
    let dest = tmp("rtc-dest");
    let (s, _) = body(
        receive_accept(
            P(rid_rx.clone()),
            Json(ShareAcceptBody {
                items: vec!["i1".into(), "i2".into()],
                dest: Some(dest.to_string_lossy().into_owned()),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // The sender sees who asks, for what.
    let req = until_request(&id, "asking").await;
    let (_, sv) = body(get_one(P(id.clone())).await).await;
    assert_eq!(sv["requests"][0]["name"], "Alex");
    assert_eq!(
        sv["requests"][0]["wants_names"],
        json!(["My Game screenshots and clips", "Note"])
    );
    assert_eq!(decide_on(&id, req, true).await, StatusCode::OK);
    for _ in 0..800 {
        view = rx_view().await;
        if matches!(view["state"].as_str(), Some("done" | "failed")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(view["state"], "done", "{view}");
    let rec = view["received"].as_array().unwrap();
    let app_dir = PathBuf::from(
        rec.iter().find(|r| r["item"] == "i1").unwrap()["path"]
            .as_str()
            .unwrap(),
    );
    same(&app, &app_dir);
    let note = rec.iter().find(|r| r["item"] == "i2").unwrap();
    assert_eq!(
        std::fs::read_to_string(Path::new(note["path"].as_str().unwrap()).join("note.txt"))
            .unwrap(),
        "Have fun"
    );
    let (_, d) = body(receive_data(P((rid_rx.clone(), "i2".into()))).await).await;
    assert_eq!(d["files"]["note.txt"], "Have fun");
    // A note is not a save, whatever is asked of it.
    let r = apply::receive_use_save(
        state(),
        P(rid_rx.clone()),
        Json(
            serde_json::from_value(json!({"addr": "127.0.0.1", "user": "10c8cf6e", "item": "i2"}))
                .unwrap(),
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    // Both sides: done, in the history.
    until_request(&id, "done").await;
    // The receiving side writes its history entry a moment after the request reads "done": both
    // entries are waited for (a busy CI runner read the list in between).
    let has = |all: &serde_json::Value, dir: &str, name: &str| {
        all["history"].as_array().is_some_and(|h| {
            h.iter()
                .any(|e| e["dir"] == dir && e["name"] == name && e["state"] == "done")
        })
    };
    let mut all = body(list().await).await.1;
    for _ in 0..100 {
        if has(&all, "sent", "Alex") && has(&all, "received", "Sam") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        all = body(list().await).await.1;
    }
    assert!(has(&all, "sent", "Alex"), "{all}");
    assert!(has(&all, "received", "Sam"), "{all}");
    assert!(view["dest"]
        .as_str()
        .is_some_and(|d| Path::new(d).join("share.json").exists()));
    let _ = cancel(P(id)).await;
}

/// A listing longer than a message goes in parts to a receiver that reads them; to an older one
/// it goes whole on the home network, as it did.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_listing_goes_in_parts_to_a_receiver_that_reads_them() {
    let app = tmp("many");
    let long = "x".repeat(180);
    for n in 0..400 {
        std::fs::write(app.join(format!("{n:03}{long}.jpg")), [n as u8]).unwrap();
    }
    let (id, room) = share_of(json!([media(&app)]), false).await;
    // This build's receiver: it all arrives.
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let dest = tmp("parts");
    let id2 = id.clone();
    tokio::spawn(async move {
        let rid = until_request(&id2, "asking").await;
        decide_on(&id2, rid, true).await;
    });
    let rx_sh = sh.clone();
    let recv = tokio::spawn(async move { wire::receive(link, &room, "A", rx_sh, &mut rx).await });
    until_rx(&sh, "offered").await;
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: dest.clone(),
    })
    .unwrap();
    let end = tokio::time::timeout(Duration::from_secs(60), recv)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(end, RxEnd::Done, "{:?}", sh.lock().unwrap().error);
    let got = sh.lock().unwrap().received[0].1.clone();
    same(&app, &got);
    // An older receiver (no `parts` in its hello) on the home network: the listing whole.
    let room = with_share(&id, |e| e.room_id().to_string()).unwrap();
    let (sock, mut old) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    old.raw(json!({"hello": {"v": 1, "room": room, "name": "B"}}))
        .await;
    let offer = texts_until(&mut old, "\"offer\"").await;
    assert_eq!(offer.len(), 1);
    old.raw(json!({"accept": {"items": ["i1"]}})).await;
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let msgs = texts_until(&mut old, "\"allowed\"").await;
    assert!(msgs.iter().all(|t| !t.starts_with("{\"part\"")), "whole");
    assert!(msgs.last().unwrap().len() > 64 * 1024);
    let _ = cancel(P(id)).await;
}

/// The sender's messages to a receiver, as text, until `until` is in one.
async fn texts_until(link: &mut wire::MemLink, until: &str) -> Vec<String> {
    use wire::Link;
    let mut out = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(10), link.recv())
            .await
            .unwrap()
        {
            Some(wire::In::Text(t)) => {
                let end = t.contains(until);
                out.push(t);
                if end {
                    return out;
                }
            }
            Some(_) => {}
            None => panic!("closed before {until}: {out:?}"),
        }
    }
}

/// The app opening a link the hub can't reach asks the sender's engine on the home network.
#[tokio::test]
async fn a_link_with_only_a_home_network_hint_is_read() {
    let l =
        client::parse_link("http://192.168.1.10:19310/share#room=AbCdEfGhIjKlMnOpQrStUv").unwrap();
    assert!(l.hub.is_none());
    assert_eq!(
        client::lan_signal(l.lan.as_deref().unwrap()).as_deref(),
        Some("ws://192.168.1.10:19310/api/join/signal")
    );
}

/// A sender that offers one 10-byte file, allows it, takes the `get` and then says nothing. Holds
/// the connection open until `hold` is dropped.
async fn silent_sender(mut sock: wire::MemSocket, hold: tokio::sync::oneshot::Receiver<()>) {
    use crate::join::GuestSocket;
    use axum::extract::ws::Message;
    async fn next(sock: &mut wire::MemSocket) -> Value {
        loop {
            match sock.recv().await {
                Some(Ok(Message::Text(t))) => {
                    break serde_json::from_str::<Value>(t.as_str()).unwrap()
                }
                Some(_) => continue,
                None => panic!("the receiver left"),
            }
        }
    }
    assert!(next(&mut sock).await.get("hello").is_some());
    let offer = json!({"offer": {"from": "S", "title": "t", "app": "ps4upload", "items": [
        {"id": "i1", "kind": "media", "name": "thing", "size": 10, "files": 1}
    ]}});
    sock.send(wire::text(offer)).await.unwrap();
    assert!(next(&mut sock).await.get("accept").is_some());
    let allowed = json!({"allowed": {"token": "tok", "files": [
        {"item": "i1", "path": "a.jpg", "size": 10}
    ]}});
    sock.send(wire::text(allowed)).await.unwrap();
    assert!(next(&mut sock).await.get("get").is_some());
    let _ = hold.await;
}

/// Cancel used to be looked at only between the sender's messages: with none coming, never.
#[tokio::test]
async fn cancel_ends_a_receive_whose_sender_went_quiet() {
    let (sock, link) = wire::mem_pair();
    let (hold, held) = tokio::sync::oneshot::channel();
    tokio::spawn(silent_sender(sock, held));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sh2 = sh.clone();
    let t = tokio::spawn(async move { wire::receive(link, "room", "A", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    let dest = tmp("quiet");
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: dest.clone(),
    })
    .unwrap();
    until_rx(&sh, "receiving").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    tx.send(RxCmd::Cancel).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), t)
        .await
        .expect("Cancel was not heard while the sender was silent")
        .unwrap();
    assert_eq!(end, wire::RxEnd::Over);
    assert_eq!(sh.lock().unwrap().state, "cancelled");
    drop(hold);
    let _ = std::fs::remove_dir_all(&dest);
}

/// With no Cancel either, a silent sender is a lost connection after the idle wait.
#[tokio::test]
async fn a_receive_gives_up_on_a_sender_silent_for_too_long() {
    let (sock, link) = wire::mem_pair();
    let (hold, held) = tokio::sync::oneshot::channel();
    tokio::spawn(silent_sender(sock, held));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sh2 = sh.clone();
    let t = tokio::spawn(async move {
        wire::receive_with(link, "room", "A", sh2, &mut rx, Duration::from_millis(300)).await
    });
    until_rx(&sh, "offered").await;
    let dest = tmp("idle");
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: dest.clone(),
    })
    .unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), t)
        .await
        .expect("a silent sender held the receive")
        .unwrap();
    assert_eq!(end, wire::RxEnd::Lost);
    drop(hold);
    let _ = std::fs::remove_dir_all(&dest);
}

#[test]
fn a_listing_whose_sizes_wrap_is_more_than_the_offer() {
    assert_eq!(wire::listed_total([4, 6], 10), Some(10));
    // A little slack for a file that grew.
    assert_eq!(wire::listed_total([10, 1 << 20], 10), Some(10 + (1 << 20)));
    assert_eq!(wire::listed_total([10, (1 << 20) + 2], 10), None);
    // 2^64 + 2 bytes: the wrapped sum was 2, and passed.
    assert_eq!(wire::listed_total([u64::MAX, 3], 10), None);
    assert_eq!(wire::listed_total([u64::MAX / 2 + 1; 2], u64::MAX), None);
}

#[test]
fn a_long_name_keeps_its_extension_and_two_alike_stay_two() {
    let long = "x".repeat(300);
    let a = wire::safe_name(&format!("{long}-disc1.pkg"));
    assert!(a.ends_with(".pkg") && a.len() <= wire::NAME_MAX, "{a}");
    // Cut on a character, not in one.
    let jp = wire::safe_name(&format!("{}.pkg", "ゲ".repeat(200)));
    assert!(jp.ends_with(".pkg") && jp.len() <= wire::NAME_MAX);
    assert_eq!(wire::safe_name("Game v1.02.pkg"), "Game v1.02.pkg");
    assert_eq!(wire::safe_name("a:b?.txt"), "a_b_.txt");
    // A Windows device name, whatever its extension or case, is never a name to write to.
    assert_eq!(wire::safe_name("NUL.pkg"), "_NUL.pkg");
    assert_eq!(wire::safe_name("con"), "_con");
    assert_eq!(wire::safe_name("COM1.bin"), "_COM1.bin");
    assert_eq!(wire::safe_name("console.pkg"), "console.pkg");
    // A dot in front is part of the name; a dot or space at the end is not (Windows drops it).
    assert_eq!(wire::safe_name(".nomedia"), ".nomedia");
    assert_eq!(wire::safe_name("._eboot.bin"), "._eboot.bin");
    assert_eq!(wire::safe_name("x. ."), "x");
    assert_eq!(wire::safe_name(" a "), "a");
    assert_eq!(wire::safe_name(".."), "item");
    let dir = std::path::Path::new("/r");
    assert_eq!(
        wire::target(dir, ".config/.hidden").unwrap(),
        std::path::Path::new("/r/.config/.hidden")
    );

    // Under 200 bytes nothing is cut: names that differ after their 80th character stay apart.
    let listed = |path: String| wire::Listed {
        item: "i1".into(),
        path,
        size: 5,
    };
    let dir = PathBuf::from("dest").join("thing");
    let dirs = vec![("i1".to_string(), dir.clone())];
    let p = "p".repeat(90);
    let plan = wire::plan_targets(
        vec![
            listed(format!("{p}-part1.bin")),
            listed(format!("{p}-part2.bin")),
            // Alike once cut to the limit.
            listed(format!("{long}-1.bin")),
            listed(format!("{long}-2.bin")),
            // One file on Windows and macOS.
            listed("Data/Save.dat".into()),
            listed("data/save.dat".into()),
            // Alike once made safe.
            listed("a*b.txt".into()),
            listed("a?b.txt".into()),
        ],
        &dirs,
    )
    .unwrap();
    let keys: std::collections::HashSet<String> = plan
        .iter()
        .map(|(_, t)| t.to_string_lossy().to_lowercase())
        .collect();
    assert_eq!(keys.len(), plan.len(), "two files share a target: {plan:?}");
    for (f, t) in &plan {
        let name = t.file_name().unwrap().to_str().unwrap();
        assert!(name.len() <= wire::NAME_MAX + 5, "{name}");
        let ext = f.path.rsplit('.').next().unwrap();
        assert!(name.ends_with(&format!(".{ext}")), "{name} lost .{ext}");
    }
    assert_eq!(plan[0].1, dir.join(format!("{p}-part1.bin")));
    assert_eq!(plan[7].1, dir.join("a_b (2).txt"));
    // Still refused: a path outside its item, an item not accepted.
    assert_eq!(
        wire::plan_targets(vec![listed("../x".into())], &dirs).unwrap_err(),
        wire::PlanRefused::Unsafe
    );
    assert_eq!(
        wire::plan_targets(vec![listed("x".into())], &[]).unwrap_err(),
        wire::PlanRefused::NotAccepted
    );
}

#[test]
fn a_left_share_is_swept_only_once_no_share_can_still_be_live() {
    assert_eq!(LEFT_SHARE_AGE, MAX_TTL + Duration::from_secs(24 * 3600));
    assert!(LEFT_SHARE_AGE >= Duration::from_secs(8 * 24 * 3600));
}

/// A listing or an offer that isn't what it says: refused before anything is written.
#[tokio::test]
async fn a_sender_that_lies_gets_nothing_written() {
    use crate::join::GuestSocket;
    async fn run(app: &str, kind: &str, path: &str, size: u64) -> (String, PathBuf) {
        let (mut sock, link) = wire::mem_pair();
        let (app, kind, path) = (app.to_string(), kind.to_string(), path.to_string());
        tokio::spawn(async move {
            let _ = sock.recv().await;
            let _ = sock
                .send(wire::text(
                    json!({"offer": {"app": app, "from": "S", "items": [
                    {"id": "i1", "kind": kind, "name": "thing", "size": size, "files": 1}]}}),
                ))
                .await;
            let _ = sock.recv().await;
            let _ = sock
                .send(wire::text(json!({"allowed": {"token": "t", "files": [
                    {"item": "i1", "path": path, "size": size}]}})))
                .await;
            while sock.recv().await.is_some_and(|m| m.is_ok()) {}
        });
        let sh = Arc::new(Mutex::new(RxShared::default()));
        let dest = tmp("lies");
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (sh2, d2) = (sh.clone(), dest.clone());
        let t = tokio::spawn(async move {
            wire::receive_with(link, "room", "A", sh2, &mut rx, Duration::from_secs(1)).await
        });
        for _ in 0..200 {
            if !sh.lock().unwrap().state.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let _ = tx.send(RxCmd::Accept {
            items: vec!["i1".into()],
            dest: d2,
        });
        let _ = t.await;
        let e = sh.lock().unwrap().error.clone().unwrap_or_default();
        (e, dest)
    }
    for (app, kind, path, size, why) in [
        ("ps5upload", "media", "a.jpg", 5, "not made by PS4Upload"),
        ("ps4upload", "media", "run.exe", 5, "doesn't belong"),
        ("ps4upload", "media", "../a.jpg", 5, "doesn't belong"),
        ("ps4upload", "media", "..\\a.jpg", 5, "doesn't belong"),
        ("ps4upload", "media", "C:\\a.jpg", 5, "doesn't belong"),
        ("ps4upload", "save", "SAVE0.bin", 900_000, "doesn't belong"),
        ("ps4upload", "cheats", "payload.elf", 5, "doesn't belong"),
    ] {
        let (e, dest) = run(app, kind, path, size).await;
        assert!(e.contains(why), "{app} {kind} {path}: {e}");
        assert!(std::fs::read_dir(&dest).unwrap().next().is_none(), "{path}");
    }
}

/// A save from one PS4 to a friend's: shared from the stand-in, received, then put over the
/// friend's own save only when asked, with that one backed up first. Cheats the same way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_received_save_and_cheats_go_on_only_when_asked() {
    let mine = TestNode::start().await;
    let from = "/user/home/10c8cf6e/savedata/CUSA00001";
    mine.put(&format!("{from}/sdimg_SAVE0"), vec![1; 3000]);
    mine.put(&format!("{from}/SAVE0.bin"), vec![2; 96]);
    mine.put(&format!("{from}/sdimg_HALF"), vec![3; 10]);
    let cheat = "/data/GoldHEN/cheats/json/CUSA00001_01.00.json";
    mine.put(cheat, b"{}".to_vec());
    let b: ShareCreateBody = serde_json::from_value(json!({
        "title": "Game", "title_id": "CUSA00001", "items": [
            {"kind": "save", "console": "127.0.0.1", "user": "10c8cf6e"},
            {"kind": "cheats", "console": "127.0.0.1", "paths": [cheat]},
    ]}))
    .unwrap();
    let staging = tmp("staging");
    let items = build_all(Some(&mine.client), &b, &staging).await.unwrap();
    assert_eq!(
        items[0].files.len(),
        2,
        "the half save stays: {:?}",
        items[0].files
    );
    // As a receive that has come in.
    let dest = tmp("got");
    std::fs::create_dir_all(dest.join("cheats")).unwrap();
    std::fs::write(dest.join("cheats/CUSA00001_01.00.json"), b"{}").unwrap();
    let id = crate::join_net::random_b64(9).unwrap();
    let off = |i: &Item| wire::Offered {
        id: i.id.clone(),
        kind: i.kind.word().into(),
        name: i.name.clone(),
        title_id: i.title_id.clone(),
        size: i.size(),
        files: 1,
    };
    let sh = Arc::new(Mutex::new(RxShared {
        state: "receiving",
        items: items.iter().map(off).collect(),
        received: vec![
            ("i1".into(), staging.join("i1")),
            ("i2".into(), dest.join("cheats")),
        ],
        ..RxShared::default()
    }));
    with_rx(|v| {
        v.push(Rx {
            id: id.clone(),
            sh: sh.clone(),
            cmd: mpsc::unbounded_channel().0,
            started_ms: 0,
            recorded: true,
        })
    });
    let theirs = TestNode::start().await;
    theirs.put("/user/home/10000001/friends.dat", vec![0]);
    let mut st = crate::tests::state(Some(theirs.client.clone()));
    st.data_dir = Some(tmp("data"));
    let use_save = |user: &str| {
        let b = json!({"addr": "127.0.0.1", "user": user, "item": "i1"});
        apply::receive_use_save(
            State(st.clone()),
            P(id.clone()),
            Json(serde_json::from_value(b).unwrap()),
        )
    };
    // Not before it is all here.
    assert_eq!(use_save("10000001").await.status(), StatusCode::CONFLICT);
    sh.lock().unwrap().state = "done";
    // Not for a user with no such save, nor somewhere that isn't a user.
    let (s, v) = body(use_save("10000001").await).await;
    assert_eq!(
        (s, v["reason"].as_str()),
        (StatusCode::CONFLICT, Some("no_matching_save"))
    );
    assert_eq!(use_save("../../x").await.status(), StatusCode::BAD_REQUEST);
    let own = "/user/home/10000001/savedata/CUSA00001";
    theirs.put(&format!("{own}/sdimg_SAVE0"), vec![8; 500]);
    theirs.put(&format!("{own}/SAVE0.bin"), vec![9; 96]);
    // The safety backup can't be made (its folder is taken): nothing is restored, and the copy
    // made for it does not stay among the save backups.
    let backups = st.data_dir.clone().unwrap().join("save-backups/CUSA00001");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let taken: Vec<PathBuf> = (now..now + 30)
        .map(|t| backups.join(format!("{}-before-restore", crate::saves::stamp_at(t))))
        .collect();
    for t in &taken {
        std::fs::create_dir_all(t).unwrap();
    }
    let (s, v) = body(use_save("10000001").await).await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
    for t in &taken {
        std::fs::remove_dir(t).unwrap();
    }
    let left: Vec<_> = std::fs::read_dir(&backups)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
    let (s, v) = body(use_save("10000001").await).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["users"], json!(["10000001"]));
    assert_eq!(v["transfers"].as_array().unwrap().len(), 2, "{v}");
    // Their own save is safe on their computer.
    let safety = Path::new(v["safety_backup"].as_str().unwrap()).join("10000001");
    assert_eq!(
        std::fs::read(safety.join("sdimg_SAVE0")).unwrap(),
        vec![8; 500]
    );
    let cheats = apply::receive_use_cheats(
        State(st.clone()),
        P(id.clone()),
        Json(serde_json::from_value(json!({"addr": "127.0.0.1", "item": "i2"})).unwrap()),
    )
    .await;
    let (s, v) = body(cheats).await;
    assert_eq!((s, &v["files"]), (StatusCode::OK, &json!(1)), "{v}");
    for _ in 0..200 {
        if theirs.file(cheat).is_some()
            && theirs.file(&format!("{own}/sdimg_SAVE0")) == Some(vec![1; 3000])
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(theirs.file(cheat).as_deref(), Some(&b"{}"[..]));
    assert_eq!(
        theirs.file(&format!("{own}/sdimg_SAVE0")),
        Some(vec![1; 3000])
    );
    assert_eq!(theirs.file(&format!("{own}/SAVE0.bin")), Some(vec![2; 96]));
}

/// A file on the PS4 that got shorter since it was shared: the friend is told at once, instead of
/// waiting for the rest of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_that_got_shorter_on_the_ps4_ends_the_receive_plainly() {
    let node = TestNode::start().await;
    let shot = "/user/av_contents/photo/Game/a.jpg";
    node.put(shot, vec![7; 300_000]);
    let b = create_body(json!([{"kind": "media", "console": "127.0.0.1", "paths": [shot]}]));
    let items = build_all(Some(&node.client), &b, &tmp("st")).await.unwrap();
    let v = register(&b, items, None, None, None).unwrap();
    let (id, room) = (v["id"].as_str().unwrap().to_string(), v["room"].clone());
    let room = room.as_str().unwrap().to_string();
    node.put(shot, vec![7; 1000]);
    let (sock, link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sh2 = sh.clone();
    let t = tokio::spawn(async move { wire::receive(link, &room, "A", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    let dest = tmp("short");
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: dest.clone(),
    })
    .unwrap();
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let end = tokio::time::timeout(Duration::from_secs(30), t)
        .await
        .expect("the receive waits for bytes that never come")
        .unwrap();
    assert_eq!(end, RxEnd::Over);
    let s = sh.lock().unwrap();
    assert!(
        s.error.as_deref().is_some_and(|e| e.contains("changed")),
        "{s:?}"
    );
    let _ = std::fs::remove_dir_all(&dest);
}

/// A hub that takes the connection and never says anything: Cancel is heard all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_is_heard_while_a_link_is_being_opened() {
    let quiet = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hub = quiet.local_addr().unwrap();
    let link = format!("https://x/share/#room=AbCdEfGhIjKlMnOpQrStUv&fp=AA&hub={hub}");
    let (s, v) = body(receive_open(Json(ShareOpenBody { link, name: None })).await).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    // It is connected, and waits.
    let _held = quiet.accept().await.unwrap();
    let _ = receive_cancel(P(id.clone())).await;
    let mut state = Value::Null;
    for _ in 0..100 {
        state = body(receive_get(P(id.clone())).await).await.1["state"].clone();
        if state == "cancelled" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(state, "cancelled");
}

/// Two receives from one friend accepted in the same second: each has its own folder, and a
/// second press on one changes nothing.
#[tokio::test]
async fn two_receives_accepted_at_once_never_share_a_folder() {
    let base = tmp("claims");
    let mut keep = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let id = crate::join_net::random_b64(9).unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        keep.push(rx);
        with_rx(|v| {
            v.push(Rx {
                id: id.clone(),
                sh: Arc::new(Mutex::new(RxShared {
                    state: "offered",
                    from: "Sam".into(),
                    title: "Game".into(),
                    ..RxShared::default()
                })),
                cmd: tx,
                started_ms: 0,
                recorded: true,
            })
        });
        ids.push(id);
    }
    let accept = |id: &str| {
        receive_accept(
            P(id.to_string()),
            Json(ShareAcceptBody {
                items: vec!["i1".into()],
                dest: Some(base.to_string_lossy().into_owned()),
            }),
        )
    };
    let dest_of = |id: &str| {
        with_rx(|v| {
            let r = v.iter().find(|r| r.id == id).unwrap();
            let d = r.sh.lock().unwrap().dest.clone();
            d
        })
    };
    assert_eq!(accept(&ids[0]).await.status(), StatusCode::OK);
    assert_eq!(accept(&ids[1]).await.status(), StatusCode::OK);
    let (a, b) = (dest_of(&ids[0]).unwrap(), dest_of(&ids[1]).unwrap());
    assert_ne!(a, b);
    assert!(a.is_dir() && b.is_dir());
    for rx in &mut keep {
        assert!(matches!(rx.try_recv(), Ok(RxCmd::Accept { .. })));
    }
    // Pressed again: refused, and no third folder.
    assert_eq!(accept(&ids[0]).await.status(), StatusCode::CONFLICT);
    assert!(keep[0].try_recv().is_err());
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 2);
    with_rx(|v| v.retain(|r| !ids.contains(&r.id)));
    let _ = std::fs::remove_dir_all(&base);
}

/// A friend on the home network who vanishes while the sender decides (no close ever comes) does
/// not stay among those who ask; one who is still there does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_friend_who_vanished_stops_asking() {
    let b = create_body(json!([{"kind": "note", "text": "Hi"}]));
    let items = build_all(None, &b, &tmp("st")).await.unwrap();
    let v = register(&b, items, None, None, None).unwrap();
    let (id, room) = (v["id"].as_str().unwrap().to_string(), v["room"].clone());
    let mut links = Vec::new();
    for _ in 0..2 {
        let (sock, mut link) = wire::mem_pair();
        tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
        link.raw(json!({"hello": {"v": 1, "room": room, "name": "Sam"}}))
            .await;
        link.raw(json!({"accept": {"items": ["i1"]}})).await;
        links.push(link);
    }
    let states = || {
        with_share(&id, |e| {
            e.m.requests.iter().map(|r| r.state).collect::<Vec<_>>()
        })
        .unwrap()
    };
    // The first link is read (a socket that answers pings), the second never again.
    let mut here = links.remove(0);
    tokio::spawn(async move { while wire::Link::recv(&mut here).await.is_some() {} });
    for _ in 0..200 {
        if states().contains(&ReqState::Left) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut seen = states();
    seen.sort_by_key(|s| s.word());
    assert_eq!(seen, [ReqState::Asking, ReqState::Left]);
    cancel(P(id)).await;
}

/// Internet invites turned off after a link was made: it leaves the hub and works on the home
/// network only, under the same room.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_made_before_internet_invites_were_turned_off_leaves_the_hub() {
    let hub = crate::join_net::tests::FakeHub::start().await;
    let b = create_body(json!([{"kind": "note", "text": "Hi"}]));
    let items = build_all(None, &b, &tmp("st")).await.unwrap();
    let lan = Some("http://192.168.1.10:19310/share".to_string());
    let v = register(&b, items, None, lan, Some(hub.url.clone())).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let wait = |want: &'static str| {
        let id = id.clone();
        async move {
            for _ in 0..200 {
                let (_, v) = body(get_one(P(id.clone())).await).await;
                if v["hub_state"] == want {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("the room is never {want}");
        }
    };
    let before = wait("hosted").await;
    assert_eq!(before["works"], "anywhere");
    with_share(&id, Entry::leave_internet);
    let (_, now) = body(get_one(P(id.clone())).await).await;
    assert_eq!(
        (&now["works"], &now["url"]),
        (&"wifi".into(), &now["lan_url"])
    );
    assert_eq!(
        now["room"], before["room"],
        "the home network's link still opens it"
    );
    let ended = || with_share(&id, |e| e.room.as_ref().is_some_and(|r| r.ended())).unwrap();
    for _ in 0..200 {
        if ended() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(ended(), "still on the hub");
    cancel(P(id)).await;
}

/// The sender's signalling socket on the home network, on this computer. `old`: as an engine from
/// before 0.0.36 answers a share's room.
async fn home_signal(old: bool) -> String {
    use axum::routing::get;
    let route = if old {
        get(|up: WebSocketUpgrade| async {
            up.on_upgrade(|mut s| async move {
                let _ = s.recv().await;
                let _ = s
                    .send(wire::text(json!({"t": "error", "why": "no_room"})))
                    .await;
            })
        })
    } else {
        get(crate::join::signal)
    };
    let app = axum::Router::new().route("/api/join/signal", route);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = l.local_addr().unwrap();
    tokio::spawn(async move {
        let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
        axum::serve(l, app).await.unwrap();
    });
    at.to_string()
}

/// With no hub at all: the home network's link names the sender's certificate, their engine
/// introduces the two, and the files go only over a connection with that certificate.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn on_the_home_network_the_senders_certificate_is_checked() {
    let app = shots();
    let b = create_body(json!([media(&app)]));
    let items = build_all(None, &b, &tmp("st")).await.unwrap();
    let lan = Some("http://192.168.1.10:19310/share".to_string());
    let v = register(&b, items, None, lan, None).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let link = client::parse_link(v["url"].as_str().unwrap()).unwrap();
    assert_eq!(link.fp, crate::join_net::fingerprint(), "{v}");
    let open = |link: client::ShareLink, at: String| async move {
        let tcp = tokio::net::TcpStream::connect(&at).await.unwrap();
        client::introduce_at(&link, &format!("ws://{at}/api/join/signal"), tcp).await
    };
    let at = home_signal(false).await;

    // Another computer's certificate: refused before a word is said.
    let mut other = link.clone();
    other.fp = Some(format!("00:{}", &link.fp.as_deref().unwrap()[3..]));
    let e = open(other, at.clone()).await.err();
    assert_eq!(e.as_deref(), Some(client::WRONG_CERTIFICATE));
    // A room that isn't there is an ended link; an older engine can't show whose it is.
    let mut gone = link.clone();
    gone.room = "AbCdEfGhIjKlMnOpQrStUv".into();
    let e = open(gone, at.clone()).await.err().unwrap();
    assert!(e.contains("isn't open"), "{e}");
    let e = open(link.clone(), home_signal(true).await).await.err();
    assert_eq!(e.as_deref(), Some(client::UNVERIFIED));

    let conn = open(link.clone(), at).await.ok().unwrap();
    let sh = Arc::new(Mutex::new(RxShared::default()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sh2 = sh.clone();
    let t =
        tokio::spawn(async move { wire::receive(conn, &link.room, "Alex", sh2, &mut rx).await });
    until_rx(&sh, "offered").await;
    tx.send(RxCmd::Accept {
        items: vec!["i1".into()],
        dest: tmp("home"),
    })
    .unwrap();
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let end = tokio::time::timeout(Duration::from_secs(60), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(end, RxEnd::Done, "{:?}", sh.lock().unwrap().error);
    let got = sh.lock().unwrap().received[0].1.clone();
    same(&app, &got);
    let _ = cancel(P(id)).await;
}

/// A home-network link from an older version names no certificate: said at once, with a word the
/// app knows, and nothing is connected to.
#[tokio::test]
async fn a_link_that_names_no_certificate_is_refused_with_a_reason() {
    let link = "http://192.168.1.10:19310/share#room=AbCdEfGhIjKlMnOpQrStUv".to_string();
    let (s, v) = body(receive_open(Json(ShareOpenBody { link, name: None })).await).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["reason"], "unverified_sender", "{v}");
    assert!(v["error"].as_str().unwrap().contains("older version"));
}

/// An allowed friend who keeps asking for files outside the share is let go, and the token that
/// let them in works no more.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asking_again_and_again_for_what_is_not_shared_ends_it() {
    let (id, room) = share_of(json!([{"kind": "note", "text": "Hi"}]), true).await;
    let (sock, mut link) = wire::mem_pair();
    tokio::spawn(wire::sender_session(sock, Arc::new(Registry), None));
    link.raw(json!({"hello": {"v": 1, "room": room, "name": "Eve"}}))
        .await;
    link.raw(json!({"accept": {"items": ["i1"]}})).await;
    let rid = until_request(&id, "asking").await;
    decide_on(&id, rid, true).await;
    let told = texts_until(&mut link, "\"allowed\"").await;
    let v: Value = serde_json::from_str(told.last().unwrap()).unwrap();
    let token = v["allowed"]["token"].as_str().unwrap().to_string();
    let get = |path: &str| json!({"get": {"n": 1, "item": "i1", "path": path, "offset": 0}});
    // One refusal is no end: what is shared still goes.
    link.raw(get("secret.txt")).await;
    texts_until(&mut link, "not_in_manifest").await;
    link.raw(get("note.txt")).await;
    texts_until(&mut link, "\"eof\"").await;
    for _ in 1..machine::REFUSED_MAX {
        link.raw(get("secret.txt")).await;
    }
    let said = texts_until(&mut link, "\"cancelled\"").await;
    let refused = said
        .iter()
        .filter(|t| t.contains("not_in_manifest"))
        .count();
    assert_eq!(refused as u32, machine::REFUSED_MAX - 1);
    until_request(&id, "cancelled").await;
    let r = with_share(&id, |e| e.m.resume(Instant::now(), &token)).unwrap();
    assert!(r.is_err(), "{r:?}");
}
