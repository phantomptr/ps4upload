//! Pairing with a helper that was not stamped with this engine's key: the code goes to the TV as
//! a notification, a wrong code is refused and a new one shown, the right one pairs, and once a
//! device is paired the helper stops offering pairing to strangers (the window opens by itself
//! only while nothing is paired). One test: each step depends on the one before.
#![cfg(unix)]

use ps4upload_ctest::{
    helper, last_notification, notification_count, pairing_code, Trust, CONSOLE,
};

#[tokio::test(flavor = "multi_thread")]
async fn pairing_by_the_code_on_the_tv() {
    let h = helper(Trust::PairingOnly);
    let c = h.client();

    // 1. Not trusted: the session waits for the code, which the TV shows.
    let before = notification_count();
    let e = c
        .node_status(CONSOLE)
        .await
        .expect_err("an unpaired engine is refused");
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

    // 4. With a device paired the window is closed: a stranger gets no code on the TV.
    let shown = notification_count();
    let s = h.stranger("other-pc");
    let _ = s
        .node_status(CONSOLE)
        .await
        .expect_err("a stranger is refused");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        notification_count(),
        shown,
        "a code was shown for a stranger: {}",
        last_notification()
    );
}
