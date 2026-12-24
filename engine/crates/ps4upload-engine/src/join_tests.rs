use super::link::{unseated, Cmd, Event, LinkState, OpenResult, Port, SlotIo, HOLD};
use super::*;

#[test]
fn a_guest_page_report_keeps_numbers_only_and_says_how_the_picture_looks() {
    let t0 = Instant::now();
    let s = Stats::default();
    assert_eq!(s.page_json(t0), serde_json::Value::Null);
    assert_eq!(s.quality(t0), None);
    // Without a frame count it is not a report; odd values are dropped or clamped.
    s.page_report(&serde_json::json!({"stalls": 3}), t0);
    assert_eq!(s.page_json(t0), serde_json::Value::Null);
    s.page_report(
        &serde_json::json!({
            "frames": 600, "dropped": -4, "late": "x", "decode_ms": 3.456, "stalls": 0,
            "stall_ms": 0, "decoder": "<script>", "name": "Ann"
        }),
        t0,
    );
    let v = s.page_json(t0);
    assert_eq!(v["frames"], 600);
    assert_eq!(v["dropped"], 0);
    assert_eq!(v["late"], 0);
    assert_eq!(v["decode_ms"], 3.5);
    assert_eq!(v["decoder"], serde_json::Value::Null);
    assert!(v.get("name").is_none());
    assert_eq!(s.quality(t0), Some("smooth"));
    // Another inside the gap is ignored.
    s.page_report(
        &serde_json::json!({"frames": 700, "stall_ms": 5000}),
        t0 + Duration::from_millis(500),
    );
    assert_eq!(s.page_json(t0)["frames"], 600);
    // Stalled 400 ms since the last: it stutters; 2 s more: poor; none: smooth again.
    let t1 = t0 + Duration::from_secs(2);
    s.page_report(
        &serde_json::json!({"frames": 700, "stalls": 2, "stall_ms": 400, "decoder": "webcodecs"}),
        t1,
    );
    assert_eq!(s.quality(t1), Some("stutters"));
    assert_eq!(s.page_json(t1)["decoder"], "webcodecs");
    let t2 = t1 + Duration::from_secs(2);
    s.page_report(&serde_json::json!({"frames": 720, "stall_ms": 2400}), t2);
    assert_eq!(s.quality(t2), Some("poor"));
    assert_eq!(s.page_json(t2)["stall_ms_recent"], 2000);
    let t3 = t2 + Duration::from_secs(2);
    s.page_report(&serde_json::json!({"frames": 840, "stall_ms": 2400}), t3);
    assert_eq!(s.quality(t3), Some("smooth"));
    // A new picture (a reconnect) starts its totals over: counted from zero, not negative.
    let t4 = t3 + Duration::from_secs(2);
    s.page_report(&serde_json::json!({"frames": 10, "stall_ms": 120}), t4);
    assert_eq!(s.page_json(t4)["stall_ms_recent"], 120);
    // A page that stopped reporting says nothing.
    assert_eq!(s.quality(t4 + Duration::from_secs(11)), None);
}

#[test]
fn the_left_line_says_when_the_page_started_a_still_picture_again() {
    // An iPhone's first try froze until the page was opened again.
    let t0 = Instant::now();
    let s = Stats::default();
    s.page_report(
        &serde_json::json!({"frames": 300, "decoder": "track", "restarts": 2}),
        t0,
    );
    assert_eq!(s.page_json(t0)["restarts"], 2);
    assert!(s
        .page_line()
        .contains("300 drawn, 0 stalls, started again 2 times (it stood still)"));
}

#[test]
fn a_guest_page_that_never_drew_says_why_and_the_left_line_has_it() {
    // #720: an iPhone that showed no picture sent nothing, so the host's log could not say
    // which decoder failed.
    let t0 = Instant::now();
    let s = Stats::default();
    assert_eq!(s.page_line(), "the page never reported its picture");
    s.page_report(
        &serde_json::json!({
            "frames": 0, "decoder": "webcodecs", "problem": "decode", "codec": "avc1.640028"
        }),
        t0,
    );
    let v = s.page_json(t0);
    assert_eq!(v["problem"], "decode");
    assert_eq!(v["codec"], "avc1.640028");
    assert_eq!(
        s.page_line(),
        "picture webcodecs avc1.640028 (decode): 0 drawn, 0 stalls"
    );
    // Only known problems and plain codec strings are kept.
    let t1 = t0 + Duration::from_secs(2);
    s.page_report(
        &serde_json::json!({"frames": 5, "problem": "<b>", "codec": "avc1;<x>"}),
        t1,
    );
    let v = s.page_json(t1);
    assert_eq!(v["problem"], serde_json::Value::Null);
    assert_eq!(v["codec"], serde_json::Value::Null);
}

#[test]
fn the_left_line_says_how_the_guests_sound_went() {
    // #720: an iPhone guest's sound stuttered and the host's log said nothing about it.
    let t0 = Instant::now();
    let s = Stats::default();
    s.page_report(
        &serde_json::json!({
            "frames": 300, "decoder": "track", "snd": "wasm", "snd_decoded": 900,
            "snd_concealed": 4, "snd_underruns": 12, "snd_dropped": 30
        }),
        t0,
    );
    assert_eq!(
            s.page_line(),
            "picture track ?: 300 drawn, 0 stalls; sound wasm: 900 decoded, 4 covered, 12 ran dry, 30 dropped"
        );
    assert_eq!(s.page_json(t0)["snd_underruns"], 12);
    let t1 = t0 + Duration::from_secs(2);
    s.page_report(
        &serde_json::json!({"frames": 10, "snd": "mse", "snd_jumps": 3}),
        t1,
    );
    assert!(s.page_line().ends_with("; sound mse: 3 jumps"));
    // An unknown path is not kept, and with it no sound part.
    let t2 = t1 + Duration::from_secs(2);
    s.page_report(
        &serde_json::json!({"frames": 20, "snd": "<x>", "snd_jumps": 3}),
        t2,
    );
    assert!(!s.page_line().contains("sound"));
}

#[test]
fn guest_keyframe_asks_are_spaced() {
    let t0 = Instant::now();
    let mut k = KeyAsk::default();
    assert!(k.take(t0));
    assert!(!k.take(t0 + Duration::from_millis(400)));
    assert!(!k.take(t0 + KEY_ASK_GAP - Duration::from_millis(1)));
    assert!(k.take(t0 + KEY_ASK_GAP));
    assert!(!k.take(t0 + KEY_ASK_GAP + Duration::from_millis(10)));
}
use crate::vpad::{bind_err, Ack, Bind, ConsoleUser, Opened, Output, SlotFailure, StateItem};
use std::sync::atomic::{AtomicBool, AtomicI64};

// ── pad frames ──

fn frame(seq: u32, buttons: u32, touch: &[(u8, u16, u16)], motion: Option<[f32; 6]>) -> Vec<u8> {
    let mut b = vec![KIND_PAD];
    b.extend_from_slice(&seq.to_le_bytes());
    b.extend_from_slice(&buttons.to_le_bytes());
    b.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
    b.push(touch.len() as u8);
    for (id, x, y) in touch {
        b.push(*id);
        b.extend_from_slice(&x.to_le_bytes());
        b.extend_from_slice(&y.to_le_bytes());
    }
    if let Some(m) = motion {
        b.push(PAD_MOTION);
        for f in m {
            b.extend_from_slice(&f.to_le_bytes());
        }
    }
    b
}

#[test]
fn a_pad_frame_reads_as_the_guest_page_writes_it() {
    let app = vpad::app_button::PS | vpad::app_button::CROSS;
    let (seq, s) = parse_pad(&frame(u32::MAX - 1, app, &[], None), false).unwrap();
    assert_eq!(seq, u32::MAX - 1, "a clock-based seq is fine");
    let pad = vpad::button::PS | vpad::button::CROSS | vpad::button::L2 | vpad::button::R2;
    assert_eq!(s.buttons, pad);
    assert_eq!(
        (s.lx, s.ly, s.rx, s.ry, s.l2, s.r2),
        (10, 20, 30, 40, 50, 60)
    );
    assert!(s.touch.is_empty() && s.motion.is_none());
    let (_, s) = parse_pad(
        &frame(
            1,
            0,
            &[(0, 100, 200), (1, 1900, 1000)],
            Some([0.5, 0.0, -1.0, 0.0, 1.0, 0.25]),
        ),
        false,
    )
    .unwrap();
    assert_eq!(s.touch.len(), 2);
    assert_eq!(s.touch[1].x, 1900);
    assert_eq!(s.motion.unwrap().accel, [0.0, 1.0, 0.25]);
    // malformed: three fingers, short, trailing bytes, bad motion, wrong kind
    assert!(parse_pad(&frame(1, 0, &[(0, 0, 0); 3], None), false).is_none());
    let f = frame(1, 0, &[(0, 1, 1)], None);
    assert!(parse_pad(&f[..f.len() - 1], false).is_none());
    let mut f = frame(1, 0, &[], None);
    f.push(9);
    assert!(parse_pad(&f, false).is_none());
    assert!(parse_pad(
        &frame(1, 0, &[], Some([f32::NAN, 0., 0., 0., 0., 0.])),
        false
    )
    .is_none());
    assert!(parse_pad(
        &frame(1, 0, &[], Some([f32::INFINITY, 0., 0., 0., 0., 0.])),
        false
    )
    .is_none());
    let mut f = frame(1, 0, &[], None);
    f[0] = 8;
    assert!(parse_pad(&f, false).is_none());
}

#[test]
fn out_of_range_motion_is_held_to_a_real_pads_or_dropped_never_the_whole_frame() {
    let cross = vpad::app_button::CROSS;
    // beyond what a DualSense reads: held to its range
    let (_, s) = parse_pad(
        &frame(1, cross, &[], Some([500.0, -500.0, 1.0, 99.0, -99.0, 0.5])),
        false,
    )
    .unwrap();
    let m = s.motion.unwrap();
    assert_eq!(m.gyro, [GYRO_MAX, -GYRO_MAX, 1.0]);
    assert_eq!(m.accel, [ACCEL_MAX, -ACCEL_MAX, 0.5]);
    // no reading at all (the helper refuses beyond 1e6): the motion goes, the press stays
    for bad in [1e6_f32, -2e5, 3.4e38] {
        let (_, s) = parse_pad(
            &frame(2, cross, &[(0, 5, 6)], Some([0.0, 0.0, 0.0, 0.0, bad, 0.0])),
            false,
        )
        .unwrap();
        assert!(s.motion.is_none(), "{bad}");
        assert_eq!(s.buttons & vpad::button::CROSS, vpad::button::CROSS);
        assert_eq!(s.touch.len(), 1);
    }
    // everything that reaches the helper is well inside its own limit
    for x in [-1e5_f32, 1e5, 12345.0] {
        let (_, s) = parse_pad(&frame(3, 0, &[], Some([x; 6])), false).unwrap();
        let m = s.motion.unwrap();
        assert!(m.gyro.iter().chain(m.accel.iter()).all(|v| v.abs() <= 40.0));
    }
}

#[test]
fn a_native_apps_pad_frame_keeps_its_libscepad_buttons() {
    use vpad::button as pad;
    let raw = pad::CROSS | pad::PS | pad::TOUCHPAD;
    let (_, s) = parse_pad(&frame(1, raw | 0x8000_0000, &[], None), true).unwrap();
    // Triggers 50 / 60 in the frame press L2 / R2 too; the unknown top bit is dropped.
    assert_eq!(s.buttons, raw | pad::L2 | pad::R2);
    // Read as the app layout, the same bits would be other buttons.
    let (_, s) = parse_pad(&frame(1, raw, &[], None), false).unwrap();
    assert_ne!(s.buttons & !(pad::L2 | pad::R2), raw);
}

#[test]
fn a_guests_app_says_what_it_is_and_what_it_can_do() {
    let c = ClientInfo::from_hello(Some(&serde_json::json!({
        "kind": "ps5", "app": "play", "v": "13.0.0",
        "caps": {"hevc": true, "main10": false, "raw_pad": true, "timing": true, "later": 1},
        "unknown": {"deep": [1, 2, 3]},
    })));
    assert_eq!(c.kind.as_deref(), Some("ps5"));
    assert_eq!(c.app.as_deref(), Some("play"));
    assert_eq!(c.v.as_deref(), Some("13.0.0"));
    assert_eq!((c.hevc, c.main10), (Some(true), Some(false)));
    assert!(c.raw_pad && c.timing);
    // Nothing, or not an object: nothing said (a browser page sends no client).
    assert_eq!(ClientInfo::from_hello(None), ClientInfo::default());
    assert_eq!(
        ClientInfo::from_hello(Some(&serde_json::json!("ps5"))),
        ClientInfo::default()
    );
    // Words that are too long or carry other characters are as if not said; caps that are
    // not booleans too.
    let c = ClientInfo::from_hello(Some(&serde_json::json!({
        "kind": "x".repeat(25), "app": "<b>", "v": 13,
        "caps": {"hevc": "yes", "raw_pad": 1},
    })));
    assert_eq!(c, ClientInfo::default());
    // The whole hello still reads with a client of any shape.
    let h: HelloMsg = serde_json::from_str(r#"{"hello":{"code":"AB","client":[1,2]}}"#).unwrap();
    assert_eq!(h.hello.code.as_deref(), Some("AB"));
}

#[test]
fn a_guest_that_cannot_show_the_picture_is_warned_not_refused() {
    let c = |hevc: Option<bool>, main10: Option<bool>| ClientInfo {
        hevc,
        main10,
        ..ClientInfo::default()
    };
    assert_eq!(
        c(Some(true), Some(false)).codec_warning(Some("h265_hdr")),
        Some("main10")
    );
    assert_eq!(
        c(Some(false), None).codec_warning(Some("h265_hdr")),
        Some("hevc")
    );
    assert_eq!(
        c(Some(false), None).codec_warning(Some("h265")),
        Some("hevc")
    );
    assert_eq!(c(Some(true), Some(false)).codec_warning(Some("h265")), None);
    assert_eq!(
        c(Some(false), Some(false)).codec_warning(Some("h264")),
        None
    );
    // Not said: no warning (a browser page says nothing and decides itself).
    assert_eq!(c(None, None).codec_warning(Some("h265_hdr")), None);
    assert_eq!(c(Some(false), Some(false)).codec_warning(None), None);
}

/// PS5Upload Play's PS4 build says `kind: "ps4"` and no HEVC: it is warned for an HEVC
/// stream, and the warning follows the stream (gone once the host switched to H.264, kept as
/// it was while no stream runs).
#[test]
fn a_ps4_guest_is_warned_for_hevc_and_the_warning_follows_the_stream() {
    let c = ClientInfo::from_hello(Some(&serde_json::json!({
        "kind": "ps4", "app": "play", "v": "13.1.11", "caps": {"hevc": false}
    })));
    assert_eq!(c.kind.as_deref(), Some("ps4"));
    assert_eq!(c.codec_warning(Some("h265")), Some("hevc"));
    assert_eq!(c.codec_warning(Some("h264")), None);
    let now = Instant::now();
    let mut p = Party::new("10.77.0.60", 1, "Host".into(), Settings::default());
    let id = p.admit("Kai", 2, now).unwrap().id;
    let g = p.guest_mut(id).unwrap();
    g.client = c;
    g.codec_warning = Some("hevc");
    let g = p.guests.iter().find(|g| g.id == id).unwrap();
    assert_eq!(codec_warning_now(g, Some("h265")), Some("hevc"));
    assert_eq!(
        codec_warning_now(g, Some("h264")),
        None,
        "switched to H.264"
    );
    assert_eq!(
        codec_warning_now(g, None),
        Some("hevc"),
        "no stream: as told"
    );
}

#[test]
fn a_report_says_its_way_and_tier_and_a_change_is_seen_once() {
    let r = PageReport::from_page(&serde_json::json!({
        "frames": 10, "route": "tailscale", "tier": "good", "route_rtt_ms": 31,
        "route_jitter_ms": 4, "route_loss": 2, "route_switches": 1, "backups": 2,
        "backup_tier": "playable",
    }))
    .unwrap();
    assert_eq!(r.route, Some("tailscale"));
    assert_eq!(r.tier, Some(crate::join_route::Tier::Good));
    assert_eq!(r.backup_tier, Some(crate::join_route::Tier::Playable));
    let j = r.json(Instant::now());
    assert_eq!(j["route"], "tailscale");
    assert_eq!(j["tier"], "good");
    assert_eq!(j["route_switches"], 1);
    // Words it does not know are left out.
    let r =
        PageReport::from_page(&serde_json::json!({"frames": 1, "route": "moon", "tier": "great"}))
            .unwrap();
    assert_eq!((r.route, r.tier), (None, None));
    // The log hears of a way once: the first, then each change.
    let s = Stats::default();
    let t0 = Instant::now();
    let rep = |w: &str| serde_json::json!({"frames": 1, "route": w, "tier": "excellent"});
    assert_eq!(s.page_report(&rep("lan"), t0), Some((None, "lan")));
    assert_eq!(
        s.page_report(&rep("lan"), t0 + Duration::from_secs(2)),
        None
    );
    assert_eq!(
        s.page_report(&rep("tailscale"), t0 + Duration::from_secs(4)),
        Some((Some("lan"), "tailscale"))
    );
    assert_eq!(
        s.said_route(t0 + Duration::from_secs(5)),
        (Some("tailscale"), Some(crate::join_route::Tier::Excellent))
    );
    // A report older than 10 s says nothing about now.
    assert_eq!(s.said_route(t0 + Duration::from_secs(20)), (None, None));
}

#[test]
fn a_native_apps_report_names_its_own_decoder_and_sound() {
    let r = PageReport::from_page(&serde_json::json!({
        "frames": 10, "decoder": "native", "snd": "native",
    }))
    .unwrap();
    assert_eq!((r.decoder, r.sound), (Some("native"), Some("native")));
    let r = PageReport::from_page(&serde_json::json!({
        "frames": 10, "decoder": "ps5", "snd": "ps5",
    }))
    .unwrap();
    assert_eq!((r.decoder, r.sound), (Some("ps5"), Some("ps5")));
    let r = PageReport::from_page(&serde_json::json!({"frames": 1, "decoder": "other"})).unwrap();
    assert_eq!(r.decoder, None);
}

// ── short codes ──

#[test]
fn short_codes_are_unambiguous_and_typed_any_way() {
    for _ in 0..50 {
        let c = new_code().unwrap();
        assert_eq!(c.len(), CODE_LEN);
        assert!(c.bytes().all(|b| CODE_ALPHABET.contains(&b)), "{c}");
        assert!(!c.contains(['I', 'L', 'O', '0', '1']));
    }
    assert_eq!(normalize_code("k7m-2qx"), "K7M2QX");
    assert_eq!(normalize_code(" K7M 2QX "), "K7M2QX");
    assert_eq!(code_display("K7M2QX"), "K7M-2QX");
}

#[test]
fn wrong_codes_are_limited_per_address_but_not_this_computer() {
    let ip: IpAddr = "192.0.2.77".parse().unwrap();
    let t = Instant::now();
    for _ in 0..WRONG_CODES_PER_MIN {
        assert!(code_tries_left(ip, t));
        code_wrong(ip, t);
    }
    assert!(!code_tries_left(ip, t));
    assert!(code_tries_left("192.0.2.78".parse().unwrap(), t));
    assert!(code_tries_left(ip, t + Duration::from_secs(61)));
    let lo: IpAddr = "127.0.0.1".parse().unwrap();
    for _ in 0..20 {
        code_wrong(lo, t);
    }
    assert!(code_tries_left(lo, t));
}

#[test]
fn the_tv_notice_names_the_guest_and_where_to_answer() {
    let (title, body) = ask_notice_text("Sam", false);
    assert_eq!(title, "Sam wants to join Play Together");
    assert_eq!(body, "Answer in PS4Upload");
    assert_eq!(
        ask_notice_text("", false).0,
        "A friend wants to join Play Together"
    );
    // Someone who asks to watch: the TV says so.
    assert_eq!(
        ask_notice_text("Sam", true).0,
        "Sam wants to watch Play Together"
    );
    // A viewer's ask for a seat (the host may be in the game).
    let (title, body) = seat_notice_text("Vic");
    assert_eq!(title, "Vic is watching and asks for a seat");
    assert_eq!(body, "Answer in PS4Upload");
    assert_eq!(
        seat_notice_text("").0,
        "A friend is watching and asks for a seat"
    );
}

#[test]
fn tv_notices_are_one_per_ask_within_limits_per_console_and_address() {
    let mut l = NoticeLimit::default();
    let t = Instant::now();
    let ip = |n: u8| IpAddr::from([192, 0, 2, n]);
    // The same friend asking again soon: one notice.
    assert!(l.allow("c1", ip(1), t));
    assert!(!l.allow("c1", ip(1), t + Duration::from_secs(5)));
    // …but on another console, or after the gap, again.
    assert!(l.allow("c2", ip(1), t));
    assert!(l.allow("c1", ip(1), t + NOTICE_GAP_PER_ADDRESS));
    // Many friends at once: at most NOTICES_PER_MIN on one console a minute.
    let mut l = NoticeLimit::default();
    let shown = (10..30).filter(|n| l.allow("c1", ip(*n), t)).count();
    assert_eq!(shown, NOTICES_PER_MIN);
    assert!(l.allow("c1", ip(99), t + Duration::from_secs(61)));
}

#[test]
fn connects_are_limited_per_address() {
    // Its own table: `allow` prunes every address by the time it is given, so another test
    // asking at t + 61 s would empty a shared one under this test.
    let table = ConnectLimit::new();
    let ip: IpAddr = "192.0.2.90".parse().unwrap();
    let t = Instant::now();
    for _ in 0..CONNECTS_PER_MIN {
        assert!(connect_allowed_in(&table, ip, t));
    }
    assert!(!connect_allowed_in(&table, ip, t));
    assert!(connect_allowed_in(&table, ip, t + Duration::from_secs(61)));
}

#[test]
fn this_computer_may_connect_more_often_but_not_without_end() {
    // Its own table: `allow` prunes every address by the time it is given, so another test
    // asking at t + 61 s would empty a shared one under this test.
    let table = ConnectLimit::new();
    let ip: IpAddr = "127.0.0.2".parse().unwrap();
    let t = Instant::now();
    for _ in 0..LOOPBACK_CONNECTS_PER_MIN {
        assert!(connect_allowed_in(&table, ip, t));
    }
    assert!(!connect_allowed_in(&table, ip, t));
    assert!(connect_allowed_in(&table, ip, t + Duration::from_secs(61)));
    const { assert!(LOOPBACK_CONNECTS_PER_MIN > CONNECTS_PER_MIN) };
}

#[test]
fn a_flood_of_pad_frames_is_held_to_the_rate_and_the_latest_is_kept() {
    let t = Instant::now();
    let mut p = PadPacer::new(t);
    // a burst goes at once, the rest is folded into the latest
    let sent: Vec<u32> = (0..1000).filter_map(|i| p.offer(t, i)).collect();
    assert_eq!(sent.len(), PAD_BURST as usize);
    let due = p.due().unwrap();
    assert!(
        due > t && due <= t + Duration::from_millis(5),
        "{:?}",
        due - t
    );
    assert_eq!(p.take(t), None, "not before it is due");
    assert_eq!(p.take(due), Some(999), "the latest, never an older one");
    assert_eq!(p.due(), None);
    // a second of flooding at 10 000 a second passes about PAD_RATE of them
    let mut n = 0;
    for i in 1..=10_000u32 {
        let now = t + Duration::from_micros(100 * i as u64);
        if p.offer(now, i).is_some() {
            n += 1;
        }
        if p.due().is_some_and(|d| d <= now) && p.take(now).is_some() {
            n += 1;
        }
    }
    assert!((240..=260).contains(&n), "{n}");
    // a normal pad (120 a second) is never held
    let mut p = PadPacer::new(t);
    for i in 0..1200u32 {
        let now = t + Duration::from_micros(8333 * i as u64);
        assert_eq!(p.offer(now, i), Some(i));
    }
}

// ── the party ──

fn party() -> Party {
    Party::new("10.0.0.5", 1, "Desk".into(), Settings::default())
}

fn conn() -> (mpsc::Sender<Out>, mpsc::Receiver<Out>) {
    mpsc::channel(16)
}

/// A guest let in on the free player's place (on a PS4: the session's controller).
fn admit(p: &mut Party, name: &str, now: Instant) -> u64 {
    let player = p.next_player(&[], true).unwrap();
    p.admit(name, player, now).unwrap().id
}

/// The pad commands among `fx`.
fn links(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Link(link::Cmd::Close { slot, .. }) => Some(format!("close{slot}")),
            Effect::Link(link::Cmd::Neutral { slot, .. }) => Some(format!("neutral{slot}")),
            Effect::Link(_) => Some("other".into()),
            _ => None,
        })
        .collect()
}

fn byes(fx: Vec<Effect>) -> Vec<&'static str> {
    fx.into_iter()
        .filter_map(|e| match e {
            Effect::Say(_, Out::Bye(w)) => Some(w),
            _ => None,
        })
        .collect()
}

/// A room keeps one code while it is open (13.1.10): an invite that lapsed past its 30
/// minutes is made again with a new key and the same code (the card's `ck` stays); only New
/// link changes it.
#[test]
fn a_rooms_code_outlives_its_invites_and_changes_on_new_link() {
    let mut p = party();
    let t = Instant::now();
    assert_eq!(p.invite_code(), None);
    let first = p.invite(false, t).unwrap();
    assert_eq!(p.invite_code().as_deref(), Some(first.code.as_str()));
    let ck = ps4upload_hub::rooms::code_key(&first.code);
    // Past the invite's life: the link has lapsed, the room's code has not.
    let later = t + INVITE_TTL + Duration::from_secs(1);
    assert!(p.current_invite(later).is_none());
    assert_eq!(p.invite_code().as_deref(), Some(first.code.as_str()));
    let again = p.invite(false, later).unwrap();
    assert_ne!(again.key, first.key, "a new link");
    assert_eq!(again.code, first.code, "the same code");
    assert_eq!(
        ps4upload_hub::rooms::code_key(&p.invite_code().unwrap()),
        ck
    );
    // New link: a new code, and so a new fingerprint.
    let renewed = p.invite(true, later).unwrap();
    assert_ne!(renewed.code, first.code);
    assert_eq!(p.invite_code().as_deref(), Some(renewed.code.as_str()));
    assert_ne!(ps4upload_hub::rooms::code_key(&renewed.code), ck);
}

#[test]
fn invites_expire_and_renew_and_a_code_works_while_the_invite_does() {
    let mut p = party();
    let t = Instant::now();
    let i = p.invite(false, t).unwrap();
    assert_eq!(i.key.len(), 32);
    assert!(p.key_ok(&i.key, t));
    assert!(p.code_ok(&i.code, t));
    assert!(!p.key_ok("00", t));
    assert_eq!(
        p.invite(false, t).unwrap().key,
        i.key,
        "the same link again"
    );
    let j = p.invite(true, t).unwrap();
    assert_ne!(j.key, i.key);
    assert!(!p.key_ok(&i.key, t), "a new invite voids the old link");
    assert!(!p.code_ok(&i.code, t) || i.code == j.code);
    // Opened only for a friend's ask: it lapses.
    let later = t + INVITE_TTL;
    assert!(!p.key_ok(&j.key, later) && !p.code_ok(&j.code, later));
    p.for_ask = true;
    p.tick(later, Some(1));
    assert!(p.invite.is_none());
}

/// A link sent in a chat and opened hours later still works while its room is open: the same key
/// and code, until New link. It lapsed after 30 minutes unless the host had the room on screen.
#[test]
fn an_invite_works_for_as_long_as_its_room_is_open() {
    let mut p = party();
    let t = Instant::now();
    let i = p.invite(false, t).unwrap();
    let mut now = t;
    for _ in 0..40 {
        now += Duration::from_secs(10 * 60);
        p.tick(now, Some(1));
        assert!(p.key_ok(&i.key, now) && p.code_ok(&i.code, now));
    }
    let shown = p.current_invite(now).unwrap();
    assert_eq!((shown.key, shown.code), (i.key.clone(), i.code));
    let renewed = p.invite(true, now).unwrap();
    assert!(!p.key_ok(&i.key, now) && p.key_ok(&renewed.key, now));
    // The host stopped and did not come back: it is not kept alive.
    let end = now + INVITE_TTL + Duration::from_secs(1);
    p.tick(now + Duration::from_secs(1), None);
    p.tick(end, None);
    assert!(!p.key_ok(&renewed.key, end));
}

/// An invite alone keeps a session without the host's page for its first 30 minutes only, however
/// long the link itself works.
#[test]
fn an_invite_holds_the_session_only_for_a_while() {
    let console = "10.77.0.61";
    let past = Instant::now();
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    p.invite(false, past);
    with_parties(|m| m.insert(host_key(console), p));
    assert!(needs_session(console));
    with_party(&host_key(console), |p| {
        if let Some(i) = p.invite.as_mut() {
            i.holds_until = Instant::now();
        }
        p.tick(Instant::now(), Some(1));
        assert!(p.invite.is_some(), "the link still works");
    });
    assert!(!needs_session(console));
    test_close_party(console);
}

/// The kept settings file read field by field: one that doesn't parse is left at its
/// default, the others load.
#[test]
fn one_bad_kept_setting_keeps_the_others() {
    let dir = crate::room_env::temp_path(format!("join-kept-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(INVITES_FILE);
    std::fs::write(
        &path,
        r#"{"invites":"wifi","max_players":300,"upnp":"yes","video_track":false,"port":40000}"#,
    )
    .unwrap();
    let saved = read_invites(&path);
    assert_eq!(saved.anywhere, Some(false));
    assert_eq!(saved.max_players, None);
    assert_eq!(saved.upnp, None);
    assert_eq!(saved.video_track, Some(false));
    assert_eq!(saved.port, Some(40000));
    std::fs::write(&path, b"[1,2]").unwrap();
    assert_eq!(read_invites(&path), Saved::default());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_left_stick_counts_as_a_move_but_a_resting_or_drifting_one_does_not() {
    let st = |lx: u8, ly: u8| PadState {
        lx,
        ly,
        rx: 128,
        ry: 128,
        ..Default::default()
    };
    assert_eq!(stick_as_dpad(&st(128, 128)), 0);
    assert_eq!(stick_as_dpad(&st(150, 100)), 0, "drift is not a move");
    assert_eq!(stick_as_dpad(&st(255, 128)), vpad::button::RIGHT);
    assert_eq!(stick_as_dpad(&st(0, 128)), vpad::button::LEFT);
    assert_eq!(stick_as_dpad(&st(128, 0)), vpad::button::UP);
    assert_eq!(stick_as_dpad(&st(128, 255)), vpad::button::DOWN);
    let mut b = st(128, 128);
    b.buttons = vpad::button::CROSS;
    assert_eq!(stick_as_dpad(&b), vpad::button::CROSS);
}

/// An ordinary end (nobody picked the host's profile) says so, and the host playing again
/// clears it.
#[test]
fn an_ordinary_end_is_kept_as_ended_and_cleared_when_the_host_plays() {
    let console = "10.0.0.94";
    forget_end(console);
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let t = Instant::now();
    let _ = p.tick(t, None);
    let e = p.ended.clone().unwrap();
    assert!(!e.host_pick);
    assert_eq!(e.player, None);
    assert_eq!(end_json(&e, None, true, t)["reason"], "ended");
    let _ = p.tick(t + Duration::from_secs(3), Some(2));
    assert!(p.ended.is_none());
    // A pick of the host's profile seen on a pad lately is the reason too.
    p.picks.host_fix_at = Some(t + Duration::from_secs(4));
    let _ = p.tick(t + Duration::from_secs(10), None);
    assert!(p.ended.clone().unwrap().host_pick);
}

/// A knock says how it came; over the hub it is never "nearby" (a Private room's Nearby path
/// would open to anyone holding the lobby id), and an unknown word is Rooms there.
#[test]
fn a_knock_over_the_hub_is_never_nearby() {
    use crate::join_room::Via;
    assert_eq!(knock_way(Some("nearby"), false), Via::Nearby);
    assert_eq!(knock_way(None, false), Via::Nearby);
    assert_eq!(knock_way(Some("friends"), false), Via::Friends);
    assert_eq!(knock_way(Some("nearby"), true), Via::Rooms);
    assert_eq!(knock_way(None, true), Via::Rooms);
    assert_eq!(knock_way(Some("invite"), true), Via::Rooms);
    assert_eq!(knock_way(Some("rooms"), true), Via::Rooms);
    assert_eq!(knock_way(Some("friends"), true), Via::Friends);
}

/// "It's me" answers only an ask from the host's own device; "group" and plain answers go to
/// any ask.
#[test]
fn its_me_only_for_the_hosts_own_device() {
    let console = "10.0.0.92";
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let (tx1, mut rx1) = oneshot::channel();
    let (tx2, mut rx2) = oneshot::channel();
    p.pending.push(Ask {
        id: 901,
        name: "X".into(),
        client: ClientInfo::default(),
        answer: tx1,
        meta: Meta::default(),
    });
    p.pending.push(Ask {
        id: 902,
        name: "Me".into(),
        client: ClientInfo::default(),
        answer: tx2,
        meta: Meta {
            own: true,
            ..Meta::default()
        },
    });
    with_parties(|m| m.insert(host_key(console), p));
    assert_eq!(decide_on(console, 901, Decision::Me), Err("not_own"));
    assert_eq!(decide_on(console, 902, Decision::Me), Ok(()));
    assert_eq!(rx2.try_recv().unwrap(), Decision::Me);
    assert_eq!(decide_on(console, 901, Decision::AllowGroup), Ok(()));
    assert_eq!(rx1.try_recv().unwrap(), Decision::AllowGroup);
    assert_eq!(
        decision_from(&serde_json::json!("group")),
        Some(Decision::AllowGroup)
    );
    assert_eq!(
        decision_from(&serde_json::json!(false)),
        Some(Decision::Deny)
    );
    assert_eq!(decision_from(&serde_json::json!("maybe")), None);
    with_parties(|m| m.remove(&host_key(console)));
}

#[test]
fn a_guest_on_the_stream_controller_lets_go_when_quiet_or_gone() {
    let t = Instant::now();
    let mut p = seat_party();
    let id = p.admit("a", STREAM_SEAT, t).unwrap().id;
    let session = p.session;
    let seat_pads = |fx: &[Effect]| {
        fx.iter()
            .filter(|e| matches!(e, Effect::SeatPad(_, None)))
            .count()
    };
    p.guest_mut(id).unwrap().seat_input_at = Some(t);
    let (fx, _) = p.tick(t + Duration::from_millis(100), Some(session));
    assert_eq!(seat_pads(&fx), 0, "still fresh");
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::Seat(Some(g)) if *g == id)));
    let (fx, _) = p.tick(t + vpad::NEUTRAL_AFTER, Some(session));
    assert_eq!(seat_pads(&fx), 1, "quiet: nothing stays held");
    let (fx, _) = p.tick(t + vpad::NEUTRAL_AFTER * 2, Some(session));
    assert_eq!(seat_pads(&fx), 0, "and only once");
    let fx = p.leave(id, "left", t);
    assert_eq!(seat_pads(&fx), 1);
    assert!(fx.iter().any(|e| matches!(e, Effect::Seat(None))));
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::Link(_))),
        "no helper pad was ever made for it"
    );
}

/// A party whose host allows the stream's controller.
fn seat_party() -> Party {
    let mut p = party();
    p.settings.stream_seat = true;
    p
}

/// A guest on the stream's controller, playing (as `ask` leaves them), socket attached.
fn seated(p: &mut Party, t: Instant) -> (u64, mpsc::Receiver<Out>) {
    let id = p.admit("a", STREAM_SEAT, t).unwrap().id;
    p.guest_mut(id).unwrap().playing = true;
    let (tx, rx) = conn();
    p.attach(id, 1, tx);
    (id, rx)
}

fn moves(fx: &[Effect]) -> Vec<u64> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::MoveOff(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn seat_claims(fx: &[Effect]) -> Vec<bool> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Seat(on) => Some(on.is_some()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stream_seat_guest_has_ps_and_create_taken_when_the_block_is_on() {
    use ps4upload_rp::button as rp;
    let t = Instant::now();
    let mut p = seat_party();
    assert!(p.settings.block_system_buttons);
    let (id, _rx) = seated(&mut p, t);
    let (slot, strip) = p.strip_mask(id).unwrap();
    assert_eq!(
        (slot, strip),
        (STREAM_SEAT, vpad::button::SYSTEM),
        "no user to pick: blocked from the start"
    );
    let mut st = PadState {
        buttons: vpad::button::PS | vpad::button::CREATE | vpad::button::CROSS,
        ..PadState::NEUTRAL
    };
    st.buttons &= !strip;
    assert_eq!(
        controller_state(&st).buttons,
        rp::CROSS,
        "PS and Create never reach the stream's controller"
    );
    p.settings.block_system_buttons = false;
    assert_eq!(p.strip_mask(id), Some((STREAM_SEAT, 0)));
}

#[test]
fn the_stream_seat_goes_back_when_the_host_side_needs_it() {
    let t = Instant::now();
    let mut p = seat_party();
    let (id, _rx) = seated(&mut p, t);
    let s = p.session;
    let (fx, _) = p.tick_seat(t, Some(s), true);
    assert_eq!(seat_claims(&fx), vec![true], "free: they keep it");
    assert!(moves(&fx).is_empty());

    // The picture back on (or a phone playing): the host's controller plays again at once,
    // the guest moves to a pad of their own.
    let (fx, _) = p.tick_seat(t, Some(s), false);
    assert_eq!(moves(&fx), vec![id]);
    assert!(fx.iter().any(|e| matches!(e, Effect::SeatPad(_, None))));
    assert_eq!(
        seat_claims(&fx),
        vec![false, false],
        "let go, and not claimed again"
    );
    let g = p.guest_mut(id).unwrap();
    assert_eq!(g.seat_move, SeatMove::Running);
    assert!(!g.on_seat() && !g.playing);
    assert_eq!(
        p.strip_mask(id),
        None,
        "their input goes nowhere while moving"
    );
    assert_eq!(
        p.snapshot(t, serde_json::Value::Null)["guests"][0]["stream_seat"],
        false
    );
    // Once only.
    let (fx, _) = p.tick_seat(t, Some(s), false);
    assert!(moves(&fx).is_empty());
    assert_eq!(seat_claims(&fx), vec![false]);
}

/// A guest the host passed the controller to (#1076): on the stream's controller, from
/// `from` (0: watching).
fn passed(p: &mut Party, t: Instant, from: u8) -> (u64, mpsc::Receiver<Out>) {
    let (id, rx) = seated(p, t);
    let g = p.guest_mut(id).unwrap();
    g.passed_from = Some(from);
    g.meta.caps = vec!["viewers".into()];
    (id, rx)
}

#[test]
fn taking_a_passed_controller_back_returns_a_viewer_to_watching() {
    let t = Instant::now();
    let mut p = party();
    let (id, mut rx) = passed(&mut p, t, 0);
    let fx = p.give_back_seat("the host took it back");
    assert!(moves(&fx).is_empty(), "no pad made: they watch again");
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::SeatPad(g, None) if *g == id)));
    assert_eq!(seat_claims(&fx), vec![false]);
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::Role(g, true, _, None) if *g == id)));
    let told: Vec<serde_json::Value> = fx
        .into_iter()
        .filter_map(|e| match e {
            Effect::Say(_, Out::Text(v)) => Some(v),
            _ => None,
        })
        .collect();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["role"]["role"], "viewer");
    assert_eq!(told[0]["role"]["was"], STREAM_SEAT);
    let _ = rx.try_recv();
    let g = p.guest_mut(id).unwrap();
    assert!(g.viewer() && !g.on_seat());
    assert_eq!(g.passed_from, None);
    assert_eq!(p.strip_mask(id), None, "a viewer's input goes nowhere");
    let snap = p.snapshot(t, serde_json::Value::Null);
    assert_eq!(snap["viewers"][0]["id"], id);
    assert_eq!(snap["guests"].as_array().map(Vec::len), Some(0));
    // Nothing more on the next look.
    let (fx, _) = p.tick_seat(t, Some(p.session), false);
    assert!(moves(&fx).is_empty());
    assert_eq!(seat_claims(&fx), vec![false]);
}

#[test]
fn taking_a_passed_controller_back_gives_a_player_a_pad_of_their_own() {
    let t = Instant::now();
    let mut p = party();
    let (id, _rx) = passed(&mut p, t, 2);
    let fx = p.give_back_seat("the host took it back");
    assert_eq!(moves(&fx), vec![id]);
    let g = p.guest_mut(id).unwrap();
    assert_eq!(g.passed_from, None);
    assert_eq!(g.seat_move, SeatMove::Running);
}

#[test]
fn a_passed_controller_goes_back_with_a_new_session() {
    let t = Instant::now();
    let mut p = party();
    let (id, _rx) = passed(&mut p, t, 0);
    let (fx, _) = p.tick_seat(t, Some(p.session + 1), true);
    assert_eq!(byes(fx), vec!["host_stopped"]);
    let g = p.guest_mut(id).unwrap();
    assert!(
        !g.on_seat() && g.viewer(),
        "back to watching when they return"
    );
}

#[test]
fn who_may_be_passed_the_controller() {
    let t = Instant::now();
    let mut p = party();
    let a = p.admit("a", 2, t).unwrap().id;
    let b = p.admit("b", 3, t).unwrap().id;
    let pick = |p: &Party, id: u64| -> Option<&'static str> {
        let g = p.guests.iter().find(|g| g.id == id).unwrap();
        room_api::pass_refusal(p, g)
    };
    assert_eq!(pick(&p, a), None);
    // A viewer whose page knows nothing of roles could not be moved.
    p.guest_mut(b)
        .unwrap()
        .stats
        .watch
        .on
        .store(true, Ordering::Relaxed);
    assert_eq!(pick(&p, b), Some("old_client"));
    p.guest_mut(b).unwrap().meta.caps = vec!["viewers".into()];
    assert_eq!(pick(&p, b), None);
    // Someone from the public Rooms list never gets the host's own user.
    p.guest_mut(b).unwrap().meta.group_stranger = true;
    assert_eq!(pick(&p, b), Some("stranger"));
    // Someone has it already.
    let c = p.admit("c", STREAM_SEAT, t).unwrap().id;
    assert!(c != a);
    assert_eq!(pick(&p, a), Some("not_free"));
}

#[test]
fn the_stream_seat_goes_back_when_the_host_turns_it_off_or_restarts_play() {
    let t = Instant::now();
    let mut p = seat_party();
    let (id, _rx) = seated(&mut p, t);
    p.settings.stream_seat = false;
    let (fx, _) = p.tick_seat(t, Some(p.session), true);
    assert_eq!(moves(&fx), vec![id], "turned off: they move");

    // A new session (the host restarted Play): their socket goes, so the pad is made when
    // they come back (resume).
    let mut p = seat_party();
    let (id, _rx) = seated(&mut p, t);
    let (fx, _) = p.tick_seat(t, Some(p.session + 1), true);
    assert!(moves(&fx).is_empty());
    assert_eq!(byes(fx), vec!["host_stopped"]);
    let g = p.guest_mut(id).unwrap();
    assert_eq!(g.seat_move, SeatMove::Wanted);
    assert!(!g.on_seat());

    // A guest away when it is needed waits for their resume too.
    let mut p = seat_party();
    let (id, _rx) = seated(&mut p, t);
    p.detach(id, 1, t);
    let fx = p.give_back_seat("test");
    assert!(moves(&fx).is_empty());
    assert_eq!(p.guest_mut(id).unwrap().seat_move, SeatMove::Wanted);
    // Leaving then changes nothing on the stream's controller twice.
    let fx = p.leave(id, "left", t);
    assert!(seat_claims(&fx).is_empty());
}

#[test]
fn a_guest_let_go_off_the_stream_seat_is_told_why() {
    let t = Instant::now();
    let mut p = seat_party();
    let (id, _rx) = seated(&mut p, t);
    let (tx, _rx2) = conn();
    p.attach(id, 2, tx);
    assert_eq!(byes(p.leave(id, "seat_taken", t)), vec!["seat_taken"]);
}

#[test]
fn a_guest_state_maps_onto_the_stream_controller() {
    use ps4upload_rp::button as rp;
    let st = PadState {
        buttons: vpad::button::CROSS | vpad::button::CREATE | vpad::button::L2,
        lx: 0,
        ly: 128,
        rx: 255,
        ry: 128,
        l2: 200,
        r2: 0,
        touch: vec![Touch {
            id: 0,
            x: 1919,
            y: 1079,
        }],
        motion: None,
    };
    let c = controller_state(&st);
    assert_eq!(
        c.buttons,
        rp::CROSS | rp::SHARE,
        "L2 is the trigger's value here"
    );
    assert_eq!(c.l2, 200);
    assert_eq!((c.lx, c.ly, c.rx), (-32768, 0, 32767));
    assert_eq!(c.touch, Some([1919, 941]));
}

// ── coalescing ──

fn ps(buttons: u32, lx: u8) -> PadState {
    PadState {
        buttons,
        lx,
        ..PadState::NEUTRAL
    }
}

#[test]
fn latest_wins_for_sticks_but_a_quick_tap_is_never_lost() {
    let t = Instant::now();
    let mut io = SlotIo::default();
    // sticks: only the latest goes
    io.push(ps(0, 10));
    io.push(ps(0, 20));
    let (send, _) = io.plan(t);
    assert_eq!(send, Some(ps(0, 20)));
    io.commit(ps(0, 20), t);
    // a press and release between two sends: the press goes first...
    io.push(ps(0x20, 20));
    io.push(ps(0, 30));
    let (send, later) = io.plan(t);
    assert_eq!(
        send,
        Some(ps(0x20, 30)),
        "the down state, with the latest sticks"
    );
    assert!(later.is_some());
    io.commit(ps(0x20, 30), t);
    // ...and is held at least HOLD before the release
    let (send, later) = io.plan(t + Duration::from_millis(5));
    assert_eq!(send, None);
    assert_eq!(later, Some(t + HOLD));
    // sticks still go during the hold, with the button kept down
    io.push(ps(0, 40));
    let (send, _) = io.plan(t + Duration::from_millis(6));
    assert_eq!(send, Some(ps(0x20, 40)));
    io.commit(ps(0x20, 40), t + Duration::from_millis(6));
    let (send, _) = io.plan(t + HOLD);
    assert_eq!(send, Some(ps(0, 40)), "then the release");
    io.commit(ps(0, 40), t + HOLD);
    assert_eq!(io.plan(t + HOLD).0, None);
}

/// Asks waiting from one home connection (13.0.0 audit: a third PS5 or phone there was told
/// "already asking"): one per device, three from an address when each names its device, two
/// without device ids; another controller of a PS5 already in may ask from that same device.
#[test]
fn several_devices_of_one_home_may_ask_at_once() {
    let home: IpAddr = "203.0.113.7".parse().unwrap();
    let meta = |dev: Option<&str>, group: Option<u64>| Meta {
        who: crate::join_room::Who {
            tag_sha256: dev.map(str::to_string),
            addr: Some(home),
            cid: None,
        },
        group,
        ..Meta::default()
    };
    let ask = |m: Meta| Ask {
        id: next_id(),
        name: "Kid".into(),
        client: ClientInfo::default(),
        answer: oneshot::channel().0,
        meta: m,
    };
    let mut pending = Vec::new();
    for dev in ["ps5-a", "ps5-b", "phone-c"] {
        let m = meta(Some(dev), None);
        assert!(may_wait(&pending, &m, home), "{dev} may ask");
        pending.push(ask(m));
    }
    assert!(
        !may_wait(&pending, &meta(Some("ps5-a"), None), home),
        "one ask per device"
    );
    assert!(
        !may_wait(&pending, &meta(Some("tablet-d"), None), home),
        "a fourth from one address waits: a place stays for another home"
    );
    assert!(
        may_wait(&pending[..2], &meta(Some("ps5-a"), Some(7)), home),
        "another controller of a PS4 in asks from that device"
    );
    let elsewhere: IpAddr = "198.51.100.9".parse().unwrap();
    let mut other = meta(Some("ps5-e"), None);
    other.who.addr = Some(elsewhere);
    assert!(may_wait(&pending, &other, elsewhere));
    // Older pages (no device id): two from one address.
    let mut old = Vec::new();
    assert!(may_wait(&old, &meta(None, None), home));
    old.push(ask(meta(None, None)));
    assert!(may_wait(&old, &meta(None, None), home));
    old.push(ask(meta(None, None)));
    assert!(!may_wait(&old, &meta(None, None), home));
}

#[test]
fn a_release_and_press_again_between_sends_is_sent_released_first() {
    let t = Instant::now();
    let mut io = SlotIo::default();
    io.push(ps(0x40, 128));
    io.commit(ps(0x40, 128), t);
    io.push(ps(0, 128));
    io.push(ps(0x40, 128));
    let later = t + Duration::from_millis(100);
    assert_eq!(io.plan(later).0, Some(ps(0, 128)));
    io.commit(ps(0, 128), later);
    assert_eq!(io.plan(later).0, None, "held released");
    assert_eq!(io.plan(later + HOLD).0, Some(ps(0x40, 128)));
}

// ── the helper link ──

#[derive(Default)]
struct FakeHelper {
    log: Mutex<Vec<String>>,
    states: Mutex<Vec<StateItem>>,
    handle: AtomicI64,
    /// The slots it has a pad for (a close that reached it removes one).
    pads: Mutex<std::collections::HashSet<u8>>,
    /// The next open is a new pad (a restarted helper).
    restarted: AtomicBool,
    down: AtomicBool,
    old: AtomicBool,
    /// It has guest controllers (`vpad.status` answers): off, as every PS4 helper so far.
    vpads: AtomicBool,
    busy: Mutex<Vec<u8>>,
    /// states answer this slot as not open
    not_open: Mutex<Option<u8>>,
    /// the console refuses this slot's states (its insert fails with this errno)
    insert_fails: Mutex<Option<(u8, i32)>>,
    /// states refuse a whole batch holding this slot (an item it cannot read)
    unreadable: Mutex<Option<u8>>,
    /// opens are refused with this (the helper says no, for a pad it had)
    refuse_open: Mutex<Option<String>>,
    /// opens take this long (a slow helper)
    open_delay: Mutex<Duration>,
    out: Mutex<Output>,
    /// the next heartbeat says the watchdog let the pad go
    rested: AtomicBool,
    /// "Guests play as", as the helper checks it: who is signed in, who is in front, how many
    /// seated opens answer "starting" first, whether the console refuses the bind
    signed_in: Mutex<Vec<u32>>,
    foreground: Mutex<u32>,
    /// every user on the console (PROFILE_INFO), signed in or not
    bind_starting: std::sync::atomic::AtomicUsize,
    bind_fails: AtomicBool,
    /// every open's seat request, in order
    binds: Mutex<Vec<Option<Bind>>>,
    /// the notifications shown on the console: (title, body)
    toasts: Mutex<Vec<(String, String)>>,
}

impl FakeHelper {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn states(&self) -> Vec<StateItem> {
        self.states.lock().unwrap().clone()
    }
    fn up(&self) -> Result<(), anyhow::Error> {
        if self.down.load(Ordering::Relaxed) {
            anyhow::bail!("connection refused")
        }
        Ok(())
    }
}

impl Port for FakeHelper {
    fn open(
        &self,
        _h: &str,
        slot: u8,
        _t: &str,
        bind: Option<Bind>,
    ) -> anyhow::Result<Option<Opened>> {
        self.up()?;
        let delay = *self.open_delay.lock().unwrap();
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        self.log.lock().unwrap().push(format!("open{slot}"));
        self.binds.lock().unwrap().push(bind);
        if self.old.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // The helper's checks before a seated pad is made (vpad.c): refused, nothing made.
        if let Some(b) = bind {
            let refuse = |e: &str| {
                Ok(Some(Opened {
                    err: Some(e.into()),
                    ..Default::default()
                }))
            };
            let starting = self.bind_starting.load(Ordering::Relaxed);
            if starting > 0 {
                self.bind_starting.store(starting - 1, Ordering::Relaxed);
                return refuse(bind_err::STARTING);
            }
            // (No list: every user counts as signed in.)
            let signed = self.signed_in.lock().unwrap();
            if !signed.is_empty() && !signed.contains(&b.user) {
                return refuse(bind_err::SIGNED_OUT);
            }
            drop(signed);
            if b.user == *self.foreground.lock().unwrap() && !b.owner {
                return refuse(bind_err::OWNER);
            }
        }
        if self.busy.lock().unwrap().contains(&slot) {
            return Ok(Some(Opened {
                err: Some("vpad_busy".into()),
                ..Default::default()
            }));
        }
        if let Some(e) = self.refuse_open.lock().unwrap().clone() {
            return Ok(Some(Opened {
                err: Some(e),
                ..Default::default()
            }));
        }
        *self.not_open.lock().unwrap() = None;
        // the slot's first open, one after its close, or one after a restart makes a new pad
        let fresh =
            self.restarted.swap(false, Ordering::Relaxed) | self.pads.lock().unwrap().insert(slot);
        if fresh {
            self.handle.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Some(Opened {
            ok: true,
            slot,
            handle: self.handle.load(Ordering::Relaxed),
            resumed: Some(!fresh),
            bound: bind.map(|_| !self.bind_fails.load(Ordering::Relaxed)),
            ..Default::default()
        }))
    }
    fn toast(&self, _h: &str, title: &str, body: &str) -> anyhow::Result<()> {
        self.up()?;
        self.toasts
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string()));
        Ok(())
    }
    fn users(&self, _h: &str) -> anyhow::Result<Vec<ConsoleUser>> {
        self.up()?;
        let fg = *self.foreground.lock().unwrap();
        Ok(self
            .signed_in
            .lock()
            .unwrap()
            .iter()
            .map(|&id| ConsoleUser {
                id,
                name: format!("user{id}"),
                foreground: id == fg,
            })
            .collect())
    }
    fn companion(&self, _h: &str) -> anyhow::Result<Option<vpad::Companion>> {
        self.up()?;
        self.log.lock().unwrap().push("companion".into());
        Ok(Some(vpad::Companion {
            ok: true,
            companion: "running".into(),
            bind: true,
            err: None,
        }))
    }
    fn states(&self, _h: &str, items: &[StateItem]) -> anyhow::Result<Option<Ack>> {
        self.up()?;
        self.log
            .lock()
            .unwrap()
            .push(format!("states{}", items.len()));
        if let Some(u) = *self.unreadable.lock().unwrap() {
            if items
                .iter()
                .any(|it| it.slot == u && it.state.motion.is_some())
            {
                return Ok(Some(Ack {
                    ok: false,
                    err: Some("bad_request".into()),
                    ..Default::default()
                }));
            }
        }
        let bad = *self.not_open.lock().unwrap();
        let mut failed = Vec::new();
        for it in items {
            if Some(it.slot) == bad {
                failed.push(SlotFailure {
                    slot: it.slot,
                    err: "vpad_not_open".into(),
                    code: None,
                });
            } else if let Some((_, code)) = self
                .insert_fails
                .lock()
                .unwrap()
                .filter(|(s, _)| *s == it.slot)
            {
                failed.push(SlotFailure {
                    slot: it.slot,
                    err: vpad::ERR_FAILED.into(),
                    code: Some(code),
                });
            } else {
                self.states.lock().unwrap().push(it.clone());
            }
        }
        Ok(Some(Ack {
            ok: true,
            failed,
            ..Default::default()
        }))
    }
    fn hb(&self, _h: &str, slot: u8, _t: &str, live: bool) -> anyhow::Result<Option<Ack>> {
        self.up()?;
        self.log
            .lock()
            .unwrap()
            .push(format!("hb{slot}{}", if live { "live" } else { "" }));
        Ok(Some(Ack {
            ok: true,
            neutral: Some(self.rested.swap(false, Ordering::Relaxed)),
            ..Default::default()
        }))
    }
    fn close(&self, _h: &str, slot: u8, _t: &str) -> anyhow::Result<Option<Ack>> {
        self.up()?;
        self.log.lock().unwrap().push(format!("close{slot}"));
        self.pads.lock().unwrap().remove(&slot);
        Ok(Some(Ack {
            ok: true,
            ..Default::default()
        }))
    }
    fn output(&self, _h: &str, _slot: u8) -> anyhow::Result<Option<Output>> {
        self.up()?;
        Ok(Some(*self.out.lock().unwrap()))
    }
    fn status(&self, _h: &str) -> anyhow::Result<Option<serde_json::Value>> {
        self.up()?;
        if self.old.load(Ordering::Relaxed) || !self.vpads.load(Ordering::Relaxed) {
            return Ok(None);
        }
        Ok(Some(serde_json::json!({"slots": []})))
    }
}

type Events = Arc<Mutex<Vec<Event>>>;

fn reopens(ev: &Events) -> usize {
    ev.lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Reopened { .. }))
        .count()
}

fn link_with(f: &Arc<FakeHelper>) -> (LinkState, Events) {
    let ev: Events = Arc::default();
    let e2 = ev.clone();
    let st = LinkState::new(
        "c",
        f.clone(),
        Arc::new(move |e| e2.lock().unwrap().push(e)),
    );
    (st, ev)
}

fn open_slot_t(
    st: &mut LinkState,
    slot: u8,
    token: &str,
    t: Instant,
) -> oneshot::Receiver<OpenResult> {
    open_bound_t(st, slot, token, None, t)
}

/// An open seated in `bind`'s user (the host's choice for that player).
fn open_bound_t(
    st: &mut LinkState,
    slot: u8,
    token: &str,
    bind: Option<Bind>,
    t: Instant,
) -> oneshot::Receiver<OpenResult> {
    let (tx, rx) = oneshot::channel();
    st.on_cmd(
        Cmd::Open {
            slot,
            token: token.into(),
            bind,
            reply: tx,
        },
        t,
    );
    st.tick(t);
    rx
}

/// A guest let go (kicked) with a state still on its way, and Player 2 the next guest's by
/// the time it arrives: that state, the let-go after it and a second close are the old
/// guest's, not the new one's (they went by the slot alone).
#[test]
fn a_guests_late_commands_never_reach_the_next_guest_on_their_slot() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::Ok
    );
    let state = |token: &str, b: u32| Cmd::State {
        slot: 2,
        token: token.into(),
        state: st_(b),
    };
    st.on_cmd(state("a", 0x20), t);
    st.tick(t);
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    assert_eq!(
        open_slot_t(&mut st, 2, "b", t).try_recv().unwrap(),
        OpenResult::Ok
    );
    let sent = f.states().len();
    st.on_cmd(state("a", 0x40), t);
    st.on_cmd(
        Cmd::Neutral {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    let t = t + Duration::from_millis(50);
    st.tick(t);
    assert_eq!(f.states().len(), sent, "nothing of a's reaches b's pad");
    assert_eq!(
        f.log().iter().filter(|l| *l == "close2").count(),
        1,
        "b's pad stays: {:?}",
        f.log()
    );
    st.on_cmd(state("b", 0x80), t);
    st.tick(t);
    let last = f.states().last().cloned().unwrap();
    assert_eq!((last.token.as_str(), last.state.buttons), ("b", 0x80));
}

/// The helper unreachable when a pad's close was sent: the close is lost, and the next open
/// with the same token finds the pad still there. Kept (the console has it signed in as it
/// was), not a new pad; after a close that reached it, a new one.
#[test]
fn a_pad_whose_close_was_lost_opens_as_kept_not_new() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::Ok
    );
    f.down.store(true, Ordering::Relaxed);
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    st.tick(t);
    f.down.store(false, Ordering::Relaxed);
    let t = t + Duration::from_secs(1);
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::Kept
    );
    assert_eq!(reopens(&ev), 0);
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    st.tick(t);
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::Ok
    );
}

#[test]
fn a_pad_opens_states_go_in_one_call_and_heartbeats_say_whether_the_guest_is_there() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::Ok
    );
    assert_eq!(
        open_slot_t(&mut st, 3, "b", t).try_recv().unwrap(),
        OpenResult::Ok
    );
    // two guests' states in one call, each with its own seq from 1 after the open
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t,
    );
    st.on_cmd(
        Cmd::State {
            slot: 3,
            token: "b".into(),
            state: st_(0x40),
        },
        t,
    );
    st.tick(t);
    let s = f.states();
    assert!(f.log().contains(&"states2".to_string()));
    assert_eq!((s[0].slot, s[0].seq, s[0].state.buttons), (2, 1, 0x20));
    assert_eq!((s[1].slot, s[1].seq), (3, 1));
    // nothing new: a live heartbeat after 200 ms keeps a held button held
    let t2 = t + vpad::HEARTBEAT;
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t2,
    );
    st.on_cmd(
        Cmd::Neutral {
            slot: 3,
            token: "b".into(),
        },
        t2,
    );
    st.tick(t2);
    let log = f.log();
    assert!(log.contains(&"hb2live".to_string()), "{log:?}");
    // the guest of 3 left: neutral, then plain heartbeats keep the pad (and their user)
    assert_eq!(f.states().last().unwrap().state, PadState::NEUTRAL);
    let t3 = t2 + vpad::HEARTBEAT;
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t3,
    );
    st.tick(t3);
    assert!(f.log().contains(&"hb3".to_string()), "{:?}", f.log());
}

fn st_(buttons: u32) -> PadState {
    PadState {
        buttons,
        ..PadState::NEUTRAL
    }
}

#[test]
fn a_held_stick_goes_again_after_the_helper_let_the_pad_go() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    let held = ps(0, 255);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: held.clone(),
        },
        t,
    );
    st.tick(t);
    let sent = |f: &FakeHelper| f.states().iter().filter(|i| i.state == held).count();
    assert_eq!(sent(&f), 1);
    // the link was held up past 400 ms: the helper rested the pad and says so
    f.rested.store(true, Ordering::Relaxed);
    let t2 = t + vpad::HEARTBEAT;
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: held.clone(),
        },
        t2,
    );
    st.tick(t2);
    assert_eq!(sent(&f), 1, "nothing new yet: a heartbeat");
    let t3 = t2 + Duration::from_millis(20);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: held.clone(),
        },
        t3,
    );
    st.tick(t3);
    assert_eq!(sent(&f), 2, "the unchanged stick goes again");
}

#[test]
fn a_quiet_guest_is_let_go_after_400_ms() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: ps(0, 255),
        },
        t,
    );
    st.tick(t);
    st.tick(t + vpad::NEUTRAL_AFTER);
    assert_eq!(f.states().last().unwrap().state, PadState::NEUTRAL);
    assert!(st.wait(t + vpad::NEUTRAL_AFTER) <= vpad::HEARTBEAT);
}

#[test]
fn a_tap_between_two_sends_reaches_the_helper_as_a_press_then_a_release() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    st.tick(t);
    let n = f.states().len();
    // down and up while a call was in flight: both arrive in one batch
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t,
    );
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0),
        },
        t,
    );
    st.tick(t);
    assert!(st.wait(t) <= HOLD);
    st.tick(t + HOLD);
    let got: Vec<u32> = f.states()[n..].iter().map(|s| s.state.buttons).collect();
    assert_eq!(got, vec![0x20, 0]);
    let seqs: Vec<u32> = f.states()[n..].iter().map(|s| s.seq).collect();
    assert!(seqs[1] > seqs[0]);
}

#[test]
fn a_restarted_helper_gets_the_pad_again_and_the_guest_is_asked_who_they_are() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t,
    );
    st.tick(t);
    // the helper restarted: it does not know slot 2
    *f.not_open.lock().unwrap() = Some(2);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x40),
        },
        t,
    );
    st.tick(t);
    *f.not_open.lock().unwrap() = None;
    f.restarted.store(true, Ordering::Relaxed);
    let t2 = t + Duration::from_secs(5);
    st.tick(t2);
    assert_eq!(reopens(&ev), 1);
    // the new pad gets the latest state, its seq from 1 again
    let last = f.states().last().unwrap().clone();
    assert_eq!((last.state.buttons, last.seq), (0x40, 1));
}

/// A console that will not take a pad's states (reported on 4.03: nothing a friend presses
/// moves "Who's using this controller?"): the pad is not opened again for each refusal (that
/// only resumed the same pad, with nothing said), the refusals are counted with the errno and
/// told, and a state the console takes again counts as taken.
#[test]
fn a_state_the_console_refuses_is_counted_not_reopened() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    let opens = |f: &FakeHelper| f.log().iter().filter(|l| l.starts_with("open")).count();
    let before = opens(&f);
    *f.insert_fails.lock().unwrap() = Some((2, -22));
    for (i, b) in [0x10u32, 0, 0x4000].into_iter().enumerate() {
        let at = t + Duration::from_millis(100 * i as u64);
        st.on_cmd(
            Cmd::State {
                slot: 2,
                token: "a".into(),
                state: st_(b),
            },
            at,
        );
        st.tick(at);
    }
    let at = t + Duration::from_secs(1);
    st.tick(at);
    assert_eq!(opens(&f), before, "no reopen for a refused state");
    assert_eq!(reopens(&ev), 0);
    let io: Vec<(u64, u64, Option<i32>)> = ev
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            Event::Io {
                taken,
                refused,
                err,
                ..
            } => Some((*taken, *refused, *err)),
            _ => None,
        })
        .collect();
    // the first refusal is told at once, then no more than every IO_TELL_EVERY
    assert_eq!(io, vec![(0, 1, Some(-22))]);
    // the console takes them again: the next state counts, told once the gap has passed
    *f.insert_fails.lock().unwrap() = None;
    let later = t + link::IO_TELL_EVERY + Duration::from_secs(1);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        later,
    );
    st.tick(later);
    assert_eq!(f.states().last().unwrap().state.buttons, 0x20);
    let last = match ev.lock().unwrap().last() {
        Some(Event::Io {
            taken,
            refused,
            err,
            ..
        }) => Some((*taken, *refused, *err)),
        _ => None,
    };
    assert!(
        matches!(last, Some((1, refused, Some(-22))) if refused >= 2),
        "{last:?}"
    );
}

// ── "Guests play as" (the host's chosen profile per player) ──

fn seat_helper(signed_in: &[u32], foreground: u32) -> Arc<FakeHelper> {
    let f = Arc::new(FakeHelper::default());
    *f.signed_in.lock().unwrap() = signed_in.to_vec();
    *f.foreground.lock().unwrap() = foreground;
    f
}

fn bind(user: u32, owner: bool) -> Option<Bind> {
    Some(Bind { user, owner })
}

#[test]
fn a_chosen_profile_seats_the_pad_and_the_owners_only_when_the_host_confirmed_it() {
    let f = seat_helper(&[0x2000, 0x1000], 0x1000);
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    // a profile chosen for Player 2: seated, no question on the TV
    assert_eq!(
        open_bound_t(&mut st, 2, "a", bind(0x2000, false), t)
            .try_recv()
            .unwrap(),
        OpenResult::Seated(0x2000)
    );
    // the user in front (the host's own) without the host's confirmation: the helper refuses
    // it, and the pad is made without any profile (the console asks), never as the owner
    let mut rx = open_bound_t(&mut st, 3, "b", bind(0x1000, false), t);
    assert!(
        rx.try_recv().is_err(),
        "not answered before the pad is made"
    );
    st.tick(t);
    assert_eq!(
        rx.try_recv().unwrap(),
        OpenResult::Unseated(unseated::OWNER)
    );
    // confirmed by the host: seated
    assert_eq!(
        open_bound_t(&mut st, 4, "c", bind(0x1000, true), t)
            .try_recv()
            .unwrap(),
        OpenResult::Seated(0x1000)
    );
    // the same owner with the same choice gets what its pad has: nothing asked again
    assert_eq!(
        open_bound_t(&mut st, 2, "a", bind(0x2000, false), t)
            .try_recv()
            .unwrap(),
        OpenResult::Seated(0x2000),
        "the same owner again gets what its pad has"
    );
    let asked = f.binds.lock().unwrap().clone();
    assert_eq!(
        asked,
        vec![
            bind(0x2000, false),
            bind(0x1000, false),
            None, // the refused seat: the pad made without one
            bind(0x1000, true),
        ]
    );
}

/// A guest coming back after the host chose another profile for their player: the same owner
/// asks with the new choice, and its pad goes and is made again in that profile (the helper
/// keeps a pad in the profile it was made for).
#[test]
fn a_resume_with_another_choice_seats_the_pad_again() {
    let f = seat_helper(&[0x2000, 0x3000, 0x1000], 0x1000);
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    assert_eq!(
        open_bound_t(&mut st, 2, "a", bind(0x2000, false), t)
            .try_recv()
            .unwrap(),
        OpenResult::Seated(0x2000)
    );
    let mut rx = open_bound_t(&mut st, 2, "a", bind(0x3000, false), t);
    st.tick(t);
    assert_eq!(rx.try_recv().unwrap(), OpenResult::Seated(0x3000));
    let log = f.log();
    assert_eq!(log, vec!["open2", "close2", "open2"], "{log:?}");
    // the choice taken away: made again without one (the TV asks)
    let mut rx = open_bound_t(&mut st, 2, "a", None, t);
    st.tick(t);
    assert_eq!(rx.try_recv().unwrap(), OpenResult::Ok);
    assert_eq!(
        f.binds.lock().unwrap().clone(),
        vec![bind(0x2000, false), bind(0x3000, false), None]
    );
}

#[test]
fn a_seat_that_cannot_be_given_leaves_the_pad_to_the_tv() {
    let t = Instant::now();
    // not signed in
    let f = seat_helper(&[0x2000], 0x1000);
    let (mut st, _ev) = link_with(&f);
    let mut rx = open_bound_t(&mut st, 2, "a", bind(0x3000, false), t);
    st.tick(t);
    assert_eq!(
        rx.try_recv().unwrap(),
        OpenResult::Unseated(unseated::SIGNED_OUT)
    );
    // the console refuses the bind: the pad stays, the TV asks
    let f = seat_helper(&[0x2000], 0x1000);
    f.bind_fails.store(true, Ordering::Relaxed);
    let (mut st, _ev) = link_with(&f);
    assert_eq!(
        open_bound_t(&mut st, 2, "a", bind(0x2000, false), t)
            .try_recv()
            .unwrap(),
        OpenResult::Unseated(unseated::FAILED)
    );
    // an older helper ignores the request: made, not seated
    let f = Arc::new(OldBindHelper(seat_helper(&[0x2000], 0x1000)));
    let ev: Events = Arc::default();
    let e2 = ev.clone();
    let mut st = LinkState::new("c", f, Arc::new(move |e| e2.lock().unwrap().push(e)));
    assert_eq!(
        open_bound_t(&mut st, 2, "a", bind(0x2000, false), t)
            .try_recv()
            .unwrap(),
        OpenResult::Unseated(unseated::OLD_HELPER)
    );
}

/// A helper from before "Guests play as": `bind_user` is not read, `bound` never answered.
struct OldBindHelper(Arc<FakeHelper>);
impl Port for OldBindHelper {
    fn open(
        &self,
        h: &str,
        slot: u8,
        t: &str,
        _bind: Option<Bind>,
    ) -> anyhow::Result<Option<Opened>> {
        self.0.open(h, slot, t, None)
    }
    fn states(&self, h: &str, items: &[StateItem]) -> anyhow::Result<Option<Ack>> {
        Port::states(&*self.0, h, items)
    }
    fn hb(&self, h: &str, slot: u8, t: &str, live: bool) -> anyhow::Result<Option<Ack>> {
        self.0.hb(h, slot, t, live)
    }
    fn close(&self, h: &str, slot: u8, t: &str) -> anyhow::Result<Option<Ack>> {
        self.0.close(h, slot, t)
    }
    fn output(&self, h: &str, slot: u8) -> anyhow::Result<Option<Output>> {
        self.0.output(h, slot)
    }
    fn status(&self, h: &str) -> anyhow::Result<Option<serde_json::Value>> {
        self.0.status(h)
    }
}

#[test]
fn a_starting_companion_is_asked_again_for_a_while_then_the_tv_asks() {
    let t = Instant::now();
    let f = seat_helper(&[0x2000], 0x1000);
    f.bind_starting.store(2, Ordering::Relaxed);
    let (mut st, _ev) = link_with(&f);
    let mut rx = open_bound_t(&mut st, 2, "a", bind(0x2000, false), t);
    // not asked again before its time
    st.tick(t + Duration::from_millis(100));
    assert_eq!(f.binds.lock().unwrap().len(), 1);
    assert!(st.wait(t) > Duration::ZERO, "no busy loop while it starts");
    st.tick(t + Duration::from_millis(250));
    st.tick(t + Duration::from_millis(500));
    assert_eq!(rx.try_recv().unwrap(), OpenResult::Seated(0x2000));
    // one that never comes up: after BIND_WAIT, the pad is made without it
    let f = seat_helper(&[0x2000], 0x1000);
    f.bind_starting.store(1000, Ordering::Relaxed);
    let (mut st, _ev) = link_with(&f);
    let mut rx = open_bound_t(&mut st, 2, "a", bind(0x2000, false), t);
    let mut now = t;
    while now < t + link::BIND_WAIT + Duration::from_millis(600) {
        now += Duration::from_millis(250);
        st.tick(now);
    }
    assert_eq!(
        rx.try_recv().unwrap(),
        OpenResult::Unseated(unseated::STARTING)
    );
    assert_eq!(f.binds.lock().unwrap().last().unwrap(), &None);
}

#[test]
fn a_restarted_helper_seats_the_pad_again() {
    let f = seat_helper(&[0x2000], 0x1000);
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_bound_t(&mut st, 2, "a", bind(0x2000, false), t);
    // the helper restarted: it does not know slot 2
    *f.not_open.lock().unwrap() = Some(2);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x40),
        },
        t,
    );
    st.tick(t);
    *f.not_open.lock().unwrap() = None;
    f.restarted.store(true, Ordering::Relaxed);
    st.tick(t + Duration::from_secs(5));
    let e = ev.lock().unwrap();
    assert!(
        e.contains(&Event::Reopened {
            slot: 2,
            seat: OpenResult::Seated(0x2000)
        }),
        "{e:?}"
    );
    assert_eq!(
        f.binds.lock().unwrap().last().unwrap(),
        &bind(0x2000, false)
    );
}

#[test]
fn an_unreachable_helper_is_tried_again_with_backoff_and_the_pads_reopened() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    f.down.store(true, Ordering::Relaxed);
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x20),
        },
        t,
    );
    st.tick(t);
    let calls = st.calls;
    st.tick(t + Duration::from_millis(100));
    assert_eq!(st.calls, calls, "waits before trying again");
    f.down.store(false, Ordering::Relaxed);
    st.tick(t + Duration::from_millis(300));
    let log = f.log();
    assert_eq!(log.iter().filter(|l| *l == "open2").count(), 2, "{log:?}");
    assert_eq!(
        f.states().last().unwrap().state.buttons,
        0x20,
        "nothing lost"
    );
    assert!(reopens(&ev) == 0, "the same pad: no new user prompt");
}

/// Only a pad that was playing: refused for good at the first open, a guest is told at once.
#[test]
fn a_pad_the_helper_keeps_refusing_ends_in_lost_not_a_loop() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    let lost = |ev: &Events| {
        ev.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::Lost { slot: 2 }))
    };
    // The helper restarted, and now refuses (nobody signed in).
    *f.not_open.lock().unwrap() = Some(2);
    *f.refuse_open.lock().unwrap() = Some("vpad_no_user".into());
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x40),
        },
        t,
    );
    st.tick(t);
    let mut now = t;
    while now < t + link::REOPEN_GIVE_UP - Duration::from_secs(1) {
        now += Duration::from_millis(500);
        st.tick(now);
    }
    assert!(!lost(&ev), "still trying: it may come back");
    // It comes back in time: nothing lost, and the clock starts over.
    *f.refuse_open.lock().unwrap() = None;
    now += Duration::from_secs(5);
    st.tick(now);
    assert!(!lost(&ev));
    // Refused again, and this time it stays that way.
    *f.not_open.lock().unwrap() = Some(2);
    *f.refuse_open.lock().unwrap() = Some("vpad_failed".into());
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: st_(0x80),
        },
        now,
    );
    st.tick(now);
    let t2 = now;
    while now < t2 + link::REOPEN_GIVE_UP + Duration::from_secs(10) {
        now += Duration::from_millis(500);
        st.tick(now);
    }
    assert!(lost(&ev), "the guest is told");
    assert!(st.idle());
}

/// An open that arrives as an idle link is ending keeps the link alive; without one it goes.
#[test]
fn an_open_at_idle_shutdown_keeps_the_link() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    let key = "192.0.2.201-idle";
    let (tx, rx) = std::sync::mpsc::channel();
    link::test_put_link(key, 77, tx.clone());
    let (reply, _r) = oneshot::channel();
    tx.send(Cmd::Open {
        slot: 2,
        token: "a".into(),
        bind: None,
        reply,
    })
    .unwrap();
    assert!(!link::try_end(&mut st, &rx, key, 77, t), "a pad to serve");
    assert!(link::test_has_link(key), "still reachable for its Close");
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    st.tick(t);
    assert!(st.idle());
    assert!(link::try_end(&mut st, &rx, key, 77, t));
    assert!(!link::test_has_link(key));
}

#[test]
fn a_guest_without_a_name_is_named_by_the_host_app() {
    assert_eq!(clean_name(None), "");
    assert_eq!(clean_name(Some(" \u{7} ")), "");
    assert_eq!(clean_name(Some(" Ann ")), "Ann");
}

#[test]
fn a_busy_slot_and_an_older_helper_are_said() {
    let f = Arc::new(FakeHelper::default());
    f.busy.lock().unwrap().push(3);
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    assert_eq!(
        open_slot_t(&mut st, 3, "a", t).try_recv().unwrap(),
        OpenResult::Busy
    );
    assert!(st.idle());
    f.old.store(true, Ordering::Relaxed);
    assert_eq!(
        open_slot_t(&mut st, 2, "a", t).try_recv().unwrap(),
        OpenResult::OldHelper
    );
    f.old.store(false, Ordering::Relaxed);
    f.down.store(true, Ordering::Relaxed);
    assert!(matches!(
        open_slot_t(&mut st, 2, "a", t + Duration::from_secs(10))
            .try_recv()
            .unwrap(),
        OpenResult::Failed(_)
    ));
}

#[test]
fn rumble_and_light_are_told_only_when_they_change() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    st.tick(t + Duration::from_millis(300));
    *f.out.lock().unwrap() = Output {
        motors: [200, 10],
        color: [0, 0, 255],
    };
    st.tick(t + Duration::from_millis(600));
    st.tick(t + Duration::from_millis(900));
    let e = ev.lock().unwrap();
    assert_eq!(e.len(), 2, "{e:?}");
    assert_eq!(
        e[1],
        Event::Output {
            slot: 2,
            out: Output {
                motors: [200, 10],
                color: [0, 0, 255]
            }
        }
    );
}

#[test]
fn one_unreadable_state_does_not_stop_the_others_or_the_heartbeats() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    open_slot_t(&mut st, 3, "b", t);
    open_slot_t(&mut st, 4, "c", t);
    // Player 2's state is one the helper refuses the whole batch for
    *f.unreadable.lock().unwrap() = Some(2);
    let mut odd = st_(0x20);
    odd.motion = Some(vpad::Motion {
        gyro: [1.0, 0.0, 0.0],
        accel: [0.0, 1.0, 0.0],
    });
    st.on_cmd(
        Cmd::State {
            slot: 2,
            token: "a".into(),
            state: odd,
        },
        t,
    );
    st.on_cmd(
        Cmd::State {
            slot: 3,
            token: "b".into(),
            state: st_(0x40),
        },
        t,
    );
    st.on_cmd(
        Cmd::State {
            slot: 4,
            token: "c".into(),
            state: st_(0x80),
        },
        t,
    );
    st.tick(t);
    // no backoff, nothing reopened: the others' states went, Player 2's press without motion
    assert!(st.wait(t) < Duration::from_millis(250));
    let got: Vec<(u8, u32, bool)> = f
        .states()
        .iter()
        .map(|s| (s.slot, s.state.buttons, s.state.motion.is_some()))
        .collect();
    assert!(got.contains(&(3, 0x40, false)), "{got:?}");
    assert!(got.contains(&(4, 0x80, false)), "{got:?}");
    assert!(got.contains(&(2, 0x20, false)), "{got:?}");
    let log = f.log();
    assert_eq!(
        log.iter().filter(|l| l.starts_with("open")).count(),
        3,
        "{log:?}"
    );
    assert_eq!(reopens(&ev), 0);
    // the odd guest keeps sending it: still no backoff, the heartbeats go on
    for i in 1..=4u32 {
        let ti = t + vpad::HEARTBEAT * i;
        let mut odd = st_(if i % 2 == 0 { 0x20 } else { 0 });
        odd.motion = Some(vpad::Motion {
            gyro: [2.0, 0.0, 0.0],
            accel: [0.0, 1.0, 0.0],
        });
        st.on_cmd(
            Cmd::State {
                slot: 2,
                token: "a".into(),
                state: odd,
            },
            ti,
        );
        st.tick(ti);
    }
    let log = f.log();
    assert!(log.iter().any(|l| l == "hb3live"), "{log:?}");
    assert!(log.iter().any(|l| l == "hb4live"), "{log:?}");
    assert_eq!(
        log.iter().filter(|l| l.starts_with("open")).count(),
        3,
        "{log:?}"
    );
}

#[test]
fn a_pad_made_after_its_guest_stopped_waiting_is_removed() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    let (tx, rx) = oneshot::channel();
    st.on_cmd(
        Cmd::Open {
            slot: 2,
            token: "a".into(),
            bind: None,
            reply: tx,
        },
        t,
    );
    drop(rx); // open_slot gave up
    st.tick(t);
    st.tick(t);
    assert_eq!(f.log(), vec!["open2", "close2"]);
    assert!(st.idle());
    st.tick(t + vpad::HEARTBEAT * 3);
    assert!(
        !f.log().iter().any(|l| l.starts_with("hb")),
        "{:?}",
        f.log()
    );
    // an abandon only removes the pad its token owns
    open_slot_t(&mut st, 3, "b", t);
    st.on_cmd(
        Cmd::Close {
            slot: 3,
            token: "someone-else".into(),
        },
        t,
    );
    st.tick(t);
    assert!(!st.idle());
    st.on_cmd(
        Cmd::Close {
            slot: 3,
            token: "b".into(),
        },
        t,
    );
    st.tick(t);
    assert!(st.idle() && f.log().contains(&"close3".to_string()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_open_is_given_up_and_its_pad_never_lives_on() {
    let console = "10.77.0.9";
    let f = Arc::new(FakeHelper::default());
    *f.open_delay.lock().unwrap() = OPEN_WAIT + Duration::from_millis(700);
    set_helper(console, f.clone());
    let r = open_slot(console, 2, "0123456789abcdef0123456789abcdef", None).await;
    assert_eq!(r, OpenResult::Failed("timeout".into()));
    until("the late pad to be removed", || {
        f.log().contains(&"close2".to_string())
    })
    .await;
    tokio::time::sleep(vpad::HEARTBEAT * 3).await;
    let log = f.log();
    assert!(!log.iter().any(|l| l.starts_with("hb")), "{log:?}");
    assert_eq!(log, vec!["open2", "close2"]);
}

#[test]
fn closing_removes_the_pad() {
    let f = Arc::new(FakeHelper::default());
    let (mut st, _ev) = link_with(&f);
    let t = Instant::now();
    open_slot_t(&mut st, 2, "a", t);
    st.on_cmd(
        Cmd::Close {
            slot: 2,
            token: "a".into(),
        },
        t,
    );
    st.tick(t);
    assert!(f.log().contains(&"close2".to_string()));
    assert!(st.idle());
}

// ── end to end: a fake helper, real guest sockets ──

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message as TMsg;

type Guest_ =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The tests that open Play Together take turns: parties are engine-wide, and a "Playing
/// nearby" join only goes through while exactly one is open.
static PARTY_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn set_live(console: &str, session: u64) {
    FAKE_LIVE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(host_key(console), session);
}

fn set_helper(console: &str, f: Arc<FakeHelper>) {
    link::TEST_PORTS
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(host_key(console), f);
}

fn local() -> (ConnectInfo<std::net::SocketAddr>, HeaderMap) {
    let mut h = HeaderMap::new();
    h.insert("host", "127.0.0.1:19113".parse().unwrap());
    (ConnectInfo("127.0.0.1:5555".parse().unwrap()), h)
}

async fn body(r: Response) -> serde_json::Value {
    let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&b).unwrap()
}

async fn host_state(console: &str) -> serde_json::Value {
    let (ci, h) = local();
    body(
        get_state(
            ci,
            h,
            Query(AddrQuery {
                addr: console.into(),
            }),
        )
        .await,
    )
    .await
}

/// The engine's join routes on a loopback port, accepting as the engine does (TCP_NODELAY:
/// `crate::no_delay`).
async fn serve() -> String {
    let app = router::<()>();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            l,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("ws://{addr}/api/join/ws")
}

/// A guest's socket, sending its hello at once (TCP_NODELAY, as the guests' pages do).
async fn guest(url: &str, hello: serde_json::Value) -> Guest_ {
    let (mut ws, _) = tokio_tungstenite::connect_async_with_config(url, None, true)
        .await
        .unwrap();
    ws.send(TMsg::Text(hello.to_string().into())).await.unwrap();
    ws
}

/// The next message that has `key` (other messages, such as a stage change racing ahead, are
/// skipped).
async fn next_with(ws: &mut Guest_, key: &str) -> serde_json::Value {
    for _ in 0..20 {
        let v = next(ws).await;
        if v.get(key).is_some() {
            return v;
        }
    }
    panic!("no message with {key}");
}

/// The next text message that is not a status, within 5 s.
async fn next(ws: &mut Guest_) -> serde_json::Value {
    // Only a bound for a message that never comes: a slow, busy runner gets there late.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let m = tokio::time::timeout_at(deadline, ws.next())
            .await
            .expect("a message in time");
        match m {
            Some(Ok(TMsg::Text(t))) => {
                let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap();
                if v.get("status").is_none() {
                    return v;
                }
            }
            Some(Ok(_)) => {}
            other => return serde_json::json!({"closed": format!("{other:?}")}),
        }
    }
}

async fn until(what: &str, f: impl Fn() -> bool) {
    // 10 s: some waits outlast a 5 s grace in the code under test, on a slow CI runner too.
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn allow_next(console: &str, allow: bool) {
    let mut id = None;
    for _ in 0..200 {
        let s = host_state(console).await;
        if let Some(a) = s["pending"].as_array().and_then(|a| a.first()) {
            id = a["id"].as_u64();
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let (ci, h) = local();
    let r = body(
        decide(
            ci,
            h,
            Json(DecideBody {
                id: id.unwrap(),
                allow: allow.into(),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(r["ok"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_huge_or_binary_hello_is_refused_at_once() {
    let url = serve().await;
    // a message over the guest limit: the socket ends now, not after the hello wait
    let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let big = format!(
        r#"{{"hello":{{"name":"{}"}}}}"#,
        "x".repeat(GUEST_MSG_MAX * 4)
    );
    let _ = ws.send(TMsg::Text(big.into())).await;
    let v = next(&mut ws).await;
    assert!(v["why"] == "hello" || v.get("closed").is_some(), "{v}");
    // a binary message before the hello
    let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    ws.send(TMsg::Binary(vec![1u8; 64].into())).await.unwrap();
    let v = next(&mut ws).await;
    assert!(v["why"] == "hello" || v.get("closed").is_some(), "{v}");
    // a hello of the largest real size is fine
    let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let hello = serde_json::json!({"hello": {
        "invite": "0".repeat(64), "resume": "", "code": "ABC-DEF", "name": "é".repeat(32)
    }});
    assert!(hello.to_string().len() < 1024);
    ws.send(TMsg::Text(hello.to_string().into())).await.unwrap();
    let v = next(&mut ws).await;
    assert!(v["stage"] == "refused" && v["why"] != "hello", "{v}");
}

/// "Play Together could not start (not_playing)" over a running picture (a phone, Discord):
/// the refusal says which console was asked for and what the engine is streaming.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_playing_says_what_was_asked_and_what_is_streaming() {
    let _turn = PARTY_TESTS.lock().await;
    let (ci, h) = local();
    let r = open(
        ci,
        h,
        Json(AddrBody {
            addr: "10.77.0.250:9295".into(),
            room: None,
        }),
    )
    .await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let v = body(r).await;
    assert_eq!(v["error"], "not_playing");
    assert_eq!(v["asked"], "10.77.0.250:9295");
    assert!(v.get("streaming").is_some() && v["stopping"].is_boolean());

    assert_eq!(
        not_playing_json("10.0.0.2", None),
        serde_json::json!({"error": "not_playing", "asked": "10.0.0.2", "streaming": null, "stopping": false})
    );
    assert_eq!(
        not_playing_json("10.0.0.2", Some(("ps5.lan".into(), true))),
        serde_json::json!({"error": "not_playing", "asked": "10.0.0.2", "streaming": "ps5.lan", "stopping": true})
    );
}

// Internet invites (join_net): the same session over a WebRTC data channel.
// Play Rooms (join_room.rs, join_room_api.rs, join_net/lobby.rs).
mod rooms {
    include!("join_room_tests.rs");
}

// "Play as me": the host's private link for their own device.
mod owner {
    include!("join_owner_tests.rs");
}

// "Play from another device": a code or a remembered device, no room (join_self.rs).
mod self_play_tests {
    include!("join_self_tests.rs");
}

// Viewers in Play Rooms: people who watch with no seat.
mod viewers {
    include!("join_viewers_tests.rs");
    include!("join_test_guest_tests.rs");
}

mod internet {
    include!("join_net/join_tests.rs");
}

// The phone link over the internet (pad_link.rs on join_net): here for the settings and turns.
mod pad_internet {
    include!("join_net/pad_tests.rs");
}

// ── PS4 versions of the room's own rules (one controller: Player 1, the session's) ──

/// Lets go of the session's controller: its state put at rest, or the seat itself given up.
fn seat_lets(fx: &[Effect]) -> (usize, usize) {
    let pads = fx
        .iter()
        .filter(|e| matches!(e, Effect::SeatPad(_, None)))
        .count();
    let seats = fx
        .iter()
        .filter(|e| matches!(e, Effect::Seat(None)))
        .count();
    (pads, seats)
}

#[test]
fn a_dropped_guest_keeps_their_player_for_the_window_then_is_let_go() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    assert_eq!(p.guest_mut(id).unwrap().player, STREAM_SEAT);
    let token = p.guest_mut(id).unwrap().token.clone();
    let (tx, _rx) = conn();
    assert!(p.attach(id, 1, tx).is_empty());
    let fx = p.detach(id, 1, t);
    assert_eq!(
        seat_lets(&fx).0,
        1,
        "the controller lets go at once: nothing stays held while they are away"
    );
    assert!(links(&fx).is_empty(), "no helper pad on a PS4");
    assert_eq!(p.guest_mut(id).unwrap().state(), "reconnecting");
    assert_eq!(p.by_token(&token), Some(id), "the token still works");
    assert_eq!(
        p.guest_mut(id).unwrap().player,
        STREAM_SEAT,
        "the place is kept"
    );
    let (fx, keep) = p.tick(t + RESUME_WINDOW - Duration::from_secs(1), Some(1));
    assert!(keep);
    assert_eq!(seat_lets(&fx).1, 0, "still theirs within the window");
    let (fx, _) = p.tick(t + RESUME_WINDOW, Some(1));
    assert_eq!(
        seat_lets(&fx).1,
        1,
        "the window passed: the controller is free"
    );
    assert_eq!(
        p.by_token(&token),
        None,
        "the window passed: the token is void"
    );
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::Log(l) if l.contains("left (timeout)"))));
}

#[test]
fn a_kick_tells_them_frees_the_controller_and_voids_the_token() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    let token = p.guest_mut(id).unwrap().token.clone();
    let (tx, _rx) = conn();
    p.attach(id, 1, tx);
    let fx = p.leave(id, "kicked", t);
    assert_eq!(seat_lets(&fx), (1, 1), "let go and given up");
    assert!(links(&fx).is_empty());
    assert_eq!(byes(fx), vec!["kicked"]);
    assert_eq!(p.by_token(&token), None);
    assert_eq!(p.guest_mut(id).unwrap().state(), "left");
    // shown a while, then gone
    p.tick(t + LEFT_SHOWN, Some(1));
    assert!(p.guests.is_empty());
}

#[test]
fn a_second_socket_replaces_the_first_and_a_stale_close_changes_nothing() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    p.guest_mut(id).unwrap().playing = true;
    let (a, _ra) = conn();
    let (b, _rb) = conn();
    p.attach(id, 1, a);
    assert_eq!(byes(p.attach(id, 2, b)), vec!["replaced"]);
    // the first socket's close is not the guest leaving
    assert!(p.detach(id, 1, t).is_empty());
    assert_eq!(p.guest_mut(id).unwrap().state(), "playing");
}

#[test]
fn closing_answers_every_ask_and_lets_everyone_go() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    let (tx, _rx) = conn();
    p.attach(id, 1, tx);
    let (atx, mut arx) = oneshot::channel();
    p.pending.push(Ask {
        id: 1,
        name: "B".into(),
        client: ClientInfo::default(),
        answer: atx,
        meta: Meta::default(),
    });
    p.invite(false, t);
    let fx = p.close(t);
    assert_eq!(seat_lets(&fx).1, 1, "the controller is the host's again");
    assert_eq!(byes(fx), vec!["closed"]);
    assert_eq!(arx.try_recv().unwrap(), Decision::Closed);
    assert!(p.invite.is_none());
}

/// A guest a knock let in who left the hub without ever connecting gives its place back at
/// once; one who connected once keeps the resume window.
#[test]
fn a_knocked_guest_that_never_came_gives_its_seat_back_at_once() {
    let console = "10.77.0.248";
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let t = Instant::now();
    // One plays (the controller), one watches.
    let came = admit(&mut p, "Came", t);
    assert_eq!(
        p.next_player(&[], true),
        None,
        "one controller: a second player has no place"
    );
    let (tx, _rx) = conn();
    p.attach(came, 1, tx);
    p.detach(came, 1, t);
    let t_came = p.guest_mut(came).unwrap().token.clone();
    with_parties(|m| m.insert(host_key(console), p));
    assert!(
        !release_unconnected(&t_came),
        "it came once: the window stays"
    );
    // A second room on another console: the one who never came frees the controller.
    let console2 = "10.77.0.249";
    let mut p2 = Party::new(console2, 1, "Desk".into(), Settings::default());
    let never = admit(&mut p2, "Never", t);
    let t_never = p2.guest_mut(never).unwrap().token.clone();
    with_parties(|m| m.insert(host_key(console2), p2));
    assert!(release_unconnected(&t_never));
    assert!(!release_unconnected(&t_never), "once");
    assert!(!release_unconnected("no-such-token"));
    let free = with_party(&host_key(console2), |p| {
        p.next_player(&[], true) == Some(STREAM_SEAT)
    })
    .unwrap();
    assert!(free, "the controller is free for the next one at once");
    let left = with_party(&host_key(console), |p| {
        p.guests
            .iter()
            .filter(|g| g.active())
            .map(|g| g.name.clone())
            .collect::<Vec<_>>()
    })
    .unwrap();
    assert_eq!(left, ["Came"]);
    with_parties(|m| {
        m.remove(&host_key(console));
        m.remove(&host_key(console2));
    });
}

/// Two settings changes at once both land: each holds the settings from read to store.
#[test]
fn settings_changed_at_once_lose_neither_change() {
    let cell: Mutex<Option<Settings>> = Mutex::new(None);
    let d = crate::room_env::defaults();
    std::thread::scope(|scope| {
        for i in 0..8u16 {
            let cell = &cell;
            scope.spawn(move || {
                for _ in 0..200 {
                    let body = if i % 2 == 0 {
                        r#"{"upnp": false}"#
                    } else {
                        r#"{"video_track": false}"#
                    };
                    let b: SettingsBody = serde_json::from_str(body).unwrap();
                    update_settings(cell, &b, d).unwrap();
                    // the other field put back: each must survive the other's update
                    let back: SettingsBody = serde_json::from_str(if i % 2 == 0 {
                        r#"{"upnp": true}"#
                    } else {
                        r#"{"video_track": true}"#
                    })
                    .unwrap();
                    update_settings(cell, &back, d).unwrap();
                }
            });
        }
    });
    let s = cell.lock().unwrap().clone().unwrap();
    assert!(s.upnp && s.video_track);
    // Without a race to show it, the plain rule: two different fields both land.
    let cell: Mutex<Option<Settings>> = Mutex::new(None);
    let b: SettingsBody = serde_json::from_str(r#"{"upnp": false}"#).unwrap();
    update_settings(&cell, &b, d).unwrap();
    let b: SettingsBody = serde_json::from_str(r#"{"stream_seat": false}"#).unwrap();
    let (s, _) = update_settings(&cell, &b, d).unwrap();
    assert!(!s.upnp && !s.stream_seat);
    // More than a room can take is held to the most (three, with the helper's guest
    // controllers; a room on a PS4 without them still takes one: `Party::player_cap`).
    let b: SettingsBody = serde_json::from_str(r#"{"max_players": 9}"#).unwrap();
    let (s, _) = update_settings(&cell, &b, d).unwrap();
    assert_eq!(s.max_players, MAX_GUESTS);
    // A refused value changes nothing, the fields before it in the body included.
    let b: SettingsBody = serde_json::from_str(r#"{"upnp": true, "invites": "nowhere"}"#).unwrap();
    assert_eq!(update_settings(&cell, &b, d).unwrap_err(), "invites");
    assert!(!cell.lock().unwrap().as_ref().unwrap().upnp);
}

/// A bug report gets counts, stages and health, never the invite key or code, a guest's
/// resume or pad token, or a guest's name.
#[test]
fn the_bug_report_summary_has_no_keys_tokens_or_names() {
    let mut p = party();
    let t = Instant::now();
    let inv = p.invite(false, t).unwrap();
    let id = admit(&mut p, "Zelda Friend", t);
    p.guests[0].stats.rtt(42);
    p.guests[0].stats.skipped.fetch_add(3, Ordering::Relaxed);
    let (token, pad_token) = {
        let g = p.guest_mut(id).unwrap();
        (g.token.clone(), g.pad_token.clone())
    };
    let v = p.diag(t);
    let text = v.to_string();
    for secret in [
        &inv.key,
        &inv.code,
        &code_display(&inv.code),
        &token,
        &pad_token,
    ] {
        assert!(
            !text.contains(secret.as_str()),
            "a key, code or token is in the summary"
        );
    }
    assert!(!text.contains("Zelda"), "a guest's name in {text}");
    assert!(!text.contains("Desk"), "the host's name in {text}");
    assert_eq!(v["invite_open"], true);
    assert_eq!(v["players_in"], 1);
    assert_eq!(v["guests"][0]["rtt_ms"], 42);
    assert_eq!(v["guests"][0]["skipped_pictures"], 3);
}

/// The host routes answer this computer (or an address the owner listed), never another device
/// on the network; and the host page's own address is where guests are sent first.
#[test]
fn the_host_api_is_this_computer_or_an_admitted_peer() {
    let h = |v: &str| {
        let mut m = HeaderMap::new();
        m.insert("host", v.parse().unwrap());
        m
    };
    assert!(host_allowed("127.0.0.1".parse().unwrap()));
    assert!(host_allowed("::1".parse().unwrap()));
    assert!(host_allowed("::ffff:127.0.0.1".parse().unwrap()));
    assert!(!host_allowed("10.9.9.9".parse().unwrap()));
    assert!(!host_allowed("192.168.1.20".parse().unwrap()));
    let peer: std::net::SocketAddr = "10.9.9.9:5555".parse().unwrap();
    let r = guard(&peer, &h("nas.local:19310")).expect("refused");
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let lo: std::net::SocketAddr = "127.0.0.1:5555".parse().unwrap();
    assert!(guard(&lo, &h("127.0.0.1:19310")).is_none());
    let (port, web) = reach_from(&h("nas.local:19310"));
    assert_eq!(
        (port, web.as_deref()),
        (19310, Some("http://nas.local:19310"))
    );
    assert_eq!(reach_from(&h("127.0.0.1:19310")).1, None);
    assert_eq!(reach_from(&h("localhost:19310")).1, None);
    assert_eq!(reach_from(&h("bad host/x")).1, None);
}

/// A flaky guest comes back every few seconds: those tries must not lock them out of the
/// place the engine is keeping for them.
#[test]
fn an_address_with_a_place_may_come_back_often() {
    let table = ConnectLimit::new();
    let ip: IpAddr = "192.0.2.91".parse().unwrap();
    let t = Instant::now();
    let mut p = party();
    let id = admit(&mut p, "Ann", t);
    p.guest_mut(id).unwrap().ip = Some(ip);
    let key = "192.0.2.200-place".to_string();
    with_parties(|m| m.insert(key.clone(), p));
    for _ in 0..(CONNECTS_PER_MIN * 2) {
        assert!(connect_allowed_in(&table, ip, t));
    }
    // Their place gone: the usual limit.
    with_parties(|m| m.remove(&key));
    assert!(!connect_allowed_in(&table, ip, t));
}

/// "A friend on the stream's controller" off: a pass does not need it (the host watches), and
/// the controller stays with the friend while the host's page shows the picture.
#[test]
fn a_passed_controller_stays_with_the_friend_while_the_host_watches() {
    let t = Instant::now();
    let mut p = party();
    p.settings.stream_seat = false;
    let (id, _rx) = passed(&mut p, t, 0);
    let s = p.session;
    let (fx, _) = p.tick_seat(t, Some(s), false);
    assert!(moves(&fx).is_empty(), "not taken back by the look");
    assert_eq!(seat_claims(&fx), vec![true], "held for them");
    let row = &p.snapshot(t, serde_json::Value::Null)["guests"][0];
    assert_eq!(row["stream_seat"], true);
    assert_eq!(row["passed"], true);
    // PS & Share stay blocked (the host's own user is on it) unless the host allows them.
    assert_eq!(p.strip_mask(id), Some((STREAM_SEAT, vpad::button::SYSTEM)));
    p.settings.block_system_buttons = false;
    assert_eq!(p.strip_mask(id), Some((STREAM_SEAT, 0)));
}

#[test]
fn the_first_guest_takes_the_stream_controller_only_when_it_is_free() {
    let now = Instant::now();
    let mut p = party();
    assert!(
        p.settings.stream_seat,
        "on: on a PS4 it is the only controller"
    );
    assert_eq!(
        p.next_player(&[], false),
        None,
        "the host's page uses it: nowhere to play (they may watch)"
    );
    assert_eq!(p.next_player(&[], true), Some(STREAM_SEAT));
    p.settings.stream_seat = false;
    assert_eq!(
        p.next_player(&[], true),
        None,
        "off: only the host's pass gives it"
    );
    p.settings.stream_seat = true;
    p.admit("a", STREAM_SEAT, now);
    assert_eq!(p.next_player(&[], true), None, "one guest has it");
}

#[test]
fn a_session_swapped_between_looks_sends_guests_to_the_new_picture() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    let (tx, _rx) = conn();
    p.attach(id, 1, tx);
    let (fx, keep) = p.tick(t, Some(5));
    assert!(keep);
    assert_eq!(byes(fx), vec!["host_stopped"]);
    assert_eq!(p.session, 5);
}

/// The room push a guest gets every second names the room's lobby (null while it has none).
#[test]
fn the_guest_room_push_names_the_lobby() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "Sam", t);
    let v = p.guest_status(id).unwrap();
    let room = v["room"].as_object().expect("the room beside the status");
    assert!(room.contains_key("lobby"), "{room:?}");
    assert_eq!(
        room["lobby"],
        serde_json::json!(crate::join_net::lobby::lobby_id())
    );
}

/// Nothing to pick on a PS4 (the session's user plays), so ✕ is never held back from the guest
/// on the controller.
#[test]
fn a_guest_on_the_streams_controller_keeps_cross() {
    let mut p = party();
    let t = Instant::now();
    let seat = admit(&mut p, "B", t);
    p.guest_mut(seat).unwrap().playing = true;
    let sys = vpad::button::SYSTEM;
    assert_eq!(p.strip_mask(seat), Some((STREAM_SEAT, sys)));
    assert_eq!(p.saw_input(seat, vpad::button::CROSS, t), None);
    assert_eq!(
        p.strip_mask(seat),
        Some((STREAM_SEAT, sys)),
        "✕ is never held"
    );
}

/// The ready check: everyone in is asked (the player and the viewers), answers count once, it
/// ends early when all are ready, one at a time and at most one a minute.
#[test]
fn the_ready_check() {
    let mut p = party();
    let t = Instant::now();
    assert_eq!(p.room.ready_start(Vec::new(), t), Err("nobody"));
    let a = admit(&mut p, "A", t);
    let b = 77;
    p.room.ready_start(vec![a, b], t).unwrap();
    assert_eq!(p.room.ready_start(vec![a, b], t), Err("running"));
    p.room.ready_answer(a, t);
    p.room.ready_answer(a, t);
    let v = p.room.ready_json(t);
    assert_eq!(v["ready"], serde_json::json!([a]));
    assert_eq!(v["all"], false);
    assert!(p.room.is_ready(a, t) && !p.room.is_ready(b, t));
    // B leaves: nobody else to wait for
    p.room.ready_gone(b, t);
    assert_eq!(p.room.ready_json(t)["all"], true);
    let later = t + crate::join_room::READY_SHOWN + Duration::from_secs(1);
    assert!(
        p.room.ready_json(later).is_null(),
        "shown a moment, then gone"
    );
    assert_eq!(p.room.ready_start(vec![a], later), Err("slow_down"));
    let after = t + crate::join_room::READY_GAP;
    p.room.ready_start(vec![a], after).unwrap();
    assert!(p
        .room
        .ready_json(after + crate::join_room::READY_FOR + Duration::from_secs(1))
        .is_null());
}

/// The ready check asks only those who can answer: connected, with a page or app that knows it.
#[test]
fn only_those_who_can_answer_are_asked_ready() {
    let mut p = party();
    let t = Instant::now();
    let a = admit(&mut p, "A", t);
    let (tx, _rx) = conn();
    p.attach(a, 1, tx);
    assert!(
        !p.guest_mut(a).unwrap().can_answer_ready(),
        "no caps: an older page"
    );
    p.guest_mut(a).unwrap().meta.caps = vec!["rooms".into(), "ready".into()];
    assert!(p.guest_mut(a).unwrap().can_answer_ready());
    p.guest_mut(a).unwrap().conn = None;
    assert!(!p.guest_mut(a).unwrap().can_answer_ready(), "not connected");
}

/// The next guest gets the controller once the one who had it left (one controller on a PS4).
#[test]
fn the_next_guest_gets_the_controller_after_the_first_player_left() {
    let mut p = party();
    let t = Instant::now();
    let a = admit(&mut p, "A", t);
    assert_eq!(p.next_player(&[], true), None, "taken");
    let fx = p.leave(a, "left", t);
    assert_eq!(seat_lets(&fx).1, 1);
    let b = admit(&mut p, "B", t);
    assert_eq!(p.guest_mut(b).unwrap().player, STREAM_SEAT);
}

#[test]
fn the_host_stopping_tells_everyone_then_closes_unless_they_play_again() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    let (tx, _rx) = conn();
    p.attach(id, 1, tx);
    let (atx, mut arx) = oneshot::channel();
    p.pending.push(Ask {
        id: 99,
        name: "B".into(),
        client: ClientInfo::default(),
        answer: atx,
        meta: Meta::default(),
    });
    let (fx, keep) = p.tick(t, None);
    assert!(keep);
    assert!(links(&fx).is_empty(), "no helper pad on a PS4");
    assert_eq!(byes(fx), vec!["host_stopped"]);
    assert_eq!(arx.try_recv().unwrap(), Decision::HostStopped);
    assert_eq!(p.guests_in(), 1, "still counted: they may come back");
    // the guest is not timed out while the host is away (only the whole party is)
    let (_, keep) = p.tick(t + RESUME_WINDOW - Duration::from_millis(1), None);
    assert!(keep && p.guests_in() == 1);
    // the host plays again: a new session, the guest may come back to the controller
    let (_, keep) = p.tick(t + Duration::from_secs(50), Some(2));
    assert!(keep);
    assert_eq!(p.session, 2);
    assert!(p.host_gone.is_none());
    assert!(
        p.guest_mut(id).unwrap().active(),
        "their place in the room was kept"
    );
    // and if the host never comes back: closed
    let mut q = party();
    q.tick(t, None);
    let (_, keep) = q.tick(t + HOST_RESTART_WINDOW, None);
    assert!(!keep);
}

/// A guest on the controller mashing PS (taken while blocking is on) writes one line a second
/// at most, each saying how many it stood for.
#[test]
fn a_guest_mashing_buttons_logs_one_line_a_second() {
    let mut p = party();
    let t = Instant::now();
    let id = admit(&mut p, "A", t);
    let (tx, _rx) = conn();
    p.attach(id, 1, tx);
    p.guest_mut(id).unwrap().playing = true;
    let ps = vpad::button::PS;
    let mut lines = Vec::new();
    for i in 0..50u64 {
        let at = t + Duration::from_millis(i * 40);
        lines.extend(p.saw_input(id, ps, at));
        lines.extend(p.saw_input(id, 0, at));
    }
    // 50 presses over 2 s: the first, then one at 1 s and one at 2 s at most.
    assert!(lines.len() <= 3 && lines.len() >= 2, "{lines:?}");
    assert!(lines[1].contains("pressed PS: taken") && lines[1].contains("more not logged)"));
    let after = t + Duration::from_secs(5);
    let line = p.saw_input(id, ps, after).unwrap();
    let skipped: u32 = lines[1..]
        .iter()
        .chain(std::iter::once(&line))
        .filter_map(|l| {
            l.rsplit_once(" (")?
                .1
                .strip_suffix(" more not logged)")?
                .parse::<u32>()
                .ok()
        })
        .sum();
    assert_eq!(skipped as usize + lines.len() + 1, 51, "{lines:?} {line}");
}

// What holds however a guest's and the host's actions cross (join_seat_races_tests.rs).
mod seat_races {
    include!("join_seat_races_tests.rs");
}

// Players on the PS4's one controller, end to end (join_guests_tests.rs).
mod guests {
    include!("join_guests_tests.rs");
}

// Voice and chat over real guest sockets while one guest plays (join_comms_net_tests.rs).
mod comms_net {
    include!("join_comms_net_tests.rs");
}
