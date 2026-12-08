//! Tests for the live feed (rp_live.rs). The muxer's own are in rp_live_ts.rs.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ps4upload_rp::rp_stream::StreamConfig;
use tokio::sync::mpsc;

use super::*;

const KEY: &[u8] = &[0, 0, 0, 1, 0x65, 1, 2]; // H.264 IDR slice
const DELTA: &[u8] = &[0, 0, 0, 1, 0x41, 1, 2]; // H.264 non-IDR slice

fn feed() -> LiveFeed {
    let f = LiveFeed::new(false);
    f.set_config(StreamConfig::default());
    f.video_header(&[0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68, 9]);
    f
}

fn drain(rx: &mut mpsc::Receiver<FeedEvent>) -> Vec<String> {
    let mut v = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        v.push(match ev {
            FeedEvent::Video {
                index, key, header, ..
            } => format!(
                "v{index}{}{}",
                if key { "K" } else { "" },
                if header.is_some() { "H" } else { "" }
            ),
            FeedEvent::Audio { index, .. } => format!("a{index}"),
        });
    }
    v
}

#[test]
fn a_reader_starts_at_a_keyframe_and_gets_sound_from_then_on() {
    let f = feed();
    let t = Instant::now();
    let (_, mut rx, stats) = f.add("test".into(), false).unwrap();
    assert!(
        f.wants_keyframe(t),
        "a keyframe is asked for when a reader joins"
    );
    f.audio(&[0, 1, 0xfc], t);
    f.video(DELTA, 1, false, t);
    assert!(drain(&mut rx).is_empty());
    f.video(KEY, 2, true, t);
    f.audio(&[0, 2, 0xfc], t);
    f.video(DELTA, 3, false, t);
    assert_eq!(drain(&mut rx), ["v2KH", "a2", "v3"]);
    // Waiting for the first keyframe is not a loss.
    assert_eq!(stats.held_after_loss.load(Ordering::Relaxed), 0);
}

#[test]
fn after_a_loss_frames_wait_for_the_next_keyframe_which_is_asked_for() {
    let f = feed();
    let t = Instant::now();
    let (_, mut rx, stats) = f.add("test".into(), false).unwrap();
    f.video(KEY, 10, true, t);
    f.video(DELTA, 11, false, t);
    assert!(f.wants_keyframe(t)); // the join's ask
    assert!(!f.wants_keyframe(t));
    // The stream thread gave up on 12.
    f.lost();
    f.video(DELTA, 13, false, t);
    f.video(DELTA, 14, false, t);
    assert!(f.wants_keyframe(t), "a keyframe is asked for at once");
    // Sound goes on meanwhile.
    f.audio(&[0, 7, 0xfc], t);
    f.video(KEY, 15, true, t);
    f.video(DELTA, 16, false, t);
    assert_eq!(drain(&mut rx), ["v10KH", "v11", "a7", "v15KH", "v16"]);
    assert_eq!(stats.held_after_loss.load(Ordering::Relaxed), 2);
    assert_eq!(f.status()["frames_held_after_loss"], 2);
}

#[test]
fn a_skipped_index_is_a_loss_but_the_wrap_is_not() {
    let f = feed();
    let t = Instant::now();
    let (_, mut rx, stats) = f.add("test".into(), false).unwrap();
    f.video(KEY, 65534, true, t);
    f.video(DELTA, 65535, false, t);
    f.video(DELTA, 0, false, t);
    f.video(DELTA, 2, false, t); // 1 never came
    f.video(KEY, 3, true, t);
    assert_eq!(drain(&mut rx), ["v65534KH", "v65535", "v0", "v3KH"]);
    assert_eq!(stats.held_after_loss.load(Ordering::Relaxed), 1);
}

#[test]
fn a_slow_reader_skips_to_a_keyframe_and_others_are_not_held_up() {
    let f = feed();
    let t = Instant::now();
    let (_, mut fast, _) = f.add("fast".into(), false).unwrap();
    let (_, mut slow, slow_stats) = f.add("slow".into(), false).unwrap();
    f.video(KEY, 0, true, t);
    for i in 1..=READER_QUEUE as u16 {
        f.video(DELTA, i, false, t);
        if i % 10 == 0 {
            drain(&mut fast);
        }
    }
    drain(&mut fast);
    assert_eq!(slow_stats.dropped_slow.load(Ordering::Relaxed), 1);
    assert!(f.wants_keyframe(t));
    // The slow one catches up: it gets nothing more until the keyframe, the fast one all.
    let n = drain(&mut slow).len();
    assert_eq!(n, READER_QUEUE);
    let next = READER_QUEUE as u16 + 1;
    f.video(DELTA, next, false, t);
    f.video(KEY, next + 1, true, t);
    assert_eq!(drain(&mut slow), [format!("v{}KH", next + 1)]);
    assert_eq!(drain(&mut fast).len(), 2);
}

#[test]
fn a_stuck_reader_asks_for_one_keyframe_not_one_per_frame() {
    let f = feed();
    let t = Instant::now();
    let (_, _stuck, _) = f.add("stuck".into(), false).unwrap(); // never read
    assert!(f.wants_keyframe(t)); // joined
    f.video(KEY, 0, true, t);
    for i in 1..=READER_QUEUE as u16 {
        f.video(DELTA, i, false, t);
    }
    assert!(f.wants_keyframe(t), "fell behind: one keyframe asked");
    // Still stuck: frames and the next keyframes go by without asking again (the periodic
    // keyframe, 2 s apart, is all the console sends).
    let mut i = READER_QUEUE as u16 + 1;
    for k in 0..3 {
        for _ in 0..30 {
            f.video(DELTA, i, false, t);
            i += 1;
        }
        f.video(KEY, i, true, t);
        i += 1;
        assert!(!f.wants_keyframe(t), "asked again on round {k}");
    }
}

#[test]
fn keyframes_every_two_seconds_only_while_someone_reads() {
    let f = feed();
    let t = Instant::now();
    f.video(KEY, 0, true, t);
    assert!(!f.wants_keyframe(t + Duration::from_secs(10)), "no reader");
    let (id, _rx, _) = f.add("test".into(), false).unwrap();
    assert!(f.wants_keyframe(t)); // joined
    f.video(KEY, 1, true, t);
    // Asked for 1 s early: the console takes about a second to answer, so keyframes land
    // every 2 s (see the_periodic_keyframe_is_asked_for_early_and_once).
    assert!(!f.wants_keyframe(t + Duration::from_millis(900)));
    assert!(f.wants_keyframe(t + KEYFRAME_EVERY - Duration::from_millis(1000)));
    f.remove(id);
    assert!(!f.wants_keyframe(t + Duration::from_secs(10)));
}

#[test]
fn the_session_ending_ends_every_readers_stream() {
    let f = feed();
    let (_, mut a, _) = f.add("a".into(), false).unwrap();
    let (_, mut b, _) = f.add("b".into(), false).unwrap();
    assert_eq!(f.status()["consumers"], 2);
    f.close();
    assert_eq!(f.readers(), 0);
    assert!(matches!(
        a.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
    assert!(matches!(
        b.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
}

#[test]
fn the_status_says_what_a_reader_gets() {
    let f = LiveFeed::new(false);
    f.set_config(StreamConfig {
        width: 1920,
        height: 1080,
        fps: 60,
        bitrate_kbps: 6000,
        ..StreamConfig::default()
    });
    let v = f.status();
    assert_eq!(v["codec"], "h264");
    assert_eq!(v["width"], 1920);
    assert_eq!(v["height"], 1080);
    assert_eq!(v["fps"], 60);
    assert_eq!(v["bitrate_kbps"], 6000);
    assert_eq!(v["consumers"], 0);
    assert!(v["since_keyframe_s"].is_null());
}

#[test]
fn readers_are_capped() {
    let f = feed();
    let rx: Vec<_> = (0..MAX_READERS)
        .map(|i| f.add(format!("{i}"), false).unwrap())
        .collect();
    assert!(f.add("one too many".into(), false).is_none());
    // Go live still gets in when outside readers fill the cap.
    assert!(f.add("go-live".into(), true).is_some());
    drop(rx);
}

/// The periodic request goes out a second early (the console takes about that long to answer)
/// and is not repeated while one is in flight, so keyframes land about 2 s apart instead of 3
/// with an extra one in between (measured on a PS5 Pro before the change: gaps 3.05, 1.0, 3.08).
#[test]
fn the_periodic_keyframe_is_asked_for_early_and_once() {
    let f = feed();
    let t = Instant::now();
    let (_, _rx, _stats) = f.add("test".into(), false).unwrap();
    assert!(f.wants_keyframe(t), "the join's ask");
    f.video(KEY, 1, true, t);
    assert!(!f.wants_keyframe(t + Duration::from_millis(900)));
    assert!(
        f.wants_keyframe(t + Duration::from_millis(1000)),
        "asked 1 s early"
    );
    assert!(
        !f.wants_keyframe(t + Duration::from_millis(1500)),
        "not again while in flight"
    );
    assert!(!f.wants_keyframe(t + Duration::from_millis(2400)));
    assert!(
        f.wants_keyframe(t + Duration::from_millis(2600)),
        "asked again if none came"
    );
    f.video(KEY, 2, true, t + Duration::from_millis(2700));
    assert!(!f.wants_keyframe(t + Duration::from_millis(3000)));
}
