//! What the alerts (alerts.rs) tell of, noticed from the engine's own lists: transfers, the queue
//! and the installs ([`Ends`]), and the PS4s' temperatures ([`Heat`]). A look every second, on a
//! task of its own, and only while someone asked to hear of something: no job waits for it, and
//! none can fail because of it.
//!
//! One thing that ended is one message. An upload the queue runs is in two lists and the queue
//! speaks of it; an install is in two too and its run (install_runs.rs) speaks of it. What had
//! ended before the first look (from before the engine started again, too) is old news.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::alerts::What;
use crate::install_runs::Run;
use crate::queue::{last_part, Item, Kind, Status};
use crate::transfers::{State, View};
use crate::AppState;

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// A transfer that ended is told of after this long: by then the queue has said that it is its own.
const SETTLE: Duration = Duration::from_secs(2);
/// An upload whose PS4 went away goes on by itself when it is back (transfers.rs). Not back after
/// this long, it is worth a message.
const COMES_BACK: Duration = Duration::from_secs(600);
/// A save is several files: one message for all of them within this long.
const SAME_SAVES: Duration = Duration::from_secs(600);

/// One thing to tell.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Told {
    pub what: What,
    pub addr: String,
    pub name: String,
    pub why: String,
}

/// How one entry of a list was at the last look.
struct Mark {
    state: String,
    since: Instant,
    told: bool,
}

/// What the lists held at the last look.
#[derive(Default)]
pub(crate) struct Ends {
    /// None: not looked yet.
    marks: Option<HashMap<String, Mark>>,
    saves: HashMap<(String, String), Instant>,
}

/// The lists as they are now.
pub(crate) struct Lists {
    pub transfers: Vec<View>,
    /// The transfers the queue runs, and those that go on by themselves.
    pub queued: HashSet<String>,
    pub comes_back: HashSet<String>,
    pub queue: Vec<Item>,
    pub runs: Vec<Run>,
}

fn host(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// The queue's item an install's run is of.
fn item_of<'a>(queue: &'a [Item], r: &Run) -> Option<&'a Item> {
    queue.iter().rev().find(|i| is_of(i, r))
}

fn is_of(i: &Item, r: &Run) -> bool {
    let src = ["src", "path"]
        .iter()
        .find_map(|k| i.request.get(*k).and_then(Value::as_str));
    i.kind == Kind::Install
        && i.console == host(&r.addr)
        && src.is_some_and(|s| s.trim() == r.src.trim())
        && i.started_at_ms.is_some_and(|t| t <= r.started_at_ms)
}

/// The game a transfer's file is a save of (`/user/home/<user>/savedata/<game>/...`).
fn save_of(dest: &str) -> Option<&str> {
    let rest = dest.strip_prefix(crate::saves::HOME)?;
    let mut parts = rest.split('/').skip_while(|p| !p.starts_with("savedata"));
    parts.next()?;
    parts.next().filter(|t| !t.is_empty())
}

impl Ends {
    /// Forgets what it saw: the next look only takes the lists in.
    pub fn forget(&mut self) {
        *self = Ends::default();
    }

    /// Takes the lists in; answers what ended since the last look and is not told yet.
    pub fn look(&mut self, l: &Lists, now: Instant) -> Vec<Told> {
        let first = self.marks.is_none();
        let mut marks = self.marks.take().unwrap_or_default();
        let mut here = HashSet::new();
        // Whether `key`, now `state`, ended at least `hold` ago and was not told yet.
        let mut due = |key: String, state: &str, ended: bool, hold: Duration| {
            here.insert(key.clone());
            let m = marks.entry(key).or_insert_with(|| Mark {
                state: state.to_string(),
                since: now,
                told: first,
            });
            if m.state != state {
                *m = Mark {
                    state: state.to_string(),
                    since: now,
                    told: false,
                };
            }
            let due = ended && !m.told && now.saturating_duration_since(m.since) >= hold;
            m.told |= due;
            due
        };
        let mut out = Vec::new();
        for t in &l.transfers {
            let ended = matches!(t.state, State::Done | State::Failed);
            let hold = match l.comes_back.contains(&t.id) && t.state == State::Failed {
                true => COMES_BACK,
                false => SETTLE,
            };
            let state = format!("{:?}", t.state);
            if !due(format!("transfer:{}", t.id), &state, ended, hold) || l.queued.contains(&t.id) {
                continue;
            }
            let failed = t.state == State::Failed;
            // Said of the file it belongs with, or going on from another device.
            let elsewhere = [
                crate::transfers::OTHER_HALF,
                crate::remote_sends::TAKEN_OVER,
            ];
            if failed && t.reason.is_some_and(|r| elsewhere.contains(&r)) {
                continue;
            }
            let mut name = last_part(&t.src);
            if let Some(game) = save_of(&t.dest) {
                let key = (host(&t.addr), game.to_string());
                let lately = self
                    .saves
                    .get(&key)
                    .is_some_and(|at| now.saturating_duration_since(*at) < SAME_SAVES);
                if !failed || lately {
                    continue;
                }
                self.saves.insert(key, now);
                name = game.to_string();
            }
            out.push(Told {
                what: if failed {
                    What::TransferFailed
                } else {
                    What::TransferDone
                },
                addr: t.addr.clone(),
                name,
                why: t.error.clone().filter(|_| failed).unwrap_or_default(),
            });
        }
        for i in &l.queue {
            let ended = matches!(i.status, Status::Done | Status::Failed);
            let state = format!("{:?}", i.status);
            if !due(format!("queue:{}", i.id), &state, ended, Duration::ZERO) {
                continue;
            }
            let failed = i.status == Status::Failed;
            let what = match (i.kind, failed) {
                // It got as far as a run, which says how it went.
                (Kind::Install, _) if l.runs.iter().any(|r| is_of(i, r)) => continue,
                (Kind::Install, false) => What::InstallDone,
                (Kind::Install, true) => What::InstallFailed,
                (_, false) => What::TransferDone,
                (_, true) => What::TransferFailed,
            };
            out.push(Told {
                what,
                addr: i.addr.clone(),
                name: i.label.clone(),
                why: i.error.clone().filter(|_| failed).unwrap_or_default(),
            });
        }
        for r in &l.runs {
            let ended = matches!(r.state.as_str(), "done" | "failed");
            if !due(format!("run:{}", r.id), &r.state, ended, Duration::ZERO)
                || r.reason.as_deref() == Some("cancelled")
            {
                continue;
            }
            let failed = r.state == "failed";
            let name = item_of(&l.queue, r)
                .map(|i| i.label.clone())
                .or_else(|| Some(last_part(&r.src)))
                .filter(|n| !n.trim().is_empty())
                .or_else(|| r.title_id.clone())
                .unwrap_or_default();
            out.push(Told {
                what: if failed {
                    What::InstallFailed
                } else {
                    What::InstallDone
                },
                addr: r.addr.clone(),
                name,
                why: r.error.clone().filter(|_| failed).unwrap_or_default(),
            });
        }
        marks.retain(|k, _| here.contains(k));
        self.saves
            .retain(|_, at| now.saturating_duration_since(*at) < SAME_SAVES);
        self.marks = Some(marks);
        out
    }
}

// ---- a PS4 that runs hot ----

/// How often a PS4's temperature is read, and only while someone asked to hear of it.
const HEAT_EVERY: Duration = Duration::from_secs(60);
/// The hottest of the processor's two readings (°C) worth waking someone for. The PS4's fan holds
/// it at 79 by itself (fan.rs): well over that, the fan no longer manages.
const HOT_C: i64 = 88;
/// It has to fall this far before it can be said again.
const COOL_C: i64 = 80;
/// Readings in a row: one spike is not a hot PS4.
const HOT_READINGS: u32 = 3;

#[derive(Default)]
pub(crate) struct Heat {
    pub hot: u32,
    pub said: bool,
}

impl Heat {
    /// Takes a reading (0 or less: none); true when it is time to say so.
    pub fn take(&mut self, c: i64) -> bool {
        if c <= 0 {
            return false;
        }
        if c >= HOT_C {
            self.hot += 1;
        } else {
            self.hot = 0;
        }
        if c <= COOL_C {
            self.said = false;
        }
        let now = self.hot >= HOT_READINGS && !self.said;
        self.said |= now;
        now
    }
}

/// One reading of every saved PS4 that is on. One that rests or is off is asked nothing.
async fn heat_once(st: &AppState, seen: &mut HashMap<String, Heat>) {
    let saved = crate::console_look::saved(st);
    let hosts: BTreeSet<String> = saved.iter().map(|a| host(a)).collect();
    seen.retain(|h, _| hosts.contains(h));
    for addr in saved {
        let key = host(&addr);
        let look = st.looks.look(st, &addr).await;
        let h = seen.entry(key.clone()).or_insert_with(|| Heat {
            hot: 0,
            said: st.alerts.said_hot(&key),
        });
        let Some(c) = look.hottest() else {
            // Readings in a row, and nothing in between.
            h.hot = 0;
            if look.power == crate::console_look::Power::Rest {
                h.said = false;
            }
            note(st, &key, h.said).await;
            continue;
        };
        if h.take(c) {
            st.alerts.tell(What::TooHot, &addr, "", &format!("{c} °C"));
        }
        note(st, &key, h.said).await;
    }
}

/// Keeps whether it was said, for the engine's next start.
async fn note(st: &AppState, host: &str, said: bool) {
    if st.alerts.said_hot(host) != said {
        let (alerts, host) = (st.alerts.clone(), host.to_string());
        let _ = tokio::task::spawn_blocking(move || alerts.note_hot(&host, said)).await;
    }
}

/// Looks after both from now on.
pub(crate) fn start(st: AppState) {
    let ends = st.clone();
    tokio::spawn(async move {
        let mut seen = Ends::default();
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if ends.alerts.any_wanted() {
                look_once(&ends, &mut seen, Instant::now());
            } else {
                seen.forget();
            }
        }
    });
    tokio::spawn(async move {
        let mut seen = HashMap::new();
        loop {
            tokio::time::sleep(HEAT_EVERY).await;
            if st.alerts.wanted(What::TooHot) {
                heat_once(&st, &mut seen).await;
            } else {
                seen.clear();
            }
        }
    });
}

/// One look at the engine's lists.
pub(crate) fn look_once(st: &AppState, seen: &mut Ends, now: Instant) {
    let lists = Lists {
        // The list before which of them are the queue's: one that starts in between is not taken
        // for a person's own.
        transfers: st.transfers.list(),
        queued: st.transfers.queued_ids(),
        comes_back: st.transfers.come_back_ids(),
        // The queue before the runs: an item that ended has its run in the list.
        queue: st.queue.items(),
        runs: crate::install_runs::recent(),
    };
    for t in seen.look(&lists, now) {
        st.alerts.tell(t.what, &t.addr, &t.name, &t.why);
    }
}

#[cfg(test)]
#[path = "alert_watch_tests.rs"]
mod tests;
