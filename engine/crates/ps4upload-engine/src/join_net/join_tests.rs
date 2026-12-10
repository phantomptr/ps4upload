// join.rs's tests for internet invites (included into `join::tests::internet`, for its fakes): the guest
// session over a WebRTC data channel, the hub room's life, the settings.

use super::*;
use crate::join_net::tests::FakeHub;

async fn internet_invite(console: &str) -> serde_json::Value {
    let (ci, h) = local();
    body(
        invite(
            ci,
            h,
            Json(InviteBody {
                addr: console.into(),
                new: false,
                internet: true,
                share: false,
            }),
        )
        .await,
    )
    .await
}

async fn open_party(console: &str) -> serde_json::Value {
    let (ci, h) = local();
    body(
        open(
            ci,
            h,
            Json(AddrBody {
                addr: console.into(),
                room: None,
            }),
        )
        .await,
    )
    .await
}

async fn close_party(console: &str) {
    let (ci, h) = local();
    close(ci, h, Query(Default::default()), Json(CloseBody { addr: console.into(), confirm_friends: true }))
    .await;
}

/// Polls the host's view until `f` holds (10 s).
async fn until_state(
    console: &str,
    what: &str,
    f: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    for _ in 0..400 {
        let s = host_state(console).await;
        if f(&s) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "timed out waiting for {what}: {}",
        host_state(console).await
    );
}

/// A STUN server on loopback that says every asker is at `who`.
async fn fake_stun(who: std::net::SocketAddr) -> std::net::SocketAddr {
    let s = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = s.local_addr().unwrap();
    tokio::spawn(async move {
        let mut b = [0u8; 1500];
        while let Ok((n, from)) = s.recv_from(&mut b).await {
            if n >= 20 {
                let tx: [u8; 12] = b[8..20].try_into().unwrap();
                let _ = s
                    .send_to(&crate::join_net::stun::answer(tx, who), from)
                    .await;
            }
        }
    });
    addr
}

fn settings_body() -> SettingsBody {
    SettingsBody {
        addr: None,
        guest_profiles: None,
        block_system_buttons: None,
        max_players: None,
        stream_seat: None,
        internet_invites: None,
        invites: None,
        hub_url: None,
        page_base: None,
        stun: None,
        reset: None,
        upnp: None,
        port: None,
        video_track: None,
        play_discovery: None,
    }
}

/// The engine's own signalling socket takes a bounded number of signals, as the hub does: it
/// needs no key, and each offer on it is a peer connection the driver builds. One that sends more
/// is told so and closed, long before the socket's own time is up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_engines_signalling_socket_takes_a_bounded_number_of_signals() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as TMsg;
    let _turn = PARTY_TESTS.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        internet_invites: false,
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.52";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    open_party(console).await;
    let signal = serve().await.replace("/api/join/ws", "/api/join/signal");
    let (mut ws, _) = tokio_tungstenite::connect_async(&signal).await.unwrap();
    ws.send(TMsg::Text(r#"{"v":1,"t":"join","lan":true}"#.into()))
        .await
        .unwrap();
    let max = crate::join_net::local_signal::SIGNALS_MAX;
    let candidate = serde_json::json!({
        "v": 1, "t": "signal", "to": "host",
        "data": {"type": "candidate", "candidate": "candidate:1 1 udp 1 192.0.2.1 9 typ host"},
    })
    .to_string();
    for _ in 0..max + 1 {
        // The socket may close under the last ones.
        if ws.send(TMsg::Text(candidate.clone().into())).await.is_err() {
            break;
        }
    }
    let mut said = false;
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(m)) = ws.next().await {
            match m {
                TMsg::Text(t) => said |= t.as_str() == r#"{"t":"error","why":"rate_limited"}"#,
                TMsg::Close(_) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the socket stayed open past its signals");
    assert!(said, "told why");
    close_party(console).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_live(console, 0);
}

/// An invite lasts half an hour. When one lapses with no internet guest in, its room on the hub
/// closes; the next invite gets a room again. (It kept the closed one, so every later invite was
/// the home network's link, "offline", until Play Together was closed and opened again.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invite_after_a_lapsed_one_gets_a_room_again() {
    let _turn = PARTY_TESTS.lock().await;
    let hub = FakeHub::start().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url: hub.url.clone(),
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.54";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    open_party(console).await;
    let inv = internet_invite(console).await;
    let room = inv["internet"]["room"].as_str().unwrap().to_string();
    until("hosted", || hub.has_host(&room)).await;

    // The invite lapses (as after its half hour): nobody is in, so the room closes.
    let key = host_key(console);
    with_party(&key, |p| {
        if let Some(i) = p.invite.as_mut() {
            i.until = Instant::now();
        }
    });
    until("the room closed", || !hub.has_host(&room)).await;
    until("its task over", || {
        with_party(&key, |p| p.internet.as_ref().is_some_and(|r| r.ended())).unwrap_or(false)
    })
    .await;

    // The host's panel asks for the next invite: a new room, hosted.
    let next = internet_invite(console).await;
    let room2 = next["internet"]["room"].as_str().unwrap().to_string();
    assert_ne!(room2, room, "{next}");
    until("hosted again", || hub.has_host(&room2)).await;
    let s = until_state(console, "the internet link", |s| {
        s["invite"]["internet"]["state"] == "hosted"
    })
    .await;
    assert_eq!(s["invite"]["internet"]["offline"], false, "{s}");

    close_party(console).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_live(console, 0);
}

#[test]
fn the_relay_passes_a_guest_or_a_signalling_socket_only() {
    assert_eq!(
        relay_target("ws://192.168.1.5:19113/api/join/ws"),
        Some(("ws://192.168.1.5:19113/api/join/ws".to_string(), GUEST_MSG_MAX))
    );
    // An offer is several KiB: the hub's frame size for a signalling socket.
    assert_eq!(
        relay_target("ws://100.101.2.3:19113/api/join/signal"),
        Some((
            "ws://100.101.2.3:19113/api/join/signal".to_string(),
            crate::join_net::local_signal::FRAME_MAX
        ))
    );
    for bad in [
        "ws://8.8.8.8:19113/api/join/signal",
        "ws://192.168.1.5:19113/api/join/open",
        "ws://192.168.1.5:19113/api/join/signal?x=1",
        "ws://192.168.1.5:19113/api/join/signalx",
    ] {
        assert_eq!(relay_target(bad), None, "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_hub_room_is_renamed_if_taken_reclaimed_after_a_drop_and_closed_when_turned_off() {
    let _turn = PARTY_TESTS.lock().await;
    let hub = FakeHub::start().await;
    hub.st.lock().unwrap().refuse_hosts = 1;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url: hub.url.clone(),
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.42";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    open_party(console).await;
    let first = internet_invite(console).await["internet"]["room"]
        .as_str()
        .unwrap()
        .to_string();
    // Taken (someone else's room by that name): another name, then hosted.
    until("hosted under another name", || hub.hosts().len() >= 2).await;
    let hosts = hub.hosts();
    assert_eq!(hosts[0]["room"], first.as_str());
    let room = hosts[1]["room"].as_str().unwrap().to_string();
    assert_ne!(room, first);
    until("hosted", || hub.has_host(&room)).await;
    let s = until_state(console, "the new name", |s| {
        s["invite"]["internet"]["state"] == "hosted"
    })
    .await;
    assert_eq!(s["invite"]["internet"]["room"], room.as_str());
    assert!(s["invite"]["internet"]["url"]
        .as_str()
        .unwrap()
        .contains(&format!("#room={room}&")));

    // The hub drops the connection: the engine comes back with the same room and secret.
    let conns = hub.host_conns();
    hub.drop_hosts();
    until("reconnected", || {
        hub.host_conns() > conns && hub.has_host(&room)
    })
    .await;
    let hosts = hub.hosts();
    let (a, b) = (&hosts[hosts.len() - 2], &hosts[hosts.len() - 1]);
    assert_eq!((&a["room"], &a["secret"]), (&b["room"], &b["secret"]));
    assert_eq!(b["v"], 1);
    until_state(console, "hosted again", |s| {
        s["invite"]["internet"]["state"] == "hosted"
    })
    .await;

    // Internet invites turned off: the room closes, the LAN invite stays.
    let (ci, h) = local();
    let r = body(
        set_settings(
            ci,
            h,
            Json(SettingsBody {
                internet_invites: Some(false),
                invites: None,
                ..settings_body()
            }),
        )
        .await,
    )
    .await;
    assert_eq!(r["settings"]["internet_invites"], false);
    until("the room closed", || !hub.has_host(&room)).await;
    let s = host_state(console).await;
    assert!(s["invite"]["internet"].is_null() && !s["invite"]["key"].is_null());
    let (ci, h) = local();
    let r = invite(
        ci,
        h,
        Json(InviteBody {
            addr: console.into(),
            new: false,
            internet: true,
            share: false,
        }),
    )
    .await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert_eq!(body(r).await["error"], "internet_off");
    close_party(console).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_live(console, 0);
}

/// The engine for the guest page's Playwright test (client/e2e/play-together-internet.spec.ts),
/// not a test of its own: it runs only when the spec starts it with `PS4UPLOAD_E2E_HUB` (the real
/// hub on this computer). Play Together's real routes (`router`) on 127.0.0.1, a pretend session
/// on a pretend console (the fakes above: no PS5), no STUN and no router mapping (nothing leaves
/// this computer), and ICE on this computer's real interfaces as a running engine has them.
/// `POST /e2e/stream` with `[kind, key, ...data]` hands the session's stream a message (0: the
/// codec header, 1: a picture); `POST /e2e/stop` ends it. It prints
/// `E2E_ENGINE=http://127.0.0.1:<port> E2E_CONSOLE=<console>` when ready.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "the Playwright spec's engine; run by client/e2e/play-together-internet.spec.ts"]
async fn e2e_internet_guest_fixture() {
    let Ok(hub_url) = std::env::var("PS4UPLOAD_E2E_HUB") else {
        return;
    };
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = crate::room_rp::LIVE_TEST_LOCK.lock().await;
    crate::join_net::rtc::TEST_REAL_IPS.store(true, std::sync::atomic::Ordering::Relaxed);
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url,
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    // With PS4UPLOAD_E2E_LOBBY the Play Room's lobby runs too (it never starts under test
    // otherwise): a Public or Friends room set through `/api/join/room` lists on the hub.
    let lobby = std::env::var_os("PS4UPLOAD_E2E_LOBBY").is_some();
    if lobby {
        crate::join_room::test_clear_blocks();
        crate::join_net::lobby::TEST_LOBBY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let console = "10.77.0.60";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    let live = Arc::new(crate::room_rp::test_live::Session::start(console));
    let stop = Arc::new(tokio::sync::Notify::new());

    use axum::routing::post;
    let (l, s) = (live.clone(), stop.clone());
    let app = router::<()>()
        .route(
            "/e2e/stream",
            post(move |b: axum::body::Bytes| {
                let l = l.clone();
                async move {
                    if b.len() < 2 {
                        return StatusCode::BAD_REQUEST;
                    }
                    l.send(b[0], &b[2..], b[1] == 1);
                    StatusCode::NO_CONTENT
                }
            }),
        )
        .route(
            "/e2e/stop",
            post(move || {
                let s = s.clone();
                async move {
                    s.notify_one();
                    StatusCode::NO_CONTENT
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    println!("E2E_ENGINE=http://127.0.0.1:{port} E2E_CONSOLE={console}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let served = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        // At most ten minutes, whatever happens to the spec.
        let _ = tokio::time::timeout(Duration::from_secs(600), stop.notified()).await;
    });
    let _ = served.await;
    close_party(console).await;
    if lobby {
        crate::join_net::lobby::changed();
        crate::join_net::lobby::TEST_LOBBY.store(false, std::sync::atomic::Ordering::Relaxed);
        let _ = crate::join_room::set_password(None);
    }
    set_live(console, 0);
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

async fn share_invite(console: &str) -> serde_json::Value {
    let (ci, h) = local();
    body(
        invite(
            ci,
            h,
            Json(InviteBody {
                addr: console.into(),
                new: false,
                internet: false,
                share: true,
            }),
        )
        .await,
    )
    .await
}

async fn set_settings_hub(url: &str) -> Response {
    let (ci, h) = local();
    set_settings(
        ci,
        h,
        Json(SettingsBody {
            hub_url: Some(url.into()),
            ..settings_body()
        }),
    )
    .await
}

/// One invite: the host asks for the one link. With the hub there it is the internet link; with
/// no hub to reach (no internet here, or the hub is down) the home network's link instead, said
/// to work on the Wi-Fi only, until the hub hosts the room again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_one_link_is_the_home_networks_while_the_hub_cant_be_reached() {
    let _turn = PARTY_TESTS.lock().await;
    // A hub address nothing answers on (a port just closed): every connect fails at once.
    let dead = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap()
    };
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url: format!("ws://{dead}/ws"),
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.45";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    open_party(console).await;
    let inv = share_invite(console).await;
    assert!(inv["internet"]["room"].is_string(), "a room was asked for: {inv}");
    let s = until_state(console, "the Wi-Fi's link", |s| {
        s["invite"]["share"]["works"] == "wifi"
    })
    .await;
    let inv = &s["invite"];
    assert_eq!(inv["share"]["why"], "offline", "{inv}");
    assert_eq!(inv["share"]["url"], inv["url"], "the home network's own link");
    assert_eq!(inv["internet"]["offline"], true);

    // The hub is back (here: the settings name one that answers): the internet link again.
    let hub = FakeHub::start().await;
    assert_eq!(set_settings_hub(&hub.url).await.status(), StatusCode::OK);
    let inv = share_invite(console).await;
    let room = inv["internet"]["room"].as_str().unwrap().to_string();
    until("hosted", || hub.has_host(&room)).await;
    let s = until_state(console, "the internet link", |s| {
        s["invite"]["share"]["works"] == "anywhere"
    })
    .await;
    assert_eq!(s["invite"]["share"]["url"], s["invite"]["internet"]["url"]);
    assert!(s["invite"]["share"]["why"].is_null());
    close_party(console).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_live(console, 0);
}

/// "Invites work" is kept in the data folder; a file with the older name of the choice
/// (`internet_invites` false) reads as Only on my Wi-Fi, a missing or broken one as nothing saved.
#[test]
fn invites_work_is_saved_and_an_old_off_reads_as_wifi() {
    let dir = crate::room_env::temp_path(format!("ps5u-invites-{}", std::process::id()));
    let p = dir.join(INVITES_FILE);
    let d = crate::room_env::defaults();
    let with = |anywhere: bool, port: u16| Settings {
        internet_invites: anywhere,
        port,
        ..Settings::default()
    };
    let saved = |anywhere: Option<bool>, port: Option<u16>| Saved {
        anywhere,
        port,
        ..Saved::default()
    };
    assert_eq!(read_invites(&p), Saved::default());
    write_invites(&p, &with(false, 0), d).unwrap();
    assert_eq!(read_invites(&p), saved(Some(false), None));
    assert!(std::fs::read_to_string(&p).unwrap().contains("\"wifi\""));
    write_invites(&p, &with(true, 0), d).unwrap();
    assert_eq!(read_invites(&p), saved(Some(true), None));
    std::fs::write(&p, r#"{"internet_invites": false}"#).unwrap();
    assert_eq!(read_invites(&p), saved(Some(false), None));
    std::fs::write(&p, "not json").unwrap();
    assert_eq!(read_invites(&p), Saved::default());
    // The internet friends' port is kept with it (#822); a privileged one reads as none.
    write_invites(&p, &with(true, 41234), d).unwrap();
    assert_eq!(read_invites(&p), saved(Some(true), Some(41234)));
    std::fs::write(&p, r#"{"invites": "anywhere", "port": 80}"#).unwrap();
    assert_eq!(read_invites(&p), saved(Some(true), None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two saves at once (two switches flipped together are two requests) never leave a file that
/// doesn't read: each is written whole, one after the other.
#[test]
fn saves_at_once_leave_a_file_that_reads() {
    let dir = crate::room_env::temp_path(format!("ps5u-invites-race-{}", std::process::id()));
    let p = dir.join(INVITES_FILE);
    let d = crate::room_env::defaults();
    let long = Settings {
        internet_invites: false,
        port: 41234,
        stun: vec!["stun.example.net:3478".into(); 8],
        block_system_buttons: false,
        ..Settings::default()
    };
    let short = Settings {
        internet_invites: false,
        ..Settings::default()
    };
    std::thread::scope(|s| {
        for set in [&long, &short] {
            let p = &p;
            s.spawn(move || {
                for _ in 0..200 {
                    write_invites(p, set, d).unwrap();
                }
            });
        }
    });
    let body = std::fs::read(&p).unwrap();
    assert!(
        serde_json::from_slice::<serde_json::Value>(&body).is_ok(),
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(read_invites(&p).anywhere, Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two saves at once (two switches flipped together: two requests, or the picked port beside a
/// change) each write a whole file: the one left is one of them, never a mix that reads as
/// nothing saved.
#[test]
fn saves_at_once_never_leave_a_mixed_file() {
    let dir = crate::room_env::temp_path(format!("ps5u-saves-at-once-{}", std::process::id()));
    let p = dir.join(INVITES_FILE);
    let d = crate::room_env::defaults();
    // A long body and a short one: a short one written over a long one without the truncate
    // in between leaves the long one's tail.
    let long = Settings {
        block_system_buttons: false,
        stream_seat: true,
        max_players: 2,
        upnp: false,
        video_track: false,
        port: 40_000,
        stun: vec!["stun:a.example.com:3478".into(); 8],
        ..Settings::default()
    };
    let short = Settings::default();
    let valid = [read_invites_text(&long, d), read_invites_text(&short, d)];
    for _ in 0..200 {
        std::thread::scope(|sc| {
            for s in [&long, &short, &long, &short] {
                let p = &p;
                sc.spawn(move || {
                    let _ = write_invites(p, s, d);
                });
            }
        });
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(valid.contains(&text), "a mixed file: {text}");
    }
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != INVITES_FILE)
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What [`write_invites`] puts in the file for `s`.
fn read_invites_text(s: &Settings, d: &crate::room_env::Defaults) -> String {
    let dir = crate::room_env::temp_path(format!("ps5u-invites-text-{}", std::process::id()));
    let p = dir.join(INVITES_FILE);
    write_invites(&p, s, d).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    text
}

/// The hub, the page base and the STUN servers are kept across restarts (#881) while they differ
/// from the default: a round trip, a file from before them, a reset that removes them, and a
/// saved value that wins over a default from the environment.
#[test]
fn hub_page_base_and_stun_are_kept_until_reset() {
    let dir = crate::room_env::temp_path(format!("ps5u-hub-kept-{}", std::process::id()));
    let p = dir.join(INVITES_FILE);
    let d = crate::room_env::defaults();
    let custom = Settings {
        hub_url: "wss://hub.example.com/ws".into(),
        page_base: "https://play.example.com/".into(),
        stun: vec!["stun.example.com:3478".into()],
        ..Settings::default()
    };
    write_invites(&p, &custom, d).unwrap();
    let back = read_invites(&p);
    assert_eq!(back.hub_url.as_deref(), Some("wss://hub.example.com/ws"));
    assert_eq!(back.page_base.as_deref(), Some("https://play.example.com/"));
    assert_eq!(back.stun, Some(vec!["stun.example.com:3478".to_string()]));
    let mut s = Settings::default();
    apply_saved(&mut s, back);
    assert_eq!(s, Settings { port: 0, ..custom.clone() });
    // No STUN at all is a choice too, and kept.
    write_invites(&p, &Settings { stun: Vec::new(), ..Settings::default() }, d).unwrap();
    assert_eq!(read_invites(&p).stun, Some(Vec::new()));

    // Back to the defaults: nothing of them stays in the file.
    write_invites(&p, &Settings::default(), d).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    for k in ["hub_url", "page_base", "stun"] {
        assert!(!text.contains(k), "{k} left in {text}");
    }
    let back = read_invites(&p);
    assert_eq!(back, Saved { anywhere: Some(true), ..Saved::default() });

    // A file from before these fields loads as it did.
    std::fs::write(&p, r#"{"invites": "wifi", "port": 41234}"#).unwrap();
    let mut s = Settings::default();
    apply_saved(&mut s, read_invites(&p));
    assert!(!s.internet_invites);
    assert_eq!((s.port, s.hub_url.as_str()), (41234, d.hub_url.as_str()));
    assert_eq!(s.page_base, d.page_base);

    // What the settings would refuse is not loaded either.
    std::fs::write(
        &p,
        r#"{"hub_url": "http://x/ws", "page_base": "ftp://x/", "stun": ["no port"]}"#,
    )
    .unwrap();
    assert_eq!(read_invites(&p), Saved::default());

    // A saved value wins over a default the environment set; one the same as it is not saved.
    let mut warn = Vec::new();
    let env = crate::room_env::Defaults::from_lookup(
        |k| match k {
            "PS4UPLOAD_HUB_URL" => Some("wss://env-hub.example.com/ws".into()),
            "PS4UPLOAD_PAGE_BASE" => Some("https://env.example.com".into()),
            _ => None,
        },
        &mut warn,
    );
    assert!(warn.is_empty());
    let from_env = Settings {
        hub_url: env.hub_url.clone(),
        page_base: env.page_base.clone(),
        ..Settings::default()
    };
    write_invites(&p, &from_env, &env).unwrap();
    assert_eq!(read_invites(&p).hub_url, None, "the environment's own default");
    let mut s = from_env.clone();
    write_invites(&p, &custom, &env).unwrap();
    apply_saved(&mut s, read_invites(&p));
    assert_eq!(s.hub_url, "wss://hub.example.com/ws");
    assert_eq!(s.page_base, "https://play.example.com/");
    assert_eq!(
        env.sources(&s.hub_url, &s.page_base, &s.stun),
        serde_json::json!({"hub_url": "custom", "page_base": "custom", "stun": "custom"})
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `POST /api/join/settings` takes a page base (checked, in one form), and a reset (or an empty
/// value) puts the hub and the page base back; the view says where each comes from.
#[tokio::test]
async fn the_page_base_setting_and_reset() {
    let _turn = PARTY_TESTS.lock().await;
    async fn post(b: SettingsBody) -> Response {
        let (ci, h) = local();
        set_settings(ci, h, Json(b)).await
    }
    let page = |v: &str| SettingsBody {
        page_base: Some(v.into()),
        ..settings_body()
    };
    for bad_base in ["http://play.example.com/", "https://x/?a=1", "https://x/#f", "play.example.com"] {
        let r = post(page(bad_base)).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad_base}");
        assert_eq!(body(r).await["error"], "page_base");
    }
    let r = body(
        post(SettingsBody {
            page_base: Some("https://Play.Example.com/ps5".into()),
            hub_url: Some("wss://play.example.com/ws".into()),
            ..settings_body()
        })
        .await,
    )
    .await;
    assert_eq!(r["settings"]["page_base"], "https://play.example.com/ps5/");
    assert_eq!(r["settings"]["sources"]["page_base"], "custom");
    assert_eq!(r["settings"]["sources"]["hub_url"], "custom");
    assert_eq!(r["settings"]["sources"]["stun"], "default");
    assert_eq!(
        crate::join_net::Kind::Join.page(),
        "https://play.example.com/ps5/join/"
    );
    let r = body(
        post(SettingsBody {
            reset: Some(vec!["hub_url".into()]),
            page_base: Some(String::new()),
            ..settings_body()
        })
        .await,
    )
    .await;
    assert_eq!(r["settings"]["page_base"], "https://ps4upload.phantomptr.com/");
    assert_eq!(r["settings"]["hub_url"], "wss://ps4hub.phantomptr.com/ws");
    assert_eq!(r["settings"]["sources"]["page_base"], "default");
    let r = post(SettingsBody {
        reset: Some(vec!["everything".into()]),
        ..settings_body()
    })
    .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The one link's words: the internet link unless the hub can't be reached; the Wi-Fi's link says
/// why it is the one.
#[test]
fn the_one_link_says_where_it_works() {
    let home = "http://192.168.1.10:19113/join#i=k";
    let lan = Some(home);
    let net = serde_json::json!({"url": "https://x/join/#room=r", "offline": false});
    assert_eq!(
        share_json(lan, Some(&net), true),
        serde_json::json!({"url": "https://x/join/#room=r", "works": "anywhere", "why": null})
    );
    let down = serde_json::json!({"url": "https://x/join/#room=r", "offline": true});
    assert_eq!(share_json(lan, Some(&down), true)["why"], "offline");
    assert_eq!(share_json(lan, Some(&down), true)["url"], home);
    assert_eq!(share_json(lan, None, false)["why"], "setting");
    assert_eq!(share_json(lan, None, true)["why"], "local");
    // An older engine's room json has no `offline`: its link stands.
    let old = serde_json::json!({"url": "https://x/join/#room=r"});
    assert_eq!(share_json(lan, Some(&old), true)["works"], "anywhere");
}

/// A page's offer with a "join" data channel only (str0m's), from a made-up address.
fn data_offer() -> String {
    let mut g = str0m::Rtc::builder()
        .set_crypto_provider(crate::join_net::crypto::provider())
        .build(Instant::now());
    let _ = g.add_local_candidate(str0m::Candidate::host(([192, 0, 2, 9], 9).into(), "udp").unwrap());
    let mut api = g.sdp_api();
    api.add_channel("join".into());
    api.apply().unwrap().0.to_sdp_string()
}

/// The hub's `no_peer` (the engine signalled a guest that left a moment ago: an answer, a late
/// candidate) is not the end of the connection. It was taken as an error: the room went to
/// "error", the host's page showed the home network's link instead of the internet one, and the
/// engine dropped the hub and hosted the room again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_signal_to_a_guest_that_left_keeps_the_room_hosted() {
    let _turn = PARTY_TESTS.lock().await;
    let hub = FakeHub::start().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url: hub.url.clone(),
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.43";
    set_helper(console, Arc::new(FakeHelper::default()));
    set_live(console, 1);
    open_party(console).await;
    let room = internet_invite(console).await["internet"]["room"]
        .as_str()
        .unwrap()
        .to_string();
    until("hosted", || hub.has_host(&room)).await;
    until_state(console, "hosted", |s| s["invite"]["internet"]["state"] == "hosted").await;
    let conns = hub.host_conns();
    // An offer from a guest the hub no longer has: the engine's answer meets `no_peer`.
    hub.tell_host(
        &room,
        serde_json::json!({"t": "signal", "from": "gone", "data": {"type": "offer", "sdp": data_offer()}}),
    );
    until("the answer", || {
        hub.st.lock().unwrap().host_frames.iter().any(|f| f["to"] == "gone")
    })
    .await;
    // Past the first reconnect's backoff: still the one connection, hosted, the internet link.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let s = host_state(console).await;
    assert_eq!(s["invite"]["internet"]["state"], "hosted", "{s}");
    assert_eq!(s["invite"]["internet"]["offline"], false, "{s}");
    assert!(s["invite"]["internet"]["error"].is_null(), "{s}");
    assert_eq!(hub.host_conns(), conns, "no new connection to the hub");
    close_party(console).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    set_live(console, 0);
}

/// A STUN server on loopback that drops the first request it gets, then says the asker is at the
/// next address of `at` for each request it answers (the last one from then on).
async fn lossy_stun(at: Vec<std::net::SocketAddr>) -> std::net::SocketAddr {
    let s = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = s.local_addr().unwrap();
    tokio::spawn(async move {
        let mut b = [0u8; 1500];
        let mut n_req = 0usize;
        while let Ok((n, from)) = s.recv_from(&mut b).await {
            n_req += 1;
            if n < 20 || n_req == 1 {
                continue;
            }
            let tx: [u8; 12] = b[8..20].try_into().unwrap();
            let who = at[(n_req - 2).min(at.len() - 1)];
            let _ = s
                .send_to(&crate::join_net::stun::answer(tx, who), from)
                .await;
        }
    });
    addr
}

/// The outside (STUN) candidate: a lost first request is sent again (once, before, it cost the
/// room its candidate for as long as it was open), the servers are asked again while the room is
/// open (the router keeps the port's mapping), and a mapping that moved reaches a connecting guest
/// at once and new guests in their answer, without the stale ones piling up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_stun_candidate_survives_a_lost_request_and_follows_a_moved_mapping() {
    use crate::join_net::rtc::{self, Cmd};
    let _turn = PARTY_TESTS.lock().await;
    let at = |p: u16| std::net::SocketAddr::from(([203, 0, 113, 5], p));
    let stun = lossy_stun(vec![at(40000), at(40001), at(40002)]).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: vec![stun.to_string()],
        upnp: false,
        ..Settings::default()
    });
    let net = rtc::net().await.unwrap();
    let offer = data_offer;
    let (sig, mut sig_rx) = tokio::sync::mpsc::unbounded_channel();
    let t0 = Instant::now();
    net.cmd
        .send(Cmd::RoomOpen("stun-room".into(), crate::join_net::Kind::Join))
        .unwrap();
    net.cmd
        .send(Cmd::Offer {
            room: "stun-room".into(),
            gid: "g1".into(),
            sdp: offer(),
            signal: sig.clone(),
        })
        .unwrap();
    // The answer, then each outside address as it is found (trickled to the guest).
    let mut found = Vec::new();
    while found.len() < 3 {
        let (_, m) = tokio::time::timeout(Duration::from_secs(10), sig_rx.recv())
            .await
            .expect("candidates within 10 s")
            .unwrap();
        let line = m["candidate"].as_str().or(m["sdp"].as_str()).unwrap_or("");
        for p in 40000..40003u16 {
            if line.contains(&format!("203.0.113.5 {p} typ srflx")) && !found.iter().any(|f: &(u16, Duration)| f.0 == p) {
                found.push((p, t0.elapsed()));
            }
        }
    }
    eprintln!("stun candidates (port, time since the room opened): {found:?}");
    assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [40000, 40001, 40002]);
    // The first request was dropped: its retry 500 ms later found it.
    assert!(found[0].1 < Duration::from_millis(1500), "{found:?}");
    // A new guest's answer: the two newest outside addresses, not the stale first one.
    net.cmd
        .send(Cmd::Offer {
            room: "stun-room".into(),
            gid: "g2".into(),
            sdp: offer(),
            signal: sig.clone(),
        })
        .unwrap();
    let answer = loop {
        let (gid, m) = tokio::time::timeout(Duration::from_secs(5), sig_rx.recv())
            .await
            .unwrap()
            .unwrap();
        if gid == "g2" && m["type"] == "answer" {
            break m["sdp"].as_str().unwrap().to_string();
        }
    };
    assert!(answer.contains("203.0.113.5 40001 typ srflx"), "{answer}");
    assert!(answer.contains("203.0.113.5 40002 typ srflx"), "{answer}");
    assert!(!answer.contains("203.0.113.5 40000 typ srflx"), "{answer}");
    net.cmd.send(Cmd::RoomClose("stun-room".into())).unwrap();
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// A guest that could not get through: the host keeps why, in one word, and the kinds of
/// candidates each side had (counts only, no address), for its panel and a bug report. The answer
/// tells the guest this side's word, and a port forwarded by hand is offered as a candidate (the
/// router's outside address with the engine's own port).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_that_could_not_connect_leaves_a_reason_and_no_address() {
    use crate::join_net::netcheck::{self, Tier};
    use crate::join_net::rtc::{self, Cmd};
    let _turn = PARTY_TESTS.lock().await;
    // The last network check is the process's own: nothing else sets it while this reads it.
    let _last = netcheck::LAST_TEST_LOCK.lock().await;
    let stun = fake_stun("203.0.113.5:40000".parse().unwrap()).await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: vec![stun.to_string()],
        upnp: false,
        ..Settings::default()
    });
    netcheck::set_last(Some(Tier::Strict));
    let net = rtc::net().await.unwrap();
    let port = rtc::NET_PORT.load(std::sync::atomic::Ordering::Relaxed);
    let (sig, mut sig_rx) = tokio::sync::mpsc::unbounded_channel();
    let room = "why-room";
    net.cmd
        .send(Cmd::RoomOpen(room.into(), crate::join_net::Kind::Join))
        .unwrap();
    // A guest behind a strict router too: its offer has an outside (STUN) address nobody answers
    // on, and says so.
    let mut g = str0m::Rtc::builder()
        .set_crypto_provider(crate::join_net::crypto::provider())
        .build(Instant::now());
    let _ = g.add_local_candidate(
        str0m::Candidate::server_reflexive(
            ([198, 51, 100, 9], 41000).into(),
            ([192, 0, 2, 9], 9).into(),
            "udp",
        )
        .unwrap(),
    );
    let mut api = g.sdp_api();
    api.add_channel("join".into());
    let offer = api.apply().unwrap().0.to_sdp_string();
    net.cmd
        .send(Cmd::Offer {
            room: room.into(),
            gid: "g1".into(),
            sdp: offer,
            signal: sig.clone(),
        })
        .unwrap();
    net.cmd
        .send(Cmd::PeerNet {
            room: room.into(),
            gid: "g1".into(),
            net: "s".into(),
        })
        .unwrap();
    // The answer says this side's word; the forwarded-port guess comes with it or right after.
    let guess = format!("203.0.113.5 {port} typ srflx");
    let mut net_said = None;
    let mut guessed = false;
    let until = Instant::now() + Duration::from_secs(10);
    while (net_said.is_none() || !guessed) && Instant::now() < until {
        let Ok(Some((_, m))) = tokio::time::timeout(Duration::from_secs(10), sig_rx.recv()).await
        else {
            break;
        };
        if m["type"] == "answer" {
            net_said = Some(m["net"].clone());
        }
        let line = m["candidate"].as_str().or(m["sdp"].as_str()).unwrap_or("");
        guessed |= line.contains(&guess);
    }
    assert_eq!(net_said, Some(serde_json::json!("s")));
    assert!(
        guessed,
        "the router's address with the engine's own port {port}"
    );

    // The guest gives up (its page waits 15 s; the tests' line is shorter) and leaves the hub.
    tokio::time::sleep(rtc::GAVE_UP_AFTER + Duration::from_millis(300)).await;
    net.cmd
        .send(Cmd::Left {
            room: room.into(),
            gid: "g1".into(),
        })
        .unwrap();
    // Waits on the peer's state (the net task may be slow to get there), not on a fixed time.
    let peer_now = |gid: &str| {
        crate::join_net::peers_json(room)
            .into_iter()
            .find(|p| p["gid"] == gid)
            .unwrap_or_default()
    };
    let until = Instant::now() + Duration::from_secs(30);
    let mut peer = peer_now("g1");
    // (The row reads its path and its reason one after the other: both, once ended.)
    while !(peer["why"].is_string() && peer["path"] == "failed") && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(25)).await;
        peer = peer_now("g1");
    }
    assert_eq!(peer["reason"], "both_strict", "{peer}");
    assert_eq!(peer["path"], "failed", "{peer}");
    let cands = peer["cands"].as_str().unwrap();
    assert!(cands.starts_with("host lan:"), "{cands}");
    assert!(
        cands.contains("stun4:") && cands.ends_with("guest stun4:1"),
        "{cands}"
    );
    // Nothing in what a bug report carries looks like an address.
    let text = peer.to_string();
    for addr in ["203.0.113", "198.51.100", "192.0.2", "127.0.0.1"] {
        assert!(!text.contains(addr), "{text}");
    }
    // A guest that left at once (it changed its mind) is given no reason.
    net.cmd
        .send(Cmd::Offer {
            room: room.into(),
            gid: "g2".into(),
            sdp: data_offer(),
            signal: sig.clone(),
        })
        .unwrap();
    net.cmd
        .send(Cmd::Left {
            room: room.into(),
            gid: "g2".into(),
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    let mut g2 = peer_now("g2");
    while !(g2["why"] == "left" && g2["path"] == "failed") && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(25)).await;
        g2 = peer_now("g2");
    }
    assert_eq!(g2["why"], "left", "{g2}");
    assert!(g2["reason"].is_null(), "{g2}");

    net.cmd.send(Cmd::RoomClose(room.into())).unwrap();
    netcheck::set_last(None);
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
