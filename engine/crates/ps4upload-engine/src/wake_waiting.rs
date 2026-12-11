//! A PS4 in rest mode is woken when an upload waits for it: one on the engine's queue, one that
//! stopped moving, or one that waits to go on by itself. On by default, and only a PS4 paired
//! for Remote Play is woken (the pairing holds what a wake needs); Settings turns it off
//! (`POST /api/transfers/settings {wake_for_uploads}`).
//!
//! Only a PS4 that says it rests is sent anything. One that woke and whose helper never came
//! back goes to sleep again by itself: after [`MOST`] wakes with nothing answering it is left
//! alone until it does.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::time::{Duration, Instant};

use crate::AppState;

/// How often what waits is looked at.
const EVERY: Duration = Duration::from_secs(15);
/// A wake takes 20 to 40 s, and the helper follows: no second one sooner than this.
const AGAIN: Duration = Duration::from_secs(180);
/// Wakes sent to one PS4 for what waits now.
const MOST: u8 = 3;

/// The wakes sent to one PS4 since its helper last answered.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sent {
    at: Instant,
    times: u8,
}

fn due(sent: Option<&Sent>, now: Instant) -> bool {
    sent.is_none_or(|s| s.times < MOST && now.saturating_duration_since(s.at) >= AGAIN)
}

/// One look: wakes each PS4 of `waiting` that is due and rests. `rests` asks the PS4 and `wake`
/// answers whether a wake went out.
async fn look<R, W>(
    waiting: HashSet<String>,
    sent: &mut HashMap<String, Sent>,
    now: Instant,
    rests: impl Fn(String) -> R,
    wake: impl Fn(String) -> W,
) where
    R: Future<Output = bool>,
    W: Future<Output = bool>,
{
    // One nothing waits for any more (its helper answered): the count starts again.
    sent.retain(|host, _| waiting.contains(host));
    for host in waiting {
        if due(sent.get(&host), now) && rests(host.clone()).await && wake(host.clone()).await {
            let times = sent.get(&host).map_or(0, |s| s.times) + 1;
            sent.insert(host, Sent { at: now, times });
        }
    }
}

/// Looks after the running engine's uploads from now on.
pub fn start(st: AppState) {
    tokio::spawn(async move {
        let mut sent = HashMap::new();
        loop {
            tokio::time::sleep(EVERY).await;
            if !st.transfers.settings().wake_for_uploads {
                sent.clear();
                continue;
            }
            let waiting: HashSet<String> = st
                .queue
                .waits_for()
                .into_iter()
                .chain(st.transfers.waits_for())
                .collect();
            look(waiting, &mut sent, Instant::now(), rests, |host| {
                wake(st.clone(), host)
            })
            .await;
        }
    });
}

async fn rests(host: String) -> bool {
    tokio::task::spawn_blocking(move || {
        match ps4upload_core::ddp::probe(&host, Duration::from_secs(2)) {
            Ok(s) => s.is_ps4() && s.power() == "standby",
            // Silent: its answer may be lost on the way (Docker, a VPN). With its helper silent
            // too it may rest, and a wake does nothing to one that does not.
            Err(_) => !ps4upload_core::ddp::tcp_look(&host).helper,
        }
    })
    .await
    .unwrap_or(false)
}

async fn wake(st: AppState, host: String) -> bool {
    let cred = st
        .data_dir
        .as_deref()
        .and_then(|dir| crate::rp::load(dir, &host))
        .and_then(|stored| stored.creds.wake_credential().ok());
    let Some(cred) = cred else { return false };
    ps4upload_core::clog!(
        Info,
        "transfer",
        "{host} rests or does not answer, and an upload waits for it: waking it"
    );
    tokio::task::spawn_blocking(move || ps4upload_rp::wake(&host, &cred).is_ok())
        .await
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn a_resting_ps4_is_woken_for_a_waiting_upload_a_few_times_at_most() {
        let woken = AtomicU32::new(0);
        let mut sent = HashMap::new();
        let start = Instant::now();
        let waiting = || HashSet::from(["10.0.0.5".to_string()]);
        let wake = |_| {
            woken.fetch_add(1, Ordering::SeqCst);
            async { true }
        };
        // Awake, or not answering at all: nothing is sent.
        look(waiting(), &mut sent, start, |_| async { false }, wake).await;
        assert_eq!(woken.load(Ordering::SeqCst), 0);
        // Resting: one wake, and not another before it had the time to start.
        for s in [0, 15, 100] {
            let now = start + Duration::from_secs(s);
            look(waiting(), &mut sent, now, |_| async { true }, wake).await;
        }
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        // Never on and on when its helper does not come back.
        for n in 1..20 {
            look(
                waiting(),
                &mut sent,
                start + AGAIN * n,
                |_| async { true },
                wake,
            )
            .await;
        }
        assert_eq!(woken.load(Ordering::SeqCst), u32::from(MOST));
        // Its helper answered: the next upload may wake it again.
        let later = start + AGAIN * 30;
        look(HashSet::new(), &mut sent, later, |_| async { true }, wake).await;
        look(waiting(), &mut sent, later, |_| async { true }, wake).await;
        assert_eq!(woken.load(Ordering::SeqCst), u32::from(MOST) + 1);
        // One that could not be sent (not paired) is no wake.
        let mut none = HashMap::new();
        look(
            waiting(),
            &mut none,
            later,
            |_| async { true },
            |_| async { false },
        )
        .await;
        assert!(none.is_empty());
    }
}
