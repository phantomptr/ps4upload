//! The link to a PS4 can break just as a job starts, and come back a second later: Wi-Fi, a helper
//! being replaced. A job that runs would have waited for it, so one that starts does too, for a PS4
//! that answered a moment ago. Any other PS4 that does not answer is told at once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ps4upload_ava1::client::classify;
use ps4upload_ava1::Client;

/// A PS4 that answered this long ago is taken to be away for a moment only.
const LATELY: Duration = Duration::from_secs(60);
/// How long the start of a job waits for it.
const BACK_WITHIN: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(1);

/// Before a job starts on the PS4 at `addr`: waits for it when it is only just gone. What the job
/// then meets is its own to tell.
pub(crate) async fn wait(c: &Client, addr: &str) {
    wait_unless(c, addr, &AtomicBool::new(false)).await;
}

/// [`wait`], until `stop` is set.
pub(crate) async fn wait_unless(c: &Client, addr: &str, stop: &AtomicBool) {
    wait_for(c, addr, stop, BACK_WITHIN, EVERY).await;
}

async fn wait_for(c: &Client, addr: &str, stop: &AtomicBool, within: Duration, every: Duration) {
    if !c.answered_within(addr, LATELY) || !away(c, addr).await {
        return;
    }
    // One that was put to rest comes back when someone wakes it.
    if crate::falls_asleep::resting(addr).await {
        return;
    }
    let until = Instant::now() + within;
    while !stop.load(Ordering::Relaxed) && Instant::now() < until {
        tokio::time::sleep(every).await;
        if !away(c, addr).await {
            return;
        }
    }
}

/// Whether nothing answers there. A PS4 that says no itself (not paired, another helper) is there.
async fn away(c: &Client, addr: &str) -> bool {
    match c.session(addr).await {
        Ok(_) => false,
        Err(e) => crate::transfers::went_away(classify(&e).reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ps4upload_ava1::test_node::TestNode;
    use std::sync::Arc;

    const EVERY: Duration = Duration::from_millis(20);

    /// A port that takes connections for the node only while `up`: cut, it ends the open ones and
    /// lets nothing in.
    async fn cuttable(to: u16) -> (u16, tokio::sync::watch::Sender<bool>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = tokio::sync::watch::channel(true);
        tokio::spawn(async move {
            loop {
                let (mut a, _) = l.accept().await.unwrap();
                let mut rx = rx.clone();
                if !*rx.borrow() {
                    continue;
                }
                tokio::spawn(async move {
                    let mut b = tokio::net::TcpStream::connect(("127.0.0.1", to))
                        .await
                        .unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut a, &mut b) => {}
                        _ = rx.wait_for(|up| !up) => {}
                    }
                });
            }
        });
        (port, tx)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_job_waits_for_a_ps4_that_was_just_there_and_for_no_other() {
        let node = TestNode::start().await;
        let (port, up) = cuttable(node.port()).await;
        let c = Arc::new(node.client_through(port));
        let addr = node.console();
        let (go, long) = (AtomicBool::new(false), Duration::from_secs(60));
        let gone = |c: Arc<Client>, addr: String| async move {
            while c.is_connected(&addr).await {
                tokio::time::sleep(EVERY).await;
            }
        };

        // Never met: nothing is waited for.
        up.send(false).unwrap();
        let t = Instant::now();
        wait_for(&c, &addr, &go, long, EVERY).await;
        assert!(t.elapsed() < Duration::from_secs(30));

        // It answered, and is gone for a moment: the job starts once it is back.
        up.send(true).unwrap();
        c.node_status(&addr).await.unwrap();
        up.send(false).unwrap();
        gone(c.clone(), addr.clone()).await;
        let back = {
            let up = up.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                up.send(true).unwrap();
            })
        };
        let t = Instant::now();
        wait_for(&c, &addr, &go, long, EVERY).await;
        assert!(t.elapsed() >= Duration::from_millis(200));
        assert!(c.is_connected(&addr).await);
        back.await.unwrap();

        // It stays away: the wait ends, and a stopped one ends at once.
        up.send(false).unwrap();
        gone(c.clone(), addr.clone()).await;
        let t = Instant::now();
        wait_for(&c, &addr, &go, Duration::from_millis(300), EVERY).await;
        assert!(t.elapsed() >= Duration::from_millis(300));
        let t = Instant::now();
        wait_for(&c, &addr, &AtomicBool::new(true), long, EVERY).await;
        assert!(t.elapsed() < Duration::from_secs(30));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_helper_that_was_stopped_is_not_waited_for() {
        let node = TestNode::start().await;
        let addr = node.console();
        node.client.node_status(&addr).await.unwrap();
        assert!(node.client.answered_within(&addr, LATELY));
        node.client.node_shutdown(&addr).await.unwrap();
        assert!(!node.client.answered_within(&addr, LATELY));
    }
}
