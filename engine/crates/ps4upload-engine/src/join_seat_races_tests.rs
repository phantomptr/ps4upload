// join.rs's tests for what must hold however a guest's and the host's actions cross (included
// into `join::tests::seat_races`): one guest at most on the session's controller, nothing from
// anyone not seated, and a removed guest's token and socket dead at once.

use super::*;
use crate::room_rp::{test_live, LIVE_TEST_LOCK};

/// Removed between being let in and their socket starting: the socket is not theirs, so nothing
/// is sent on it and nothing it sends counts.
#[test]
fn a_removed_guests_socket_is_never_attached() {
    let t = Instant::now();
    let mut p = seat_party();
    let id = admit(&mut p, "a", t);
    let token = p.guests[0].token.clone();
    assert_eq!(p.by_token(&token), Some(id));
    p.leave(id, "kicked", t);
    assert_eq!(p.by_token(&token), None, "the token is dead at once");
    let (tx, _rx) = conn();
    assert!(p.attach(id, 9, tx).is_empty());
    assert!(!p.is_current(id, 9), "no socket for one who is out");
    assert!(p.guests[0].conn.is_none());
    assert!(p.input_to(id).is_none());
    assert!(p.guest_status(id).is_none());
}

/// "Give Player 1" twice at once, or for a guest who left meanwhile: the second finds the
/// controller taken, the one who left gets nothing.
#[test]
fn the_controller_is_given_to_one_guest_still_in() {
    let t = Instant::now();
    let mut p = seat_party();
    let a = p.admit("a", 2, t).unwrap().id;
    let b = p.admit("b", 3, t).unwrap().id;
    let c = p.admit("c", 4, t).unwrap().id;
    p.leave(c, "left", t);
    assert_eq!(room_api::give_in(&mut p, c).err(), Some("no_guest"));
    let fx = room_api::give_in(&mut p, a).unwrap();
    assert_eq!(seat_claims(&fx), vec![true]);
    assert_eq!(room_api::give_in(&mut p, b).err(), Some("not_free"));
    assert_eq!(room_api::give_in(&mut p, a).err(), Some("not_free"));
    let on: Vec<u64> = p.guests.iter().filter(|g| g.on_seat()).map(|g| g.id).collect();
    assert_eq!(on, vec![a], "one guest on the one controller");
    assert_eq!(p.guests.iter().find(|g| g.id == b).unwrap().player, 3);
    // A viewer being given a seat is not moved from under the pad being made.
    p.leave(a, "left", t);
    p.guest_mut(b).unwrap().seat_move = SeatMove::Running;
    assert_eq!(room_api::give_in(&mut p, b).err(), Some("failed"));
}

/// The session's controller is claimed after the room's lock is let go. A claim for a guest who
/// is out by then (removed, the room closed) is undone, and never a later guest's.
#[tokio::test]
async fn a_claim_for_a_guest_who_is_out_lets_the_controller_go() {
    let _turn = PARTY_TESTS.lock().await;
    let _live_turn = LIVE_TEST_LOCK.lock().await;
    let console = "10.77.0.93";
    let live = test_live::Session::start(console);
    // The room closed between the look and the claim: nothing would ever undo it.
    claim_seat(console, 7);
    assert_eq!(live.seat(), 0, "the host's controller works again");
    // A stale check never takes a later guest's controller.
    crate::room_rp::guest_seat(console, Some(9));
    crate::room_rp::drop_guest_seat(console, 7);
    assert_eq!(live.seat(), 9);
    crate::room_rp::guest_seat(console, None);
    // In a room: kept for the guest on it, let go for one removed.
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let id = p.admit("a", STREAM_SEAT, Instant::now()).unwrap().id;
    with_parties(|m| m.insert(host_key(console), p));
    claim_seat(console, id);
    assert_eq!(live.seat(), id);
    // "Nobody has it", decided before they were let in and done after: still theirs.
    apply(console, vec![Effect::Seat(None)]);
    assert_eq!(live.seat(), id);
    with_party(&host_key(console), |p| p.leave(id, "kicked", Instant::now()));
    claim_seat(console, id);
    assert_eq!(live.seat(), 0);
    crate::room_rp::guest_seat(console, Some(id));
    apply(console, vec![Effect::Seat(None)]);
    assert_eq!(live.seat(), 0, "let go for one who is out");
    test_close_party(console);
}

/// A block is on the device: every controller of that console goes, where a plain remove takes
/// only the player named.
#[tokio::test]
async fn a_block_removes_every_controller_of_that_device() {
    let _turn = PARTY_TESTS.lock().await;
    let console = "10.77.0.94";
    let t = Instant::now();
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let lead = p.admit("a", 2, t).unwrap().id;
    let second = p.admit("b", 3, t).unwrap().id;
    let third = p.admit("c", 4, t).unwrap().id;
    let other = p.admit("d", STREAM_SEAT, t).unwrap().id;
    for id in [second, third] {
        p.guest_mut(id).unwrap().meta.group = Some(lead);
    }
    with_parties(|m| m.insert(host_key(console), p));
    let active = || {
        with_party(&host_key(console), |p| {
            p.guests
                .iter()
                .filter(|g| g.active())
                .map(|g| g.id)
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    assert!(room_api::kick_sel(console, room_api::Sel::Id(third), None));
    assert_eq!(active(), vec![lead, second, other], "a remove takes one");
    assert!(room_api::kick_sel(
        console,
        room_api::Sel::Id(second),
        Some(false)
    ));
    assert_eq!(active(), vec![other], "a block takes the device");
    test_close_party(console);
}

/// The helper says who sits in a controller on the controllers' own thread, which is no part of
/// the engine's runtime. A controller closed there to undo a pick (the host's user, or another
/// player's) is made again all the same: the picker shows again, and the turn moves on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_controller_closed_on_the_controllers_thread_is_made_again() {
    let _turn = PARTY_TESTS.lock().await;
    let console = "10.77.0.95";
    let f = Arc::new(FakeHelper::default());
    set_helper(console, f.clone());
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let id = p.admit("a", 2, Instant::now()).unwrap().id;
    // As an undone pick leaves them: no controller, and one being made.
    p.guest_mut(id).unwrap().qp.remaking = true;
    with_parties(|m| m.insert(host_key(console), p));
    keep_runtime(); // as opening the room does
    let c = console.to_string();
    std::thread::spawn(move || apply(&c, vec![Effect::Remake(id, None)]))
        .join()
        .unwrap();
    until("the controller is made again", || {
        with_party(&host_key(console), |p| {
            p.guests
                .iter()
                .any(|g| g.id == id && g.slot_open && !g.qp.remaking)
        })
        .unwrap_or(false)
    })
    .await;
    assert!(f.log().contains(&"open2".to_string()), "{:?}", f.log());
    let fx = with_party(&host_key(console), |p| p.close(Instant::now())).unwrap_or_default();
    apply(console, fx);
    test_close_party(console);
}
