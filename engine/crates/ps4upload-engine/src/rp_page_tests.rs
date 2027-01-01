use std::sync::{mpsc, Arc};

use ps4upload_rp::{ControllerState, LiveStats, Progress, StreamSink};
use tokio::sync::broadcast;

use super::*;
use crate::rp_ws::WsSink;

// H.264: the parameter sets, an IDR slice and a plain slice.
const HEADER: &[u8] = &[0, 0, 1, 0x67, 1];
const KEY: &[u8] = &[0, 0, 1, 0x65, 1];
const DELTA: &[u8] = &[0, 0, 1, 0x41, 1];

struct Rig {
    sh: Arc<Shared>,
    sink: WsSink,
    rx: broadcast::Receiver<Out>,
    pad: mpsc::Sender<ControllerState>,
}

fn rig() -> Rig {
    let sh = Arc::new(Shared::new());
    let (pad, input) = mpsc::channel();
    Rig {
        rx: sh.subscribe(),
        sink: WsSink::new(sh.clone(), input),
        sh,
        pad,
    }
}

impl Rig {
    /// Everything the session sent out since, into the page's queue.
    fn feed(&mut self, q: &mut PageQueue) {
        while let Ok(o) = self.rx.try_recv() {
            q.push(o, &self.sh);
        }
    }
}

fn player() -> PageQueue {
    PageQueue::new(Wire::Player { timing: false }, VIDEO_QUEUE)
}

fn take_all(q: &mut PageQueue) -> Vec<Message> {
    std::iter::from_fn(|| q.pop()).collect()
}

fn bin_kinds(m: &[Message]) -> Vec<u8> {
    m.iter()
        .filter_map(|m| match m {
            Message::Binary(b) => b.first().copied(),
            _ => None,
        })
        .collect()
}

fn texts(m: &[Message]) -> Vec<Value> {
    m.iter()
        .filter_map(|m| match m {
            Message::Text(t) => serde_json::from_str(t.as_str()).ok(),
            _ => None,
        })
        .collect()
}

#[test]
fn a_page_that_joins_gets_headers_and_waits_for_a_keyframe() {
    let mut r = rig();
    r.sink.video(HEADER, true);
    r.sink.audio(&[2; 14], true);
    r.sink.video(KEY, false);
    let mut q = player();
    q.first(&r.sh);
    let m = take_all(&mut q);
    assert_eq!(bin_kinds(&m), [0, 3]);
    let Message::Binary(h) = &m[0] else { panic!() };
    assert_eq!(&h[1..], HEADER, "the payload right after the kind");
    assert_eq!(texts(&m)[0]["stage"], "first_frame");
    assert_eq!(texts(&m)[0]["attached"], true);

    while r.rx.try_recv().is_ok() {}
    let _ = r.sink.wants_keyframe();
    r.sink.video(DELTA, false);
    r.feed(&mut q);
    assert!(q.is_empty(), "nothing it could decode");
    assert!(r.sink.wants_keyframe());
    r.sink.video(KEY, false);
    r.sink.video(DELTA, false);
    r.sink.audio(&[1, 7, 0xfc, 0xff], false);
    r.feed(&mut q);
    let m = take_all(&mut q);
    // Sound first, with the console's index, then the pictures.
    assert_eq!(bin_kinds(&m), [4, 1, 1]);
    assert_eq!(m[0], Message::Binary(vec![4, 1, 7, 0xfc, 0xff].into()));
    assert_eq!(&m[1], &Message::Binary([&[1], KEY].concat().into()));
}

#[test]
fn a_page_that_asks_for_timing_gets_kind_7() {
    let mut r = rig();
    let mut q = PageQueue::new(Wire::Player { timing: true }, VIDEO_QUEUE);
    let before = crate::room_rp::engine_us();
    r.sink.video(KEY, false);
    r.feed(&mut q);
    let Some(Message::Binary(b)) = take_all(&mut q)
        .into_iter()
        .find(|m| matches!(m, Message::Binary(_)))
    else {
        panic!()
    };
    // The stamp is made as the picture is packed for the first page.
    let after = crate::room_rp::engine_us();
    assert_eq!(b[0], 7);
    let t = u64::from_be_bytes(b[1..9].try_into().unwrap());
    // The engine's own clock, which the pong says too.
    assert!((before..=after).contains(&t), "{before} {t} {after}");
    assert_eq!(&b[9..], KEY);
}

#[test]
fn a_page_of_the_older_form_gets_its_records() {
    let mut r = rig();
    let mut q = PageQueue::new(Wire::Records, VIDEO_QUEUE);
    r.sink.video(KEY, false);
    r.sink.audio(&[0, 7, 0xfc, 0xff], false);
    r.sink.progress(Progress::Nonce);
    r.sink.progress(Progress::Stats(LiveStats::default()));
    r.feed(&mut q);
    let m = take_all(&mut q);
    assert_eq!(bin_kinds(&m), [4, 1]);
    let Some(Message::Binary(a)) = m.iter().find(|m| matches!(m, Message::Binary(_))) else {
        panic!()
    };
    assert_eq!(&a[RECORD_HEADER..], &[0xfc, 0xff]);
    let t = texts(&m);
    assert_eq!(t[0]["stage"], "streaming");
    assert!(t[1]["stats"].is_object() && t[1]["stage"].is_null());
    assert_eq!(t.len(), 2, "no stage it does not know: {t:?}");
}

#[test]
fn a_slow_page_skips_to_the_next_keyframe() {
    let mut r = rig();
    let mut q = player();
    r.sink.video(KEY, false);
    for _ in 0..20 {
        r.sink.video(DELTA, false);
    }
    r.feed(&mut q);
    let m = take_all(&mut q);
    assert_eq!(bin_kinds(&m).len(), VIDEO_QUEUE, "never a backlog");
    let skipped = 21 - VIDEO_QUEUE as u64;
    assert_eq!(r.sh.page_skips(), skipped, "each skipped picture counts");
    assert!(r.sink.wants_keyframe());
    r.sink.video(DELTA, false);
    r.feed(&mut q);
    assert!(q.is_empty());
    r.sink.video(KEY, false);
    r.feed(&mut q);
    assert_eq!(bin_kinds(&take_all(&mut q)), [1]);
    // The page hears how many.
    r.sink.progress(Progress::Stats(LiveStats {
        frames: 60,
        ..Default::default()
    }));
    r.feed(&mut q);
    let t = texts(&take_all(&mut q));
    assert_eq!(t[0]["stage"], "stats");
    assert_eq!(t[0]["stats"]["frames"], 60);
    assert_eq!(t[0]["stats"]["page_skips"], skipped + 1);
}

#[test]
fn low_latency_asks_for_a_shorter_video_queue() {
    let start = |s: &str| serde_json::from_str::<StartMsg>(s).unwrap();
    assert_eq!(start(r#"{"host":"x"}"#).depth(), VIDEO_QUEUE);
    assert_eq!(
        start(r#"{"host":"x","low_latency":true}"#).depth(),
        VIDEO_QUEUE_LOW_LATENCY
    );
}

/// The player's whole start message, as it sends it.
#[test]
fn the_start_message_says_what_to_ask_for() {
    let s: StartMsg = serde_json::from_value(json!({
        "host": "192.0.2.10:9130", "regist_key": "aa", "rp_key": "bb", "account_id": "AAAA",
        "width": 1920, "height": 1080, "fps": 60, "codec": "h264", "bitrate_kbps": 30000,
        "keep_alive_s": 60, "attach_only": false, "low_latency": false, "mic": true,
        "dualsense": true, "replay_s": 30, "timing": true, "keyboard": true, "picture": false,
    }))
    .unwrap();
    let cfg = s.ask().config();
    assert_eq!((cfg.width, cfg.height, cfg.fps), (1920, 1080, 60));
    assert_eq!(cfg.bitrate_kbps, 30_000);
    assert!(cfg.mic && cfg.keyboard);
    assert!(s.timing && s.picture == Some(false));
    assert_eq!(s.ask().keep_alive_s, 60);
    // Nothing above 1080p, and 60 s when it does not say.
    let s: StartMsg = serde_json::from_value(json!({"addr": "x", "height": 2160})).unwrap();
    assert_eq!(s.ask().config().height, 1080);
    assert_eq!(s.ask().keep_alive_s, KEEP_ALIVE_S);
}

#[test]
fn the_bitrate_is_auto_or_clamped() {
    let kbps = |height: u32, b: Option<u32>| {
        Ask {
            height,
            fps: 60,
            bitrate_kbps: b,
            keyboard: false,
            mic: false,
            keep_alive_s: 60,
            replay_s: None,
            by_page: true,
            user: None,
        }
        .config()
        .bitrate_kbps
    };
    assert_eq!(kbps(1080, None), 15_000);
    assert_eq!(kbps(720, None), 10_000);
    assert_eq!(kbps(720, Some(0)), 10_000, "0 is Auto");
    for b in [3_000, 15_000, 20_000, 30_000, 40_000, 50_000] {
        assert_eq!(kbps(1080, Some(b)), b);
    }
    assert_eq!(kbps(1080, Some(500)), crate::rp::MIN_BITRATE_KBPS);
    assert_eq!(kbps(1080, Some(u32::MAX)), crate::rp::MAX_BITRATE_KBPS);
}

#[test]
fn turning_the_picture_back_on_needs_no_restart() {
    let mut r = rig();
    let mut q = player();
    r.sink.video(HEADER, true);
    r.sink.video(KEY, false);
    r.feed(&mut q);
    take_all(&mut q);

    assert!(r.sh.switch_picture(false), "it was on");
    r.sink.video(KEY, false);
    r.sink.audio(&[0, 7, 0xfc, 0xff], false);
    r.feed(&mut q);
    let m = take_all(&mut q);
    assert!(bin_kinds(&m).is_empty(), "no picture, no sound");
    assert_eq!(texts(&m), [json!({ "picture": false })]);
    // A page that joins meanwhile is told, and gets no headers.
    let mut late = player();
    late.first(&r.sh);
    let m = take_all(&mut late);
    assert!(bin_kinds(&m).is_empty());
    assert_eq!(texts(&m)[0], json!({ "picture": false }));

    assert!(!r.sh.switch_picture(true));
    assert!(r.sink.wants_keyframe());
    r.sink.video(DELTA, false);
    r.sink.video(KEY, false);
    r.feed(&mut q);
    let m = take_all(&mut q);
    assert_eq!(
        bin_kinds(&m),
        [0, 1],
        "the header again, then from a keyframe"
    );
    assert_eq!(texts(&m), [json!({ "picture": true })]);
}

#[test]
fn the_end_is_said_with_its_reason() {
    let mut r = rig();
    let mut q = player();
    r.sink.video(KEY, false);
    let e = anyhow::anyhow!("session init refused (HTTP 403): 80108b26");
    r.sh.set_last_word(error_status(&e));
    r.sh.finish(Some(format!("{e:#}")));
    r.feed(&mut q);
    assert!(q.ended());
    let m = take_all(&mut q);
    assert!(
        bin_kinds(&m).is_empty(),
        "pictures still waiting are dropped"
    );
    let last = texts(&m).pop().unwrap();
    assert_eq!(last["stage"], "error");
    assert_eq!(last["code"], "pairing_unknown");
}

#[test]
fn errors_have_their_own_codes() {
    let code = |t: &str| error_status(&anyhow::anyhow!("{t}"))["code"].clone();
    assert_eq!(code("session init refused (HTTP 403): 80108b12"), "rp_off");
    assert_eq!(
        code("the PS4 took no Remote Play connection (connecting for session init: x (os error 10061))"),
        "rp_off"
    );
    assert_eq!(code("session init refused (HTTP 403): 80108bff"), "refused");
    assert_eq!(
        code("the console refused the control session (HTTP 403)"),
        "keys"
    );
    let held = error_status(&anyhow::anyhow!(
        "the console refused the control session (HTTP 403) 80108bff"
    ));
    assert_eq!(
        (&held["code"], &held["retry_s"]),
        (&json!("busy"), &json!(36))
    );
    assert_eq!(code("the PS4 did not wake within 60 s"), "wake_failed");
    assert_eq!(code(PASSCODE_CANCELLED), "passcode_cancelled");
    assert_eq!(code(PASSCODE_TOO_MANY), "passcode_too_many");
    assert_eq!(code(PASSCODE_TIMEOUT), "passcode_timeout");
    assert_eq!(code(CTRL_NO_SESSION_ID), "no_session_id");
    assert_eq!(
        code("the console stopped sending: nothing for 15 s"),
        "lost"
    );
    assert_eq!(code("something else"), "other");
    let busy = error_status(&anyhow::anyhow!("x").context(NotReady::Busy(Duration::from_secs(30))));
    assert_eq!(
        (busy["code"].as_str(), busy["retry_s"].as_u64()),
        (Some("busy"), Some(30))
    );
    let e = anyhow::Error::new(NotReady::Unreachable);
    assert_eq!(error_status(&e)["code"], "unreachable");
}

fn closed(n: u32) -> InitClosed {
    InitClosed {
        in_a_row: n,
        wait: closed_wait(n),
    }
}

#[test]
fn a_closed_start_after_our_session_waits_it_out() {
    let v = slot_held(Some(Duration::from_secs(10)), closed(1), "x");
    assert_eq!(
        (v["code"].as_str(), v["retry_s"].as_u64()),
        (Some("busy"), Some(15))
    );
    let v = slot_held(Some(Duration::from_secs(157)), closed(3), "x");
    assert_eq!(
        (v["code"].as_str(), v["retry_s"].as_u64()),
        (Some("busy"), Some(60))
    );
    assert_eq!(v["since_ours_s"], 157);
    // Waited out five times: the PS4 has not let go, and the player says so.
    let v = slot_held(Some(Duration::from_secs(400)), closed(HELD_AFTER + 1), "x");
    assert_eq!(v["code"], "held");
    assert!(v["retry_s"].is_null());
    // Long after ours, or never ours: another device.
    let v = slot_held(Some(OURS_FOR + Duration::from_secs(1)), closed(1), "x");
    assert_eq!(v["code"], "in_use");
    assert_eq!(slot_held(None, closed(1), "x")["code"], "in_use");
}

/// A session ends (our stop), the app restarts, and the next starts are closed by the PS4: each
/// is "busy" with a growing wait, never "another device".
#[test]
fn the_last_session_survives_a_restart_on_disk() {
    let dir = crate::test_tmp::temp_path(format!("ps4u-rp-slot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let host = "10.250.7.20";
    let ended = Ok(StreamReport {
        slot_taken: true,
        ..Default::default()
    });
    let word = last_word(&Slots::default(), Some(&dir), host, &ended, 3);
    assert_eq!(
        (word["stage"].as_str(), word["ws_dropped"].as_u64()),
        (Some("ended"), Some(3))
    );
    let after = Slots::default();
    let refused = |h: &str| {
        let r = Err(anyhow::Error::new(
            ps4upload_rp::rp_stream::guard::closed_answer(h),
        ));
        last_word(&after, Some(&dir), h, &r, 0)
    };
    let got: Vec<(String, Option<u64>)> = (0..HELD_AFTER + 1)
        .map(|_| {
            let v = refused(host);
            (
                v["code"].as_str().unwrap().to_string(),
                v["retry_s"].as_u64(),
            )
        })
        .collect();
    assert_eq!(got[0], ("busy".into(), Some(15)));
    assert_eq!(got[4], ("busy".into(), Some(120)));
    assert_eq!(got[5], ("held".into(), None));
    assert_eq!(refused("10.250.7.21")["code"], "in_use");
    // Broken: nothing, not an error.
    let p = dir.join(SLOT_FILE);
    std::fs::write(&p, b"{not json").unwrap();
    assert!(read_slot_file(&p).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stop_during_the_wake_is_not_remembered_as_our_session() {
    let ended = json!({"stage": "ended", "frames": 0});
    assert!(!ended_holding_the_slot(&ended, false));
    assert!(ended_holding_the_slot(&ended, true));
    assert!(ended_holding_the_slot(
        &json!({"stage": "error", "code": "lost"}),
        false
    ));
    assert!(!ended_holding_the_slot(
        &json!({"stage": "error", "code": "unreachable"}),
        false
    ));
}

#[test]
fn pad_states_from_before_the_stream_are_not_replayed() {
    let mut r = rig();
    let press = |b: u32| ControllerState {
        buttons: b,
        ..Default::default()
    };
    // During the wake: a press and a release, then a button still held as the stream starts.
    for b in [1, 0, 2] {
        r.pad.send(press(b)).unwrap();
    }
    assert_eq!(r.sink.input().map(|p| p.buttons), Some(2));
    assert!(r.sink.input().is_none());
    // Streaming: each one in order.
    for b in [0, 4, 0] {
        r.pad.send(press(b)).unwrap();
    }
    let got: Vec<u32> = std::iter::from_fn(|| r.sink.input())
        .map(|p| p.buttons)
        .collect();
    assert_eq!(got, [0, 4, 0]);
}

#[test]
fn the_page_taking_over_tells_the_one_before() {
    let sh = Shared::new();
    sh.enable_mic(true);
    let (a, mut to_a) = sh.add_viewer();
    sh.take_over(a);
    sh.mic_switch(true);
    let (b, mut to_b) = sh.add_viewer();
    sh.take_over(b);
    assert_eq!(to_a.try_recv().unwrap(), r#"{"stage":"moved"}"#);
    assert!(to_b.try_recv().is_err());
    assert!(!sh.mic_on(), "the new page has not asked for the mic");
    assert!(!sh.let_go(a), "the controller is the new page's");
    assert!(sh.let_go(b));
}

#[test]
fn what_feeds_the_controller_is_kept_short() {
    let v = pad_from(&json!({
        "inputs": ["keys", "secret"],
        "pads": [{"id": "x".repeat(500), "mapping": "standard", "axes": 4, "rest_end": "a,b", "more": 1}],
        "other": 1,
    }));
    assert_eq!(v["inputs"], json!(["keys"]));
    assert_eq!(v["pads"][0]["id"].as_str().unwrap().len(), 96);
    assert!(v["pads"][0]["rest_end"].is_null() && v["pads"][0]["more"].is_null());
    assert!(v["other"].is_null());
}
