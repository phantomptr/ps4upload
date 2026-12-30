// Play Rooms voice and chat over real guest sockets (included into join.rs's tests, for its fakes):
// one guest on the PS4's controller and two viewers on /api/join/ws, and the host's side, all
// talking at once. Every pad frame still reaches the controller, everyone hears the other three
// (never themselves), the bytes match the budget (join_voice.rs), and a Poor route pauses voice.

use super::*;
use crate::join_voice::{up_frame, KIND_VOICE_DOWN};
use crate::room_rp::{test_live, LIVE_TEST_LOCK};
use std::sync::atomic::AtomicUsize;

/// What a guest's socket got: voice bundles (bytes, frames by speaker) and text.
#[derive(Default)]
struct Heard {
    bundles: AtomicUsize,
    bytes: AtomicUsize,
    frames: Mutex<HashMap<u8, usize>>,
    text: Mutex<Vec<serde_json::Value>>,
}

impl Heard {
    fn texts_with(&self, k: &str) -> Vec<serde_json::Value> {
        self.text
            .lock()
            .unwrap()
            .iter()
            .filter_map(|v| v.get(k).cloned())
            .collect()
    }
}

type Sink_ = futures_util::stream::SplitSink<Guest_, TMsg>;

/// Reads a guest's socket until it closes.
fn listen(mut rx: futures_util::stream::SplitStream<Guest_>, heard: Arc<Heard>) {
    tokio::spawn(async move {
        while let Some(Ok(m)) = rx.next().await {
            match m {
                TMsg::Binary(b) if b.first() == Some(&KIND_VOICE_DOWN) => {
                    heard.bundles.fetch_add(1, Ordering::Relaxed);
                    heard.bytes.fetch_add(b.len(), Ordering::Relaxed);
                    let f = crate::join_voice::parse_bundle(&b).expect("a well-formed bundle");
                    let mut by = heard.frames.lock().unwrap();
                    for (sid, _, _) in f {
                        *by.entry(sid).or_default() += 1;
                    }
                }
                TMsg::Text(t) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(t.as_str()) {
                        heard.text.lock().unwrap().push(v);
                    }
                }
                _ => {}
            }
        }
    });
}

async fn join_as(
    url: &str,
    key: &str,
    console: &str,
    name: &str,
    role: &str,
) -> (Sink_, Arc<Heard>) {
    let mut g = guest(
        url,
        serde_json::json!({"hello": {"invite": key, "name": name, "role": role, "caps": ["viewers"]}}),
    )
    .await;
    assert_eq!(next(&mut g).await["stage"], "asking");
    allow_next(console, true).await;
    let j = next_with(&mut g, "stage").await;
    assert_eq!(j["stage"], "joined", "{j}");
    let (mut tx, rx) = g.split();
    let heard = Arc::new(Heard::default());
    listen(rx, heard.clone());
    for m in [r#"{"notice": 1}"#, r#"{"mic": "on"}"#] {
        tx.send(TMsg::Text(m.into())).await.unwrap();
    }
    (tx, heard)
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

/// The room's viewers as the host's view lists them (ids only), for join_comms to fill in.
fn host_viewers(console: &str) -> serde_json::Value {
    let ids: Vec<serde_json::Value> = with_party(&host_key(console), |p| {
        p.guests
            .iter()
            .filter(|g| g.active() && g.viewer())
            .map(|g| serde_json::json!({"id": g.id}))
            .collect()
    })
    .unwrap_or_default();
    serde_json::json!({ "viewers": ids })
}

/// Voice frames each talker sends, 20 ms apart.
const FRAMES: u16 = 100;
const OPUS: usize = 60;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_player_and_viewers_talk_while_the_controller_plays_on() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        ..Settings::default()
    });
    let console = "10.77.0.61";
    let url = serve().await;
    set_live(console, 1);
    let live = test_live::Session::start(console);
    let (ci, h) = local();
    let s = body(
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
    .await;
    let key = s["invite"]["key"].as_str().unwrap().to_string();

    // The host's side of the room's talk: one link reading what it hears, one sending.
    let mut host =
        crate::join_comms::attach(console, crate::join_comms::HOST_PID, "Host", None, true);
    host.on_text(r#"{"notice": 1}"#);
    let host_heard = Arc::new(AtomicUsize::new(0));
    let (host_stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
    let hh = host_heard.clone();
    let host_rx = tokio::spawn(async move {
        loop {
            tokio::select! {
                m = host.next(false) => if let Message::Binary(b) = m {
                    hh.fetch_add(crate::join_voice::parse_bundle(&b).map_or(0, |f| f.len()), Ordering::Relaxed);
                },
                _ = &mut stopped => return,
            }
        }
    });
    let host_tx =
        crate::join_comms::attach(console, crate::join_comms::HOST_PID, "Host", None, true);
    host_tx.on_text(r#"{"room_mic": "on"}"#);

    let (sam, sam_h) = join_as(&url, &key, console, "Sam", "player").await;
    let (kim, kim_h) = join_as(&url, &key, console, "Kim", "viewer").await;
    let (lee, lee_h) = join_as(&url, &key, console, "Lee", "viewer").await;
    assert_ne!(live.seat(), 0, "Sam has the controller");
    let mut sinks = vec![sam, kim, lee];
    // Viewers listen until the host lets them talk: here, both.
    let viewers: Vec<u64> = host_state(console).await["viewers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["id"].as_u64())
        .collect();
    assert_eq!(viewers.len(), 2);
    for id in viewers {
        let (ci, h) = local();
        let b = serde_json::json!({"addr": console, "id": id, "talk": true});
        let r = viewer_set(ci, h, Json(serde_json::from_value(b).unwrap())).await;
        assert_eq!(r.status(), StatusCode::OK);
    }
    // Their mics go on now (refused while they only listened).
    for s in sinks[1..].iter_mut() {
        s.send(TMsg::Text(r#"{"mic": "on"}"#.into()))
            .await
            .unwrap();
    }
    until("the viewers' mics are on", || {
        let mut v = host_viewers(console);
        crate::join_comms::extend_state(console, &mut v);
        v["viewers"]
            .as_array()
            .is_some_and(|a| a.len() == 2 && a.iter().all(|g| g["voice"]["mic"] == true))
    })
    .await;
    let st = until_state(console, "everyone's voice", |s| {
        let all: Vec<&serde_json::Value> = s["guests"]
            .as_array()
            .into_iter()
            .chain(s["viewers"].as_array())
            .flatten()
            .collect();
        all.len() == 3 && all.iter().all(|g| g["voice"]["accepted"] == true)
    })
    .await;
    assert_eq!(st["room"]["voice"], "open");

    // Sam plays (a pad frame every 20 ms, ✕ on and off) while all four talk.
    let before = live.sent().len();
    let mut every = tokio::time::interval(Duration::from_millis(20));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let start = Instant::now();
    for i in 0..FRAMES {
        every.tick().await;
        let b = if i % 2 == 0 {
            vpad::app_button::CROSS
        } else {
            0
        };
        sinks[0]
            .send(TMsg::Binary(frame(u32::from(i) + 1, b, &[], None).into()))
            .await
            .unwrap();
        for s in sinks.iter_mut() {
            s.send(TMsg::Binary(up_frame(i, 120, &[0x55; OPUS]).into()))
                .await
                .unwrap();
        }
        host_tx.on_binary(&up_frame(i, 120, &[0x66; OPUS]));
    }
    let talk_s = start.elapsed().as_secs_f64();
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Every change of Sam's controller went through (presses held at least a frame each).
    let presses = live.sent()[before..]
        .iter()
        .filter(|s| s.buttons & ps4upload_rp::button::CROSS != 0)
        .count();
    assert!(
        presses >= usize::from(FRAMES) / 2 * 85 / 100,
        "{presses} presses of {}",
        FRAMES / 2
    );

    // Each guest hears the other three (two guests and the host) and never themselves.
    for (h, who) in [(&sam_h, "Sam"), (&kim_h, "Kim"), (&lee_h, "Lee")] {
        let by = h.frames.lock().unwrap().clone();
        assert_eq!(by.len(), 3, "{who}: {by:?}");
        for (sid, n) in &by {
            assert!(
                *n >= FRAMES as usize * 85 / 100,
                "{who} got {n} of {sid}'s"
            );
        }
    }
    assert!(host_heard.load(Ordering::Relaxed) >= 3 * FRAMES as usize * 85 / 100);
    // Bytes against the budget: 3 speakers × 50 frames/s × (60 B Opus + 4 B) + 2 B a bundle. By the
    // frames this test really sent a second: a busy computer sends them later than every 20 ms.
    let bytes = kim_h.bytes.load(Ordering::Relaxed) as f64;
    let bundles = kim_h.bundles.load(Ordering::Relaxed) as f64;
    let kbps = bytes * 8.0 / 1000.0 / talk_s;
    let per_s = f64::from(FRAMES) / talk_s;
    let want =
        3.0 * per_s * (OPUS as f64 + 4.0) * 8.0 / 1000.0 + bundles * 2.0 * 8.0 / 1000.0 / talk_s;
    assert!((kbps - want).abs() <= want * 0.2, "{kbps:.1} vs {want:.1}");

    // Kim's route turns Poor: her voice pauses within a second or so (the status tick).
    sinks[1]
        .send(TMsg::Text(
            r#"{"stats": {"frames": 100, "tier": "poor", "route": "lan"}}"#.into(),
        ))
        .await
        .unwrap();
    let t = Instant::now();
    while !kim_h
        .texts_with("voice")
        .iter()
        .any(|v| v["paused"] == "poor")
    {
        assert!(
            t.elapsed() < Duration::from_millis(2500),
            "voice not paused"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Chat over the same sockets: Lee's line (a viewer's) reaches Sam with Lee's name.
    sinks[2]
        .send(TMsg::Text(r#"{"chat": {"text": "gg"}}"#.into()))
        .await
        .unwrap();
    let t = Instant::now();
    while !sam_h
        .texts_with("chat")
        .iter()
        .any(|c| c["text"] == "gg" && c["from"] == "Lee")
    {
        assert!(t.elapsed() < Duration::from_secs(2), "chat line not heard");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    for s in sinks.iter_mut() {
        let _ = s.send(TMsg::Text(r#"{"leave":1}"#.into())).await;
    }
    drop(sinks);
    let _ = host_stop.send(());
    host_rx.await.unwrap();
    drop(host_tx);
    close_party(console);
    set_live(console, 0);
}
