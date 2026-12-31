//! How fast a package went to the PS4 lately, and whether reading it on this computer was what held
//! it back. Only an even flow is told: from the pauses of a PS4 that prepares, writes or has
//! stopped nothing can be said about this computer or the network.

use std::time::{Duration, Instant};

/// A PS4 that takes this long or longer to take a piece paused.
const PAUSE: Duration = Duration::from_secs(1);
/// How often it is said anew how it went.
const LATELY_EVERY: Duration = Duration::from_secs(30);

/// How the last stretch of [`LATELY_EVERY`] went, when it was an even flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Lately {
    pub bytes_per_sec: u64,
    /// Reading the package took the time. When false, waiting for the PS4 to take the data did,
    /// which the network and its drive can both be the reason of.
    pub reading: bool,
}

/// Running totals of what went out.
#[derive(Clone, Copy, Debug, Default)]
struct Pace {
    bytes: u64,
    read: Duration,
    wait: Duration,
    pauses: u64,
    /// How long the PS4 had at least one request open. The rest of the time it asked for nothing.
    asked: Duration,
}

/// One package's way to the PS4.
#[derive(Debug, Default)]
pub(crate) struct Flow {
    pace: Pace,
    open: u32,
    /// Since when a request has been open without a break.
    asked_since: Option<Instant>,
    /// The totals when the stretch that runs now began.
    from: Option<(Instant, Pace)>,
    /// What the last stretch that is over said.
    said: Option<Lately>,
}

impl Flow {
    /// The PS4 asked for a part.
    pub fn begin(&mut self, now: Instant) {
        if self.open == 0 {
            self.asked_since = Some(now);
        }
        self.open += 1;
    }

    /// The answer to one of its requests is over.
    pub fn end(&mut self, now: Instant) {
        self.open = self.open.saturating_sub(1);
        if self.open == 0 {
            if let Some(since) = self.asked_since.take() {
                self.pace.asked += now.saturating_duration_since(since);
            }
        }
    }

    /// `n` bytes went out: they were waited for here for `read`, and the PS4 took them in `wait`.
    pub fn piece(&mut self, n: u64, read: Duration, wait: Duration) {
        self.pace.bytes += n;
        self.pace.read += read;
        self.pace.wait += wait;
        if wait >= PAUSE {
            self.pace.pauses += 1;
        }
    }

    /// Bytes, reading, waiting, and the requests open now.
    #[cfg(test)]
    pub fn totals(&self) -> (u64, Duration, Duration, u32) {
        (self.pace.bytes, self.pace.read, self.pace.wait, self.open)
    }

    /// As if the last stretch had said `l`.
    #[cfg(test)]
    pub fn say(&mut self, l: Lately) {
        self.from = Some((Instant::now(), self.pace));
        self.said = Some(l);
    }

    /// What there is to say `now`: what the last full stretch said, until the next one is over. A
    /// stretch no cause can be named for takes back what was said before.
    pub fn lately(&mut self, now: Instant) -> Option<Lately> {
        let mut pace = self.pace;
        if let Some(since) = self.asked_since {
            pace.asked += now.saturating_duration_since(since);
        }
        let (at, was) = *self.from.get_or_insert((now, pace));
        let took = now.saturating_duration_since(at);
        if took >= LATELY_EVERY {
            self.from = Some((now, pace));
            self.said = even_flow(took, was, pace);
        }
        self.said
    }
}

/// What a stretch of `took` says, from the totals at its start and its end. Nothing when nothing
/// went out, when the PS4 asked for no data for more than a tenth of it or paused, and when neither
/// reading here nor waiting for the PS4 took most of the time. Requests at once add their times up,
/// so those are measured against each other, and only the time with a request open against the clock.
fn even_flow(took: Duration, was: Pace, pace: Pace) -> Option<Lately> {
    let bytes = pace.bytes.saturating_sub(was.bytes);
    let asked = pace.asked.saturating_sub(was.asked);
    if bytes == 0 || pace.pauses > was.pauses || asked < took.mul_f64(0.9) {
        return None;
    }
    let read = pace.read.saturating_sub(was.read);
    let wait = pace.wait.saturating_sub(was.wait);
    let most = (read + wait).mul_f64(0.7);
    (read > most || wait > most).then(|| Lately {
        bytes_per_sec: (bytes as f64 / took.as_secs_f64()) as u64,
        reading: read > most,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// `n` megabytes from `at` on, each read in `read` and taken by the PS4 in `wait`, with a
    /// request open for `asked`.
    fn stretch(f: &mut Flow, at: Instant, n: u64, read: Duration, wait: Duration, asked: Duration) {
        f.begin(at);
        for _ in 0..n {
            f.piece(1 << 20, read, wait);
        }
        f.end(at + asked);
    }

    #[test]
    fn a_stretch_says_how_fast_it_went_and_who_was_waited_for() {
        let t0 = Instant::now();
        let mut f = Flow::default();
        assert_eq!(f.lately(t0), None);
        stretch(&mut f, t0, 320, ms(3), ms(90), s(30));
        assert_eq!(f.lately(t0 + s(10)), None, "not yet over");
        let l = f.lately(t0 + s(30)).unwrap();
        assert_eq!((l.bytes_per_sec, l.reading), ((320 << 20) / 30, false));
        // It is what is said until the next stretch is over.
        assert_eq!(f.lately(t0 + s(45)), Some(l));
        // The next one counts only what came since: now the drive here is the slow part.
        stretch(&mut f, t0 + s(30), 150, ms(190), ms(5), s(30));
        let l = f.lately(t0 + s(60)).unwrap();
        assert_eq!((l.bytes_per_sec, l.reading), ((150 << 20) / 30, true));
        // Nothing went out: what was said before is no longer true.
        assert_eq!(f.lately(t0 + s(90)), None);
    }

    #[test]
    fn a_stretch_the_ps4_paused_in_names_no_cause() {
        let t0 = Instant::now();
        let said = |fill: &dyn Fn(&mut Flow)| {
            let mut f = Flow::default();
            f.lately(t0);
            fill(&mut f);
            f.lately(t0 + s(30))
        };
        // It asked for nothing for 25 s, then took 300 MB in 5 s, most of which was reading them.
        assert_eq!(said(&|f| stretch(f, t0, 300, ms(13), ms(3), s(5))), None);
        // The same pause with a request open.
        let paused = |f: &mut Flow| {
            f.piece(1 << 20, ms(3), s(25));
            stretch(f, t0, 330, ms(3), ms(12), s(30));
        };
        assert_eq!(said(&paused), None);
        // Reading and waiting took about as long: neither is the cause.
        assert_eq!(said(&|f| stretch(f, t0, 300, ms(50), ms(50), s(30))), None);
        // And without any of that, it is said.
        assert!(said(&|f| stretch(f, t0, 150, ms(190), ms(5), s(30))).is_some_and(|l| l.reading));
        assert!(said(&|f| stretch(f, t0, 320, ms(3), ms(90), s(29))).is_some_and(|l| !l.reading));
    }
}
