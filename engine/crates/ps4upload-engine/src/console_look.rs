//! How a saved PS4 is right now, for what watches it with no window open: the heat alert
//! (alert_watch.rs) and Home Assistant (home_assistant.rs). And the two things Home Assistant may
//! ask for: waking one, and rest mode when nothing uses it.
//!
//! A look never wakes a PS4 and never keeps one awake. The PS4 itself is asked first, with its
//! network discovery (which one in rest mode answers without waking). Only one that says it is on
//! has its helper asked, for the temperatures: one small call, which does not touch the PS4's
//! idle time (only `power.control`'s `tick` does). Everyone who looks shares one answer for
//! [`KEPT`], and a helper that has not let this engine in is asked seldom: each try is one more
//! request at its door.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ps4upload_ava1::{classify, gen};
use ps4upload_core::ddp::DdpStatus;
use serde_json::Value;

use crate::AppState;

/// One look serves everyone for this long.
const KEPT: Duration = Duration::from_secs(20);
/// A helper that has not let this engine in is asked again after this long.
const NOT_IN_WAIT: Duration = Duration::from_secs(15 * 60);
/// How long a PS4 has to answer discovery.
const DDP_WAIT: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Power {
    On,
    /// It says itself that it rests.
    Rest,
    /// Nothing answers: off, or out of reach.
    #[default]
    Silent,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub power: Power,
    /// What discovery answered. None: it said nothing (a container's network drops its answer).
    pub ddp: Option<DdpStatus>,
    /// °C, from the helper; None when it does not run or does not say.
    pub cpu: Option<i64>,
    pub soc: Option<i64>,
}

impl Look {
    /// The hotter of the two readings.
    pub fn hottest(&self) -> Option<i64> {
        self.cpu.max(self.soc)
    }
}

type Discover = Arc<dyn Fn(&str) -> Option<DdpStatus> + Send + Sync>;

/// The looks everyone shares.
pub struct Looks {
    discover: Discover,
    kept: Mutex<HashMap<String, (Instant, Look)>>,
    /// Helpers that have not let this engine in: not asked before then.
    not_in: Mutex<HashMap<String, Instant>>,
}

impl Default for Looks {
    fn default() -> Self {
        Looks::asking(Arc::new(|host| {
            ps4upload_core::ddp::probe(host, DDP_WAIT).ok()
        }))
    }
}

fn key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Looks {
    /// With another discovery than the network's (tests).
    pub fn asking(discover: Discover) -> Looks {
        Looks {
            discover,
            kept: Mutex::default(),
            not_in: Mutex::default(),
        }
    }

    pub(crate) async fn look(&self, st: &AppState, addr: &str) -> Look {
        let host = key(addr);
        let kept = lock(&self.kept).get(&host).cloned();
        if let Some((_, l)) = kept.filter(|(at, _)| at.elapsed() < KEPT) {
            return l;
        }
        let l = self.look_now(st, addr).await;
        lock(&self.kept).insert(host, (Instant::now(), l.clone()));
        l
    }

    async fn look_now(&self, st: &AppState, addr: &str) -> Look {
        let (ask, host) = (self.discover.clone(), key(addr));
        let ddp = tokio::task::spawn_blocking(move || ask(&host))
            .await
            .ok()
            .flatten();
        let power = match &ddp {
            // Another console has that address now: none of ours to look at.
            Some(d) if !d.is_ps4() => return Look::default(),
            Some(d) => match d.power() {
                "awake" => Power::On,
                "standby" => Power::Rest,
                _ => Power::Silent,
            },
            None if self.helper_there(st, addr).await => Power::On,
            None => Power::Silent,
        };
        let (cpu, soc) = match power {
            Power::On => self.temps(st, addr).await,
            _ => (None, None),
        };
        Look {
            power,
            ddp,
            cpu,
            soc,
        }
    }

    /// For a PS4 whose discovery is silent: whether its helper's port takes a connection.
    async fn helper_there(&self, st: &AppState, addr: &str) -> bool {
        crate::tailnet_api::away(&key(addr)).await
            || crate::helper_send::helper_answers(st, addr).await
    }

    async fn temps(&self, st: &AppState, addr: &str) -> (Option<i64>, Option<i64>) {
        let Some(c) = &st.client else {
            return (None, None);
        };
        let host = key(addr);
        if lock(&self.not_in)
            .get(&host)
            .is_some_and(|until| Instant::now() < *until)
        {
            return (None, None);
        }
        match c
            .call(
                addr,
                gen::METHOD_HW_TEMPS,
                b"{}",
                ps4upload_ava1::CALL_TIMEOUT,
            )
            .await
        {
            Ok(r) => {
                lock(&self.not_in).remove(&host);
                let v: Value = serde_json::from_slice(&r).unwrap_or_default();
                let of = |k: &str| v[k].as_i64().filter(|c| (1..150).contains(c));
                (of("cpu"), of("soc"))
            }
            Err(e) => {
                if classify(&e).reason == ps4upload_ava1::client::NOT_PAIRED {
                    lock(&self.not_in).insert(host, Instant::now() + NOT_IN_WAIT);
                }
                (None, None)
            }
        }
    }
}

/// The PS4s saved in the app.
pub(crate) fn saved(st: &AppState) -> Vec<String> {
    st.data_dir
        .as_deref()
        .map(crate::shared_consoles::addrs)
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "console_look_tests.rs"]
mod tests;
