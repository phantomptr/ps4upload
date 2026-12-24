//! A PS4 on its way into rest mode. It says "standby" at once, and its helper goes on answering for
//! some 20 seconds. A PS4 Pro (9.00) that was given work in between dropped off the network and
//! needed its power button. So nothing starts by itself on a PS4 that says it rests, however well its
//! helper still answers: not the queue, not an automatic backup. The same after a restart or power-off.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long after this engine sent a PS4 to rest, restarted it or turned it off its helper's answers count for nothing: where the
/// PS4's own word is lost on the way (Docker, a VPN), this is all there is to go by.
const AFTER_REST: Duration = Duration::from_secs(60);

fn sent() -> &'static Mutex<HashMap<String, Instant>> {
    static S: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

fn key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// This engine just sent the PS4 at `addr` to rest mode, restarted it or turned it off.
pub(crate) fn sent_to_rest(addr: &str) {
    let mut all = sent().lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, t| t.elapsed() < AFTER_REST);
    all.insert(key(addr), Instant::now());
}

/// Whether the PS4 at `addr` rests or is about to, whatever its helper says.
pub(crate) async fn resting(addr: &str) -> bool {
    let just = {
        let all = sent().lock().unwrap_or_else(|e| e.into_inner());
        all.get(&key(addr))
            .is_some_and(|t| t.elapsed() < AFTER_REST)
    };
    // Tests have no PS4 to ask on UDP 987.
    if just || cfg!(test) {
        return just;
    }
    let host = ps4upload_ava1::client::host_of(addr);
    tokio::task::spawn_blocking(move || {
        ps4upload_core::ddp::probe(&host, Duration::from_secs(1))
            .is_ok_and(|s| s.is_ps4() && s.power() == "standby")
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_ps4_sent_to_rest_is_left_alone() {
        assert!(!resting("192.0.2.77").await);
        sent_to_rest("192.0.2.77:9130");
        assert!(resting("192.0.2.77").await);
        assert!(!resting("192.0.2.78").await);
    }
}
