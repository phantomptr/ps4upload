// join.rs's tests for viewers in Play Rooms (included into `join::tests::viewers`, for its fakes):
// people who watch and hear with no player's seat. Their door, their limits, what of theirs is
// dropped, the host's moves and pauses, and the rule that they never cost the players anything.

use super::*;
use crate::join_room as jr;
use crate::room_rp::{test_live, LIVE_TEST_LOCK};

async fn open_room(console: &str) -> serde_json::Value {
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

async fn seat_route(console: &str, mut b: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let (ci, h) = local();
    b["addr"] = console.into();
    let r = seat(ci, h, Json(serde_json::from_value(b).unwrap())).await;
    let code = r.status();
    (code, body(r).await)
}

fn fresh(max_players: u8) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings {
        stun: Vec::new(),
        upnp: false,
        max_players,
        ..Settings::default()
    });
    let _ = jr::set_password(None);
    jr::test_clear_blocks();
}

/// What "trouble" is for one player, sign by sign.
#[test]
fn a_players_trouble_is_skipped_pictures_a_stuttering_page_or_a_jump_in_round_trip() {
    let now = Instant::now();
    let s = Stats::default();
    assert!(!s.trouble(now));
    s.behind.store(true, Ordering::Relaxed);
    assert!(s.trouble(now));
    s.behind.store(false, Ordering::Relaxed);
    // The page's own word.
    s.page_report(&serde_json::json!({"frames": 10, "stall_ms": 0}), now);
    assert!(!s.trouble(now), "smooth");
    s.page_report(
        &serde_json::json!({"frames": 20, "stall_ms": 400}),
        now + Duration::from_secs(2),
    );
    assert_eq!(s.quality(now + Duration::from_secs(2)), Some("stutters"));
    assert!(s.trouble(now + Duration::from_secs(2)));
    // A report gone stale says nothing.
    assert!(!s.trouble(now + Duration::from_secs(20)));
    // Round trip: a steady far-away link is not trouble; a jump to twice its own average is.
    let far = Stats::default();
    for _ in 0..30 {
        far.rtt(200);
    }
    assert!(!far.trouble(now), "200 ms all along");
    let near = Stats::default();
    for _ in 0..30 {
        near.rtt(30);
    }
    near.rtt(120);
    assert!(!near.trouble(now), "under TROUBLE_RTT_MS");
    near.rtt(400);
    assert!(near.trouble(now));
    near.rtt(35);
    assert!(!near.trouble(now), "back to normal");
    // The very first measurements have nothing to be compared with.
    let new = Stats::default();
    new.rtt(900);
    assert!(!new.trouble(now));
}
