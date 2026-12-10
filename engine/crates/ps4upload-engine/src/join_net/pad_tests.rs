// The phone link over the internet (pad_link.rs on crate::join_net), included into
// `join::tests::pad_internet` for Play Together's settings and its test turns: a phone anywhere as
// a controller (touchpad, motion, rumble back) and as a watcher, over a WebRTC data channel
// labelled "pad" through a fake hub; New link, internet invites off and the other kind's label.

use super::*;
use crate::join_net::tests::{connect_guest_on, FakeHub, GIn, TestGuest};
use crate::room_rp::test_live;

/// The host's routes, called as the app calls them.
async fn net_link(new: bool) -> Response {
    crate::pad_link::set_internet(
        HeaderMap::new(),
        Json(serde_json::from_value(serde_json::json!({ "new": new })).unwrap()),
    )
    .await
}

async fn pad_status() -> serde_json::Value {
    crate::pad_link::get_status(HeaderMap::new(), Query(Default::default()))
        .await
        .0
}

async fn close_link() {
    let _ = crate::pad_link::set_open(
        HeaderMap::new(),
        Json(serde_json::from_value(serde_json::json!({ "open": false })).unwrap()),
    )
    .await;
}

fn hub_settings(hub: &FakeHub) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        hub_url: hub.url.clone(),
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
}

/// Polls the phone link's status until `f` holds (10 s).
async fn until_pads(what: &str, f: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
    for _ in 0..400 {
        let s = pad_status().await;
        if f(&s) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}: {}", pad_status().await);
}

/// The internet link's room and key, as its link carries them.
fn room_and_key(s: &serde_json::Value) -> (String, String) {
    let url = s["internet"]["url"].as_str().unwrap();
    let frag = url.split_once('#').unwrap().1;
    let get = |k: &str| {
        frag.split('&')
            .find_map(|p| p.strip_prefix(&format!("{k}=")))
            .unwrap()
            .to_string()
    };
    (get("room"), get("k"))
}

const DEVICE: &str = "00112233445566778899aabbccddeeff";

/// A phone's hello on its channel, and the stage it is answered.
async fn hello(g: &mut TestGuest, key: &str, watch: bool) -> serde_json::Value {
    hello_as(g, key, watch, DEVICE).await
}

async fn hello_as(g: &mut TestGuest, key: &str, watch: bool, device: &str) -> serde_json::Value {
    let mut h = serde_json::json!({"t": key, "name": "pixel", "d": device});
    if watch {
        h["w"] = 1.into();
    }
    g.text(serde_json::json!({ "hello": h }));
    g.next_with("stage").await
}

/// The host answers the internet phone waiting first (as the Allow over the picture does).
async fn answer_next(allow: bool) {
    let s = until_pads("an internet phone asking", |s| {
        s["pending"][0]["via"] == "internet"
    })
    .await;
    let id = s["pending"][0]["id"].as_u64().unwrap();
    let r = crate::pad_link::decide(Json(
        serde_json::from_value(serde_json::json!({"id": id, "allow": allow})).unwrap(),
    ))
    .await;
    assert_eq!(r.0["ok"], true);
}

/// Asks, is allowed, and is in: the next stage after the host's yes, with the reconnect token the
/// engine gave it first as `rt`.
async fn allowed_in(g: &mut TestGuest, key: &str, watch: bool) -> serde_json::Value {
    assert_eq!(hello(g, key, watch).await["stage"], "asking");
    answer_next(true).await;
    let rt = g.next_with("rt").await["rt"].clone();
    assert!(rt.as_str().is_some_and(|t| t.len() == 32), "{rt}");
    let mut v = g.next_with("stage").await;
    v["rt"] = rt;
    v
}

/// A phone coming back with the reconnect token it was given.
async fn hello_rt(g: &mut TestGuest, key: &str, watch: bool, rt: &serde_json::Value) -> serde_json::Value {
    let mut h = serde_json::json!({"t": key, "name": "pixel", "d": DEVICE, "rt": rt});
    if watch {
        h["w"] = 1.into();
    }
    g.text(serde_json::json!({ "hello": h }));
    g.next_with("stage").await
}

/// Why the phone is told it is out (the "joined" statuses before it skipped).
async fn refused_why(g: &mut TestGuest) -> serde_json::Value {
    loop {
        let v = g.next_with("stage").await;
        if v["stage"] == "refused" {
            return v["why"].clone();
        }
    }
}

/// Text messages within `ms` (none expected: the channel's session never started).
async fn silent_for(g: &mut TestGuest, ms: u64) -> bool {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    loop {
        match tokio::time::timeout_at(until, g.rx.recv()).await {
            Err(_) => return true,
            Ok(Some(
                GIn::Text(_) | GIn::Binary(_) | GIn::Media(..) | GIn::Audio(_) | GIn::Voice(_),
            )) => return false,
            Ok(Some(GIn::Ping)) => {}
            Ok(None) => return true,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_link_revokes_the_old_one_and_internet_invites_off_closes_it() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = crate::room_rp::LIVE_TEST_LOCK.lock().await;
    let hub = FakeHub::start().await;
    hub_settings(&hub);
    close_link().await;
    let _live = test_live::Session::start("10.77.0.72");
    let (room1, key1) = room_and_key(&body(net_link(false).await).await);
    until("hosted", || hub.has_host(&room1)).await;
    let mut kept = connect_guest_on(&hub.url, &room1, "pad").await;
    let v = allowed_in(&mut kept, &key1, false).await;
    assert_eq!(v["stage"], "joined");
    let kept_rt = v["rt"].clone();
    // Another phone still waiting for the host's answer when the link is replaced.
    let mut waiting = connect_guest_on(&hub.url, &room1, "pad").await;
    let v = hello_as(
        &mut waiting,
        &key1,
        true,
        "ffeeddccbbaa99887766554433221100",
    )
    .await;
    assert_eq!(v["stage"], "asking");
    until_pads("asking", |s| s["pending"].as_array().unwrap().len() == 1).await;

    // New link: a new room and key; the old room closes (its link stops working), the phone
    // waiting is told so and leaves the list, the one allowed keeps playing.
    let (room2, key2) = room_and_key(&body(net_link(true).await).await);
    assert_eq!(refused_why(&mut waiting).await, "key");
    assert!(pad_status().await["pending"].as_array().unwrap().is_empty());
    assert_ne!(room1, room2);
    assert_ne!(key1, key2);
    until("the old room closed", || !hub.has_host(&room1)).await;
    until("the new room hosted", || hub.has_host(&room2)).await;
    // The old key on the new room: refused.
    let mut old = connect_guest_on(&hub.url, &room2, "pad").await;
    assert_eq!(hello(&mut old, &key1, false).await["why"], "key");
    // A phone already in keeps playing.
    assert_eq!(kept.next_with("stage").await["stage"], "joined");
    // But its reconnect token went with the old link: on the new one it asks again.
    let mut again = connect_guest_on(&hub.url, &room2, "pad").await;
    assert_eq!(hello_rt(&mut again, &key2, false, &kept_rt).await["stage"], "asking");
    answer_next(false).await;
    assert_eq!(refused_why(&mut again).await, "denied");

    // A Play Together channel in the phone link's room gets no session at all.
    let mut other = connect_guest_on(&hub.url, &room2, "join").await;
    other.text(serde_json::json!({"hello": {"invite": key2, "name": "x"}}));
    assert!(
        silent_for(&mut other, 800).await,
        "a join channel in a pad room"
    );

    // Internet invites off: the room closes, and no internet link is made.
    let (ci, h) = local();
    let _ = set_settings(
        ci,
        h,
        Json(SettingsBody {
            addr: None,
            guest_profiles: None,
            block_system_buttons: None,
            max_players: None,
            stream_seat: None,
            internet_invites: Some(false),
            invites: None,
            hub_url: None,
            page_base: None,
            stun: None,
            reset: None,
            upnp: None,
            port: None,
            video_track: None,
            play_discovery: None,
        }),
    )
    .await;
    until("the room closed", || !hub.has_host(&room2)).await;
    let s = pad_status().await;
    assert!(s["internet"].is_null());
    assert_eq!(s["internet_invites"], false);
    let r = net_link(false).await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert_eq!(body(r).await["error"], "internet_off");

    close_link().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
