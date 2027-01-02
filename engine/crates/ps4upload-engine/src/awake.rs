//! How long something took while this computer was awake.
//!
//! On Windows the clock behind [`Instant`] goes on while the computer sleeps. The first look after
//! waking then found a PS4 silent for hours that nobody could have heard, and gave up on an install
//! that was going on. What waits on a PS4, or serves it, counts with [`Moment`] instead: a gap
//! between two looks at the clock is a sleep, or an engine the system had stopped (a phone).

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How often the clock is looked at while nobody asks.
const LOOK: Duration = Duration::from_secs(10);
/// Nobody looked for this long: the computer slept.
const SLEPT: Duration = Duration::from_secs(60);

struct Clock {
    looked: Instant,
    awake: Duration,
}

impl Clock {
    fn new(now: Instant) -> Clock {
        Clock {
            looked: now,
            // Room for a moment before the start ([`Moment::ago`]).
            awake: Duration::from_secs(365 * 24 * 3600),
        }
    }

    fn look(&mut self, now: Instant) -> Duration {
        let gap = now.saturating_duration_since(self.looked);
        self.looked = self.looked.max(now);
        self.awake += match gap < SLEPT {
            true => gap,
            false => LOOK,
        };
        self.awake
    }
}

fn clock() -> &'static Mutex<Clock> {
    static CLOCK: OnceLock<Mutex<Clock>> = OnceLock::new();
    CLOCK.get_or_init(|| Mutex::new(Clock::new(Instant::now())))
}

/// Looks at the clock from now on. Without it, a minute in which nobody asks counts as a sleep.
pub fn start() {
    tokio::spawn(async {
        loop {
            Moment::now();
            tokio::time::sleep(LOOK).await;
        }
    });
}

/// A moment on a clock that stands still while the computer sleeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(Duration);

impl Moment {
    pub fn now() -> Moment {
        let mut clock = clock().lock().unwrap_or_else(|e| e.into_inner());
        let now = clock.look(Instant::now());
        #[cfg(test)]
        let now = now + AHEAD.with(std::cell::Cell::get);
        Moment(now)
    }

    /// `age` before now.
    pub fn ago(age: Duration) -> Moment {
        Moment(Moment::now().0.saturating_sub(age))
    }

    pub fn since(self, earlier: Moment) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    pub fn elapsed(self) -> Duration {
        Moment::now().since(self)
    }

    /// For what counts with [`Instant`]s: one that is as far from the others this gives.
    pub fn instant(self) -> Instant {
        static BASE: OnceLock<(Instant, Moment)> = OnceLock::new();
        let (at, base) = *BASE.get_or_init(|| (Instant::now(), self));
        at + self.since(base)
    }
}

#[cfg(test)]
thread_local! {
    static AHEAD: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

/// For tests: the computer was awake for `time` more, for who asks on this thread.
#[cfg(test)]
pub(crate) fn pass(time: Duration) {
    AHEAD.with(|a| a.set(a.get() + time));
}

/// For tests: the computer slept for `time`, on a clock that counts sleep.
#[cfg(test)]
pub(crate) fn sleep(time: Duration) {
    let mut clock = clock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(before) = clock.looked.checked_sub(time) {
        clock.looked = before;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_asleep_does_not_count_and_time_awake_does() {
        let mut now = Instant::now();
        let mut c = Clock::new(now);
        let t0 = c.look(now);
        let mut awake = |c: &mut Clock, secs: u64| {
            for _ in 0..secs / 10 {
                now += LOOK;
                c.look(now);
            }
            now
        };
        let now = awake(&mut c, 300);
        assert_eq!(c.look(now) - t0, Duration::from_secs(300));
        // A night.
        let now = now + Duration::from_secs(8 * 3600);
        assert!(c.look(now) - t0 <= Duration::from_secs(310));
        // A look with an older time than the last one changes nothing.
        let t = c.look(now);
        assert_eq!(c.look(now - LOOK), t);
        assert_eq!(c.look(now + LOOK) - t, LOOK);
    }
}
