// join.rs's tests for Play Rooms (included into `join::tests::rooms`, for its fakes): the room's
// settings and rules over the real guest socket, host controls, the preview, and the lobby on a
// real hub (knock, password sealed to the room key, the host's answer, the card and the relayed
// preview).

use super::*;
use crate::join_room as jr;

/// People from the public list always have PS & Create blocked once playing, whatever the switch.
#[test]
fn strangers_have_ps_and_create_blocked() {
    let mut p = Party::new(
        "10.77.0.44",
        1,
        "Desk".into(),
        Settings {
            block_system_buttons: false,
            ..Settings::default()
        },
    );
    let now = Instant::now();
    let id = p.admit("Jo", 2, now).unwrap().id;
    let g = p.guest_mut(id).unwrap();
    g.meta.via = Some(jr::Via::Rooms);
    g.playing = true;
    let (_, strip) = p.strip_mask(id).unwrap();
    assert_eq!(strip & vpad::button::SYSTEM, vpad::button::SYSTEM);
    let id2 = p.admit("Mia", 3, now).unwrap().id;
    p.guest_mut(id2).unwrap().playing = true;
    let (_, strip) = p.strip_mask(id2).unwrap();
    assert_eq!(strip & vpad::button::SYSTEM, 0, "an invited friend follows the switch");
}

/// A 13.0 helper's owner reading (`vpad.hb` `has_user`) marks a guest who picked a user.
#[tokio::test]
async fn the_helper_s_owner_reading_marks_a_pick() {
    let _turn = PARTY_TESTS.lock().await;
    let console = "10.77.0.45";
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    let id = p.admit("Jo", 2, Instant::now()).unwrap().id;
    with_parties(|m| m.insert(host_key(console), p));
    on_link_event(
        console,
        link::Event::Owner {
            slot: 2,
            user: Some(0x1234),
        },
    );
    let playing = with_party(&host_key(console), |p| {
        p.guests.iter().find(|g| g.id == id).map(|g| g.playing)
    })
    .flatten();
    assert_eq!(playing, Some(true));
    test_close_party(console);
}

/// #1079: a PS5 that refuses every state of a guest's pad (4.03 here). Their ✕ after a move is no
/// pick (nothing reached the TV), so PS keeps working for them, and their page and the host's are
/// told; once the console takes their input, the next move-then-✕ is the pick again.
#[tokio::test]
async fn a_pad_the_ps5_refuses_never_picks_and_is_told() {
    let _turn = PARTY_TESTS.lock().await;
    let console = "10.77.0.46";
    let mut p = Party::new(console, 1, "Desk".into(), Settings::default());
    assert!(p.settings.block_system_buttons);
    let t = Instant::now();
    let id = p.admit("Jo", 2, t).unwrap().id;
    let (tx, _rx) = mpsc::channel(8);
    p.attach(id, 1, tx);
    with_parties(|m| m.insert(host_key(console), p));
    let io = |taken, refused| {
        on_link_event(
            console,
            link::Event::Io {
                slot: 2,
                taken,
                refused,
                err: Some(-5),
            },
        )
    };
    let look = |f: &dyn Fn(&mut Party) -> serde_json::Value| with_party(&host_key(console), |p| f(p)).unwrap();
    let refused_now = || {
        look(&|p| {
            let g = p.guest_status(id).unwrap()["status"]["pad_refused"].clone();
            let h = p.snapshot(Instant::now(), serde_json::Value::Null)["guests"][0]["pad_refused"].clone();
            serde_json::json!([g, h])
        })
    };
    // One refusal is not yet "keeps refusing".
    io(0, 1);
    assert_eq!(refused_now(), serde_json::json!([false, false]));
    io(0, 40);
    assert_eq!(refused_now(), serde_json::json!([true, true]));
    // A move, then ✕: the PS5 took nothing, so no user was picked; PS still goes to the PS5.
    let (r, cross) = (vpad::button::RIGHT, vpad::button::CROSS);
    let line = look(&|p| {
        assert_eq!(p.saw_input(id, r, t), None);
        assert_eq!(p.saw_input(id, 0, t), None);
        p.saw_input(id, cross, t).into()
    });
    assert!(line.as_str().unwrap().contains("took none of their input"), "{line}");
    let (playing, strip) = with_party(&host_key(console), |p| {
        let playing = p.guests.iter().find(|g| g.id == id).unwrap().playing;
        // PS (pressed now) still brings the picker up: it was not spent on a pick.
        p.saw_input(id, vpad::button::PS, t);
        (playing, p.strip_mask(id).unwrap().1)
    })
    .unwrap();
    assert!(!playing);
    assert_eq!(strip & vpad::button::PS, 0, "PS keeps working while nothing was picked");
    // The console takes their input now: told, and the next move-then-✕ is their pick.
    io(5, 40);
    assert_eq!(refused_now(), serde_json::json!([false, false]));
    let picked = look(&|p| {
        p.saw_input(id, 0, t);
        p.saw_input(id, r, t);
        p.saw_input(id, 0, t);
        p.saw_input(id, cross, t).into()
    });
    assert!(picked.as_str().unwrap().contains("picked a user"), "{picked}");
    // Refused again after taking some: told again after a run of refusals.
    io(5, 41);
    assert_eq!(refused_now(), serde_json::json!([false, false]));
    io(5, 43);
    assert_eq!(refused_now(), serde_json::json!([true, true]));
    test_close_party(console);
}

/// A new pad's counts start over: a pad remade after refusals is judged by its own.
#[test]
fn a_new_pads_counts_start_over() {
    let mut t = PadTrace::default();
    t.counts(0, 9);
    assert!(t.input_refused() && !t.reaches_tv());
    t.counts(0, 1); // a new pad, refused once so far
    assert!(!t.input_refused());
    t.counts(2, 1);
    assert!(t.reaches_tv());
    t.counts(1, 0); // another new pad that took one
    assert!(t.reaches_tv());
}

