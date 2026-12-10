//! Pairing by the code on the TV, with a helper that was not stamped with this engine's key. Only
//! a device the helper does not let in by itself needs it: here, one whose address is not on a
//! private network. The code goes to the TV, a wrong one is refused and a new one shown, the right
//! one pairs; once a device is paired the helper offers no more codes (the window opens by itself
//! only while nothing is paired), and then such a device waits for someone's Allow. One test: each
//! step depends on the one before. (Who gets in without a code: devices.rs.)
#![cfg(unix)]

use ps4upload_ava1::client::{not_in, NotIn};
use ps4upload_ava1::gen;
use ps4upload_ctest::{
    helper, last_notification, new_devices_from, notification_count, pairing_code, text, Trust,
    CONSOLE,
};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn pairing_by_the_code_on_the_tv() {
    let h = helper(Trust::PairingOnly);
    new_devices_from(Some("203.0.113.9".parse().unwrap()));
    let c = h.client();

    // 1. Not trusted: the session waits for the code, which the TV shows.
    let before = notification_count();
    let e = c
        .node_status(CONSOLE)
        .await
        .expect_err("a device from a public address is not let in by itself");
    assert!(matches!(e, ava1::Ava1Error::NotPaired), "{e}");
    // The helper may show the code a moment after it answered the handshake.
    assert!(
        ps4upload_ctest::eventually(10, || notification_count() > before).await,
        "no pairing notification"
    );
    let note = last_notification();
    assert!(note.starts_with("PS4Upload pairing: enter "), "{note}");
    let code = pairing_code().expect("a six-digit code");
    assert!(code < 1_000_000);

    // 2. A wrong code is refused, and a new code goes to the TV for the next try.
    let wrong = (code + 1) % 1_000_000;
    let shown = notification_count();
    let e = c.pair(CONSOLE, wrong).await.expect_err("a wrong code");
    assert!(
        matches!(
            e,
            ava1::Ava1Error::Refused { .. } | ava1::Ava1Error::NotPaired
        ),
        "{e}"
    );
    assert!(
        ps4upload_ctest::eventually(10, || notification_count() > shown).await,
        "no new code after a wrong one"
    );
    let code = pairing_code().expect("the new code");

    // 3. The right code pairs: calls work, and the helper keeps the engine in its peers file.
    let peers_before = std::fs::read(h.helper_root().join("ava/peers")).unwrap_or_default();
    c.pair(CONSOLE, code).await.expect("the right code pairs");
    let st = c
        .node_status(CONSOLE)
        .await
        .expect("node.status once paired");
    assert!(!st.version.is_empty());
    let peers_after = std::fs::read(h.helper_root().join("ava/peers")).expect("peers file");
    assert!(
        peers_after.len() > peers_before.len(),
        "the engine was not remembered"
    );

    // A new client from the same folder (the engine restarted) needs no code.
    let again = h.client();
    again
        .node_status(CONSOLE)
        .await
        .expect("still paired after a restart");

    // It is in: what it asked before the code is settled.
    let v = text(&again, gen::METHOD_MESH_STATE, json!({}))
        .await
        .unwrap();
    assert_eq!(v["asks"], json!([]), "{v}");

    // 4. With a device paired the window is closed: another such device is refused, and the TV
    // says who asks, never a code.
    let s = h.stranger("other-pc");
    let e = s
        .node_status(CONSOLE)
        .await
        .expect_err("a stranger is refused");
    assert_eq!(not_in(&e), Some(NotIn::Closed), "{e}");
    assert!(
        ps4upload_ctest::eventually(10, || last_notification().contains("wants to connect")).await,
        "{}",
        last_notification()
    );
    assert_eq!(pairing_code(), None);

    // 5. The same device on the home network gets in by itself, with no code.
    new_devices_from(None);
    s.node_status(CONSOLE)
        .await
        .expect("a device on a private address is trusted on first contact");
}
