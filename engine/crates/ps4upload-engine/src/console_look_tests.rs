use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

use ps4upload_ava1::test_node::TestNode;

fn ddp(code: u16, kind: &str) -> DdpStatus {
    DdpStatus {
        code,
        host_id: "AABBCCDDEEFF".into(),
        host_name: "PS4-123".into(),
        host_type: kind.into(),
        system_version: "09008031".into(),
        ..DdpStatus::default()
    }
}

/// An engine whose helper is the stand-in, and whose discovery answers `d`.
async fn engine(d: Option<DdpStatus>) -> (TestNode, AppState, Arc<AtomicU32>) {
    let node = TestNode::start().await;
    let mut st = crate::tests::state(Some(node.client.clone()));
    let asked = Arc::new(AtomicU32::new(0));
    let n = asked.clone();
    st.looks = Arc::new(Looks::asking(Arc::new(move |_| {
        n.fetch_add(1, Ordering::SeqCst);
        d.clone()
    })));
    let mut life = ps4upload_core::payload::Lifecycle::default();
    life.helper_port = node.port();
    st.lifecycle = Arc::new(life);
    (node, st, asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resting_ps4s_helper_is_never_asked() {
    let (node, st, _) = engine(Some(ddp(620, "PS4"))).await;
    // Refused once: still waiting to be refused afterwards, so nobody asked.
    node.refuse(gen::METHOD_HW_TEMPS, 1, gen::ERR_NOT_PAIRED);
    let l = st.looks.look(&st, "127.0.0.1").await;
    assert_eq!((l.power, l.hottest()), (Power::Rest, None));
    let r = node
        .client
        .call(
            "127.0.0.1",
            gen::METHOD_HW_TEMPS,
            b"{}",
            Duration::from_secs(5),
        )
        .await;
    assert!(r.is_err(), "the refusal was still there");
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_who_looks_shares_one_answer() {
    let (_node, st, asked) = engine(Some(ddp(200, "PS4"))).await;
    for _ in 0..5 {
        assert_eq!(st.looks.look(&st, "127.0.0.1").await.power, Power::On);
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_has_not_let_us_in_is_not_asked_again_and_again() {
    let (node, st, _) = engine(Some(ddp(200, "PS4"))).await;
    node.refuse(gen::METHOD_HW_TEMPS, 1, gen::ERR_NOT_PAIRED);
    st.looks.look_now(&st, "127.0.0.1").await;
    assert!(lock(&st.looks.not_in).contains_key("127.0.0.1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_is_not_taken_for_off_when_the_helper_answers() {
    // Discovery's answer is lost (a container's network), and the helper is there.
    let (_node, st, _) = engine(None).await;
    let l = st.looks.look(&st, "127.0.0.1").await;
    assert_eq!((l.power, l.ddp), (Power::On, None));
    // A PS5 that has the address now is none of ours.
    let (_node, st, _) = engine(Some(ddp(200, "PS5"))).await;
    assert_eq!(st.looks.look(&st, "127.0.0.1").await, Look::default());
}
