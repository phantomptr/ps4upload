// join.rs's end-to-end tests for players (included into `join::tests::guests`, for its fakes):
// a guest asks, is let in on the PS4's one controller (Player 1, the session's), plays, drops,
// comes back, is kicked; play again with a pass. The session is room_rp.rs's stand-in, so every
// state the PS4 would be sent is seen; nothing here touches a console.

use super::*;
use crate::room_rp::{test_live, LIVE_TEST_LOCK};
use ps4upload_rp::button as rp;

async fn open_now(console: &str) -> Response {
    let (ci, h) = local();
    open(
        ci,
        h,
        Json(AddrBody {
            addr: console.into(),
            room: None,
        }),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guests_join_play_come_back_and_are_let_go() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    // Blocking on (the PS4 default): PS and Share are taken from the guest on the controller.
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        block_system_buttons: true,
        ..Settings::default()
    });
    let console = "10.77.0.1";
    let f = Arc::new(FakeHelper::default());
    set_helper(console, f.clone());
    let url = serve().await;

    // Not playing: nothing to open.
    set_live(console, 0);
    assert_eq!(open_now(console).await.status(), StatusCode::CONFLICT);
    set_live(console, 1);
    let live = test_live::Session::start(console);
    let s = body(open_now(console).await).await;
    assert_eq!(s["open"], true);
    // The names the app's panel reads: renaming one here breaks the panel.
    for k in ["pending", "guests", "settings", "ws", "playing"] {
        assert!(!s[k].is_null(), "{k} missing: {s}");
    }
    for k in ["url", "urls", "code", "expires_in_s"] {
        assert!(!s["invite"][k].is_null(), "invite.{k} missing: {s}");
    }
    let key = s["invite"]["key"].as_str().unwrap().to_string();
    let code = s["invite"]["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), CODE_LEN);

    // A wrong key is refused at once.
    let mut g = guest(
        &url,
        serde_json::json!({"hello": {"invite": "00ff", "name": "X"}}),
    )
    .await;
    assert_eq!(next(&mut g).await["why"], "key");

    // Sam asks with the link and is allowed: the PS4's controller (Player 1), nobody on the
    // host's side using it.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam", "caps": ["viewers"]}}),
    )
    .await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    // The console shows the ask too (the host may be in a game).
    until("the TV notice", || {
        f.toasts
            .lock()
            .unwrap()
            .iter()
            .any(|(t, _)| t == "Sam wants to join Play Together")
    })
    .await;
    allow_next(console, true).await;
    let j = next(&mut sam).await;
    assert_eq!(j["stage"], "joined", "{j}");
    assert_eq!(j["player"], STREAM_SEAT);
    let token = j["token"].as_str().unwrap().to_string();
    let sam_id = host_state(console).await["guests"][0]["id"].as_u64().unwrap();
    assert_eq!(live.seat(), sam_id);
    assert!(
        !f.log()
            .iter()
            .any(|l| l.starts_with("open") || l.starts_with("state")),
        "no helper pad on a PS4: {:?}",
        f.log()
    );

    // PS and Share are taken from the first frame.
    use vpad::app_button as app;
    sam.send(TMsg::Binary(
        frame(1, app::PS | app::RIGHT, &[], None).into(),
    ))
    .await
    .unwrap();
    until("PS stripped from the start", || {
        live.sent().iter().any(|s| s.buttons == rp::DPAD_RIGHT)
    })
    .await;
    sam.send(TMsg::Binary(
        frame(2, app::PS | app::SHARE | app::CROSS, &[], None).into(),
    ))
    .await
    .unwrap();
    until("PS and Share stripped", || {
        live.sent().iter().any(|s| s.buttons == rp::CROSS)
    })
    .await;
    assert!(!live
        .sent()
        .iter()
        .any(|s| s.buttons & (rp::PS | rp::SHARE) != 0));
    // The frame's triggers reach the controller as they are.
    assert!(live.sent().iter().any(|s| s.l2 == 50 && s.r2 == 60));

    // Ping is answered with its own value.
    sam.send(TMsg::Text(r#"{"ping":42}"#.into())).await.unwrap();
    assert_eq!(next_with(&mut sam, "pong").await["pong"], 42);

    // The controller is Sam's: one who asks to play is told the room is full at once; a code join
    // (any case, with a dash) to watch asks; the host says no.
    let typed = format!("{}-{}", &code[..3], &code[3..]).to_lowercase();
    let mut old = guest(
        &url,
        serde_json::json!({"hello": {"code": typed, "name": "Old"}}),
    )
    .await;
    assert_eq!(next(&mut old).await["why"], "full");
    let mut ann = guest(
        &url,
        serde_json::json!({"hello": {"code": typed, "name": "Ann", "caps": ["viewers"], "role": "viewer"}}),
    )
    .await;
    let v = next(&mut ann).await;
    assert_eq!(v["stage"], "asking", "{v}");
    allow_next(console, false).await;
    assert_eq!(next(&mut ann).await["why"], "denied");

    // A "Playing nearby" join carries no credential: a Private room takes none.
    let mut bo = guest(&url, serde_json::json!({"hello": {"name": "Bo"}})).await;
    let v = next(&mut bo).await;
    assert_eq!(
        (&v["stage"], &v["why"]),
        (&"refused".into(), &"not_listed".into()),
        "{v}"
    );

    // Sam's Wi-Fi drops: the controller lets go, the place waits for them.
    drop(sam);
    until("let go", || live.merged() == ControllerState::default()).await;
    until("reconnecting", || {
        with_party(&host_key(console), |p| p.guests.first().map(|g| g.state())).flatten()
            == Some("reconnecting")
    })
    .await;
    assert_eq!(host_state(console).await["players_in"], 1);
    assert_eq!(live.seat(), sam_id, "the controller is kept for them");

    // Sam comes back with the token: the same place, no asking.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"resume": token, "name": "Sam"}}),
    )
    .await;
    let j = next(&mut sam).await;
    assert_eq!(
        (j["stage"].as_str(), j["player"].as_u64()),
        (Some("joined"), Some(u64::from(STREAM_SEAT))),
        "{j}"
    );
    // A second socket with the same token replaces the first.
    let mut sam2 = guest(&url, serde_json::json!({"hello": {"resume": token}})).await;
    assert_eq!(next(&mut sam2).await["stage"], "joined");
    assert_eq!(next_with(&mut sam, "bye").await["bye"], "replaced");

    // The host stops: Sam is told; then plays again within the minute and Sam comes back.
    set_live(console, 0);
    assert_eq!(next_with(&mut sam2, "bye").await["bye"], "host_stopped");
    let s = host_state(console).await;
    assert_eq!(
        (s["playing"].as_bool(), s["players_in"].as_u64()),
        (Some(false), Some(1))
    );
    // The host's panel opens again while their stream restarts: the party that waits for them,
    // with its invite, not `not_playing`.
    let r = open_now(console).await;
    assert_eq!(r.status(), StatusCode::OK);
    let s = body(r).await;
    assert_eq!(
        (s["open"].as_bool(), s["players_in"].as_u64()),
        (Some(true), Some(1)),
        "{s}"
    );
    assert_eq!(s["invite"]["key"], key.as_str());
    let mut sam3 = guest(
        &url,
        serde_json::json!({"hello": {"resume": token, "caps": ["viewers"]}}),
    )
    .await;
    assert_eq!(next(&mut sam3).await["stage"], "waiting");
    // A new session's controller is the host's (their page attaches to it): Sam, whose page can
    // watch, comes back watching, never let go; the host passes it to them again.
    set_live(console, 2);
    let j = next(&mut sam3).await;
    assert_eq!(j["stage"], "joined", "{j}");
    assert_eq!((&j["role"], &j["player"]), (&"viewer".into(), &0.into()), "{j}");
    assert_eq!(live.seat(), 0);
    let (ci, h) = local();
    let r = seat(
        ci,
        h,
        Json(
            serde_json::from_value(serde_json::json!({"addr": console, "id": sam_id, "to": "pass"}))
                .unwrap(),
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    until("the controller is Sam's again", || live.seat() == sam_id).await;

    // Kicked: told, the controller let go, the token void.
    let (ci, h) = local();
    let r = body(
        kick(
            ci,
            h,
            Json(KickBody {
                addr: console.into(),
                player: Some(STREAM_SEAT),
                id: None,
                block: None,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(next_with(&mut sam3, "bye").await["bye"], "kicked");
    until("the controller is free", || live.seat() == 0).await;
    let mut again = guest(&url, serde_json::json!({"hello": {"resume": token}})).await;
    assert_eq!(next(&mut again).await["why"], "expired");

    // Closed: invites stop working.
    let (ci, h) = local();
    let s = body(
        close(
            ci,
            h,
            Query(Default::default()),
            Json(CloseBody {
                addr: console.into(),
                confirm_friends: true,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(s["open"], false);
    let mut late = guest(&url, serde_json::json!({"hello": {"invite": key}})).await;
    let why = next(&mut late).await["why"].clone();
    assert!(why == "key" || why == "closed", "{why}");
    set_live(console, 0);
    link::TEST_PORTS.lock().unwrap().take();
}

/// Play again (join_friends.rs): a guest who asked for a pass gets one, and later comes back with
/// it, also with Play Together closed; the host decides whenever the room was closed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn friends_play_again() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.31";
    let url = serve().await;
    set_live(console, 1);
    let live = test_live::Session::start(console);
    let s = body(open_now(console).await).await;
    let key = s["invite"]["key"].as_str().unwrap().to_string();

    // Asked for a pass: "joined" carries one; they play on the controller.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam", "remember": true}}),
    )
    .await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    allow_next(console, true).await;
    let j = next(&mut sam).await;
    assert_eq!(j["stage"], "joined", "{j}");
    assert_eq!(j["player"], STREAM_SEAT, "{j}");
    let pass = j["friend"].as_str().unwrap().to_string();
    assert_eq!(pass.len(), 43);
    sam.send(TMsg::Text(r#"{"leave":1}"#.into())).await.unwrap();
    drop(sam);
    until("the controller is free", || live.seat() == 0).await;

    // The first ask the host sees, once it is there.
    let first_ask = || async {
        for _ in 0..200 {
            let s = host_state(console).await;
            if let Some(a) = s["pending"].as_array().and_then(|a| a.first()) {
                return a.clone();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no ask in time");
    };

    // Without asking for one: none. And nothing says Kim played here before.
    let mut kim = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Kim"}}),
    )
    .await;
    assert_eq!(next(&mut kim).await["stage"], "asking");
    let a = first_ask().await;
    assert!(a["friend"].is_null(), "no pass, no proof: {a}");
    allow_next(console, true).await;
    let j = next(&mut kim).await;
    assert_eq!(j["stage"], "joined", "{j}");
    assert!(j.get("friend").is_none(), "{j}");
    kim.send(TMsg::Text(r#"{"leave":1}"#.into())).await.unwrap();
    drop(kim);
    until("the controller is free", || live.seat() == 0).await;

    // Sam comes back with a new invite and shows the pass with it: in without asking, and no
    // second pass is made.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam", "remember": true, "again": pass}}),
    )
    .await;
    let j = next(&mut sam).await;
    assert_eq!(j["stage"], "joined", "{j}");
    assert!(j.get("friend").is_none(), "a pass is not given again: {j}");
    sam.send(TMsg::Text(r#"{"leave":1}"#.into())).await.unwrap();
    drop(sam);
    until("the controller is free", || live.seat() == 0).await;
    // Somebody else's made-up pass beside the invite proves nothing.
    let mut eve = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam", "pass": "B".repeat(43)}}),
    )
    .await;
    assert_eq!(next(&mut eve).await["stage"], "asking");
    let a = first_ask().await;
    assert!(a["friend"].is_null(), "{a}");
    allow_next(console, false).await;
    assert_eq!(next(&mut eve).await["why"], "denied");
    drop(eve);

    // The room is open and people you've played with get in without asking: Sam's pass, with no
    // name, lets them straight in by Sam's name.
    tokio::time::sleep(crate::join_friends::AGAIN_GAP).await;
    let mut sam = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
    let j = next(&mut sam).await;
    assert_eq!(j["stage"], "joined", "{j}");
    let s = host_state(console).await;
    let here = s["guests"]
        .as_array()
        .and_then(|g| g.iter().find(|g| g["connected"] == true))
        .unwrap_or_else(|| panic!("nobody is in: {s}"));
    assert_eq!(here["name"], "Sam", "{s}");
    assert!(here["friend"].is_object(), "{s}");
    assert!(j.get("friend").is_none(), "a pass is not given again: {j}");
    sam.send(TMsg::Text(r#"{"leave":1}"#.into())).await.unwrap();
    drop(sam);

    // The host closes Play Together; Sam asks again: it opens for the ask, and the host is
    // asked whatever the switch says. The ask says who it is.
    close_party(console);
    tokio::time::sleep(crate::join_friends::AGAIN_GAP).await;
    let mut sam = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    let a = first_ask().await;
    assert_eq!(a["came"], "again", "{a}");
    assert_eq!(a["name"], "Sam", "{a}");
    assert!(a["friend"].is_object(), "{a}");
    allow_next(console, true).await;
    let j = next(&mut sam).await;
    assert_eq!(j["stage"], "joined", "{j}");
    sam.send(TMsg::Text(r#"{"leave":1}"#.into())).await.unwrap();
    drop(sam);

    // Closed again; the host now wants to be asked, and says no: Play Together closes again.
    close_party(console);
    {
        let mut g = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = g.clone().unwrap_or_default();
        st.room.approval.friends = false;
        *g = Some(st);
    }
    tokio::time::sleep(crate::join_friends::AGAIN_GAP).await;
    let mut sam = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    // Straight away again from other sockets: a few are a person (a retry, a double press)...
    let mut extra = Vec::new();
    for _ in 1..crate::join_friends::AGAIN_BURST {
        let mut q = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
        assert_eq!(next(&mut q).await["stage"], "asking");
        extra.push(q);
    }
    // ...more are too soon.
    let mut quick = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
    assert_eq!(next(&mut quick).await["why"], "slow_down");
    drop(extra);
    until("the extra asks are gone", || {
        with_party(&host_key(console), |p| p.pending.len()) == Some(1)
    })
    .await;
    allow_next(console, false).await;
    assert_eq!(next(&mut sam).await["why"], "denied");
    until("Play Together closed again", || {
        with_party(&host_key(console), |_| ()).is_none()
    })
    .await;

    // A pass nobody gave.
    let mut x = guest(
        &url,
        serde_json::json!({"hello": {"again": "A".repeat(43)}}),
    )
    .await;
    assert_eq!(next(&mut x).await["why"], "friend");

    // The console isn't being played: nothing to ask.
    set_live(console, 0);
    tokio::time::sleep(crate::join_friends::AGAIN_GAP).await;
    let mut sam = guest(&url, serde_json::json!({"hello": {"again": pass}})).await;
    assert_eq!(next(&mut sam).await["why"], "not_playing");
    assert!(with_party(&host_key(console), |_| ()).is_none());
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// A guest who comes back while the host's page now shows the session: the controller is the
/// host's, so they watch instead of being refused (PS4 has no other controller to give them),
/// and get it back once the host passes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_resuming_while_the_host_plays_watches_until_passed_the_controller() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.33";
    let url = serve().await;
    set_live(console, 1);
    let live = test_live::Session::start(console);
    let s = body(open_now(console).await).await;
    let key = s["invite"]["key"].as_str().unwrap().to_string();
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam", "caps": ["viewers"]}}),
    )
    .await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    allow_next(console, true).await;
    let j = next(&mut sam).await;
    assert_eq!((&j["stage"], &j["player"]), (&"joined".into(), &1.into()), "{j}");
    let token = j["token"].as_str().unwrap().to_string();
    let id = host_state(console).await["guests"][0]["id"].as_u64().unwrap();
    assert_eq!(live.seat(), id);

    // Sam drops; the host's page comes to the session meanwhile: the controller goes back.
    drop(sam);
    until("reconnecting", || {
        with_party(&host_key(console), |p| p.guests.first().map(|g| g.state())).flatten()
            == Some("reconnecting")
    })
    .await;
    live.set_page(true);
    until("the host's controller again", || live.seat() == 0).await;

    // Sam comes back: let in, watching, nothing of theirs reaches the PS4.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"resume": token, "caps": ["viewers"]}}),
    )
    .await;
    let j = next_with(&mut sam, "stage").await;
    assert_eq!(j["stage"], "joined", "{j}");
    let s = host_state(console).await;
    let me = s["guests"]
        .as_array()
        .into_iter()
        .chain(s["viewers"].as_array())
        .flatten()
        .find(|g| g["id"] == id && g["state"] != "left")
        .cloned();
    assert!(me.is_some(), "{s}");
    let before = live.sent().len();
    sam.send(TMsg::Binary(
        frame(1, vpad::app_button::CROSS, &[], None).into(),
    ))
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !live.sent()[before..].iter().any(|s| s.buttons != 0),
        "the host has the controller: nothing of Sam's reaches the PS4"
    );
    close_party(console);
    set_live(console, 0);
}

/// A guest on the controller flooding pad frames: what reaches the PS4 is held to the pad rate,
/// and a viewer in the same room is not held up (their ping is answered at once).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_flooding_guest_does_not_hold_up_another() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.11";
    set_live(console, 1);
    let live = test_live::Session::start(console);
    let url = serve().await;
    let s = body(open_now(console).await).await;
    let key = s["invite"]["key"].as_str().unwrap().to_string();
    let join = |name: &'static str, role: &'static str| {
        let url = url.clone();
        let key = key.clone();
        async move {
            let mut g = guest(
                &url,
                serde_json::json!({"hello": {"invite": key, "name": name, "role": role, "caps": ["viewers"]}}),
            )
            .await;
            assert_eq!(next(&mut g).await["stage"], "asking");
            allow_next(console, true).await;
            let j = next(&mut g).await;
            assert_eq!(j["stage"], "joined", "{j}");
            g
        }
    };
    let flood = join("Flood", "player").await;
    let mut kim = join("Kim", "viewer").await;
    assert_ne!(live.seat(), 0, "Flood has the controller");
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let flooder = tokio::spawn(async move {
        let mut flood = flood;
        let mut n = 0u32;
        while !stop2.load(Ordering::Relaxed) {
            n += 1;
            let b = (n % 2) * vpad::app_button::CROSS;
            if flood
                .send(TMsg::Binary(frame(n, b, &[], None).into()))
                .await
                .is_err()
            {
                break;
            }
        }
        (flood, n)
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = live.sent().len();
    let start = Instant::now();
    // Kim's ping is answered promptly through the flood.
    kim.send(TMsg::Text(r#"{"ping":7}"#.into())).await.unwrap();
    assert_eq!(next_with(&mut kim, "pong").await["pong"], 7);
    let took = start.elapsed();
    assert!(took < Duration::from_millis(500), "{took:?}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    stop.store(true, Ordering::Relaxed);
    let (mut flood, sent) = flooder.await.unwrap();
    let secs = start.elapsed().as_secs_f64();
    let got = live.sent().len() - before;
    // Far fewer than were sent reached the controller: at most the pad rate (and a burst).
    assert!(sent as usize > got, "{sent} sent, {got} reached");
    assert!(
        (got as f64) <= PAD_RATE * (secs + 0.1) + PAD_BURST,
        "{got} in {secs}s"
    );
    let _ = flood.close(None).await;
    let _ = kim.close(None).await;
    close_party(console);
    set_live(console, 0);
}

/// With a helper that has guest controllers (`vpad.status` answers), the room is a PS5's: the
/// host keeps the session's controller and guests get Players 2-4 of their own, their presses on
/// the helper's pads, never on the session's controller.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guests_get_controllers_of_their_own_when_the_helper_has_them() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.41";
    let f = Arc::new(FakeHelper::default());
    f.vpads.store(true, Ordering::Relaxed);
    set_helper(console, f.clone());
    let url = serve().await;
    set_live(console, 1);
    let live = test_live::Session::start(console);
    // The host plays on: the session's controller is theirs.
    live.set_page(true);
    let s = body(open_now(console).await).await;
    assert_eq!(s["max_guests"], 3, "{s}");
    let key = s["invite"]["key"].as_str().unwrap().to_string();

    let mut socks = Vec::new();
    for (i, name) in ["Sam", "Ann", "Bo"].iter().enumerate() {
        let mut g = guest(
            &url,
            serde_json::json!({"hello": {"invite": key, "name": name, "caps": ["viewers"]}}),
        )
        .await;
        assert_eq!(next(&mut g).await["stage"], "asking");
        allow_next(console, true).await;
        let j = next_with(&mut g, "stage").await;
        assert_eq!(j["stage"], "joined", "{j}");
        assert_eq!(j["player"], 2 + i as u64, "{name}: {j}");
        if i == 0 {
            // Sam (Player 2, picking a user on the TV) presses right: it reaches his pad on
            // the helper (the d-pad picks), not the session's controller.
            use vpad::app_button as app;
            g.send(TMsg::Binary(frame(1, app::RIGHT, &[], None).into()))
                .await
                .unwrap();
            until("Sam's press on Player 2", || {
                f.states()
                    .iter()
                    .any(|s| s.slot == 2 && s.state.buttons & vpad::button::RIGHT != 0)
            })
            .await;
        }
        socks.push(g);
    }
    until("three helper pads", || {
        f.log().iter().filter(|l| l.starts_with("open")).count() >= 3
    })
    .await;
    assert_eq!(live.seat(), 0, "the session's controller stays the host's");
    // A fourth asks to play: the room is full (three guests and the host).
    let mut cy = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Cy"}}),
    )
    .await;
    assert_eq!(next(&mut cy).await["why"], "full");

    assert!(
        !live.sent().iter().any(|s| s.buttons != 0),
        "nothing of a guest's on the session's controller: {:?}",
        live.sent()
    );
    close_party(console);
    set_live(console, 0);
}

/// The same room on a helper without guest controllers (every PS4 helper so far): one player at
/// a time, on the session's controller, and "seat" passes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_guest_controllers_the_room_takes_one_player() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.42";
    let f = Arc::new(FakeHelper::default());
    set_helper(console, f.clone());
    let url = serve().await;
    set_live(console, 1);
    let live = test_live::Session::start(console);
    live.set_page(true);
    let s = body(open_now(console).await).await;
    assert_eq!(s["max_guests"], 1, "{s}");
    let key = s["invite"]["key"].as_str().unwrap().to_string();
    // The host's side has the controller and there is no other: someone who asks to play (a
    // page from before viewers) is told the room is full once the host lets them in; one who
    // asks to watch is let in to watch.
    let mut sam = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Sam"}}),
    )
    .await;
    assert_eq!(next(&mut sam).await["stage"], "asking");
    allow_next(console, true).await;
    let r = next_with(&mut sam, "why").await;
    assert_eq!(r["why"], "full", "{r}");
    let mut ann = guest(
        &url,
        serde_json::json!({"hello": {"invite": key, "name": "Ann", "caps": ["viewers"], "role": "viewer"}}),
    )
    .await;
    assert_eq!(next(&mut ann).await["stage"], "asking");
    allow_next(console, true).await;
    let j = next_with(&mut ann, "stage").await;
    assert_eq!((&j["stage"], &j["player"]), (&"joined".into(), &0.into()), "{j}");
    // "seat" passes the session's controller (no pad of her own to give).
    let id = host_state(console).await["viewers"][0]["id"].as_u64().unwrap();
    let r = room_api::move_sel(console, room_api::Sel::Id(id), &serde_json::json!("seat")).await;
    assert_eq!(r, Ok(STREAM_SEAT));
    assert_eq!(live.seat(), id);
    assert!(
        !f.log().iter().any(|l| l.starts_with("open")),
        "no helper pad: {:?}",
        f.log()
    );
    close_party(console);
    set_live(console, 0);
}
