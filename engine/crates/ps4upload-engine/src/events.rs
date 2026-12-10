//! The engine's one event feed: what `GET /api/events` serves (Server-Sent Events). Every event
//! gets a number (the SSE `id:`) and stays in a ring of the last [`RING_CAP`], so a client that
//! reconnects with `Last-Event-ID` gets what it missed. A client that fell too far behind (or
//! names an event this engine never sent, after a restart) gets a `resync` event first, and
//! fetches the lists again instead of guessing.
//!
//! Named events: `transfers` (one transfer, as `GET /api/transfers` shows it), `jobs` (a scan
//! of a PS4 folder), `queue` (one queue item), `install` (an install started or ended), `op` (a
//! long request answered with an `op_id`), `notification` (a scheduled task ended, and other
//! notices), `share` (a step of sharing with a friend), `audit` (a change made through the API) and `resync`.
//!
//! A transfer or a queue item ticks several times a second: the ring keeps only the newest event
//! of each (its `key`), so the ticks never push out the events a reconnecting client came for.
//! What ends up in the event journal (`event_journal.rs`) is the state changes, not the ticks.

use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::event_journal::{self, JournalLine};
use crate::AppState;

/// How many events a reconnecting client can catch up on.
pub const RING_CAP: usize = 1000;
/// Live subscribers may fall this far behind before they get a `resync`.
const CHANNEL_CAP: usize = 2048;
/// Keys remembered for `/api/jobs?since_seq=`.
const KEY_SEQS_CAP: usize = 2048;
/// How often the watcher looks at transfers, the queue and scans for changes.
pub const WATCH_EVERY: Duration = Duration::from_millis(500);

/// One published event.
#[derive(Debug)]
pub struct BusEvent {
    pub seq: u64,
    /// The SSE event name.
    pub kind: &'static str,
    pub data: String,
    /// The thing it is about (`transfer:<id>`): a newer event of the same key replaces it in the
    /// ring.
    key: Option<String>,
}

impl BusEvent {
    fn to_sse(&self) -> Event {
        Event::default()
            .id(self.seq.to_string())
            .event(self.kind)
            .data(&self.data)
    }
}

struct Ring {
    next_seq: u64,
    /// The newest number that fell off the end of the ring (a replaced tick is not a loss).
    lost_through: u64,
    events: VecDeque<Arc<BusEvent>>,
}

pub struct EventBus {
    ring: Mutex<Ring>,
    tx: broadcast::Sender<Arc<BusEvent>>,
    cap: usize,
    key_seqs: Mutex<HashMap<String, u64>>,
}

/// What a new subscriber starts from.
pub struct Subscription {
    /// Events numbered after the client's `Last-Event-ID`, oldest first.
    pub backlog: Vec<Arc<BusEvent>>,
    /// Events the client asked for that the ring no longer has (`Some(0)`: it named an event
    /// this engine never sent, so it should fetch again too).
    pub missed: Option<u64>,
    pub rx: broadcast::Receiver<Arc<BusEvent>>,
}

/// Numbers keep rising across restarts (the first is the start time in seconds times 2^20), so a
/// `Last-Event-ID` from before a restart is always older than the ring: the client missed
/// everything since, which is the truth. Under 2^53, so JavaScript reads it exactly.
fn first_seq() -> u64 {
    (crate::logs::now_ms() / 1000).max(1) << 20
}

impl EventBus {
    pub fn new(cap: usize, first: u64) -> Self {
        let (tx, _) = broadcast::channel(CHANNEL_CAP);
        EventBus {
            ring: Mutex::new(Ring {
                next_seq: first,
                lost_through: first.saturating_sub(1),
                events: VecDeque::with_capacity(cap.min(RING_CAP)),
            }),
            tx,
            cap,
            key_seqs: Mutex::new(HashMap::new()),
        }
    }

    /// Publishes an event. The lock makes the ring's order and the live order the same.
    pub fn publish(&self, kind: &'static str, key: Option<String>, data: String) -> u64 {
        let mut ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let seq = ring.next_seq;
        ring.next_seq += 1;
        if let Some(k) = &key {
            ring.events.retain(|e| e.key.as_ref() != Some(k));
        }
        let ev = Arc::new(BusEvent {
            seq,
            kind,
            data,
            key: key.clone(),
        });
        if ring.events.len() >= self.cap {
            if let Some(gone) = ring.events.pop_front() {
                ring.lost_through = ring.lost_through.max(gone.seq);
            }
        }
        ring.events.push_back(ev.clone());
        let _ = self.tx.send(ev);
        drop(ring);
        if let Some(k) = key {
            self.note_key(k, seq);
        }
        seq
    }

    /// A subscriber from now on, plus what it missed after `last` (a client that names no last
    /// event starts live).
    pub fn subscribe(&self, last: Option<u64>) -> Subscription {
        let ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let rx = self.tx.subscribe();
        let Some(last) = last else {
            return Subscription {
                backlog: Vec::new(),
                missed: None,
                rx,
            };
        };
        let backlog = ring
            .events
            .iter()
            .filter(|e| e.seq > last)
            .cloned()
            .collect();
        let missed = if last >= ring.next_seq {
            Some(0)
        } else if last < ring.lost_through {
            Some(ring.lost_through - last)
        } else {
            None
        };
        Subscription {
            backlog,
            missed,
            rx,
        }
    }

    /// The number of the newest event (the one before the first when none was sent yet).
    pub fn last_seq(&self) -> u64 {
        self.ring
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_seq
            .saturating_sub(1)
    }

    fn note_key(&self, key: String, seq: u64) {
        let mut g = self.key_seqs.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() >= KEY_SEQS_CAP && !g.contains_key(&key) {
            // The older half: long gone from every list.
            let mut seqs: Vec<u64> = g.values().copied().collect();
            seqs.sort_unstable();
            let cut = seqs[seqs.len() / 2];
            g.retain(|_, s| *s >= cut);
        }
        g.insert(key, seq);
    }

    /// The number of the newest event about `key` (0: none yet).
    pub fn key_seq(&self, key: &str) -> u64 {
        self.key_seqs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .copied()
            .unwrap_or(0)
    }
}

/// The process's bus.
pub fn bus() -> &'static EventBus {
    static BUS: OnceLock<EventBus> = OnceLock::new();
    BUS.get_or_init(|| EventBus::new(RING_CAP, first_seq()))
}

/// Publishes a named event with a JSON body, and writes `line` to the journal when given. The
/// journal line gets the event's number.
pub fn emit(
    kind: &'static str,
    key: Option<String>,
    data: &Value,
    line: Option<JournalLine>,
) -> u64 {
    let seq = bus().publish(kind, key, data.to_string());
    if let Some(mut l) = line {
        l.seq = Some(seq);
        event_journal::record(l);
    }
    seq
}

/// A notice for whoever is watching (`notification`), kept in the journal too.
pub fn notify(level: &'static str, code: &str, console: Option<&str>, msg: &str) -> u64 {
    let data = json!({ "level": level, "code": code, "console": console, "message": msg });
    emit(
        "notification",
        None,
        &data,
        Some(JournalLine::new("notification", level, code, console, msg)),
    )
}

/// A change made through the API (the audit log's entry): an `audit` event and a journal line.
pub fn audit(e: &crate::audit::Entry) {
    let level = if e.status >= 400 { "warn" } else { "info" };
    let msg = format!("{} {} -> {} (by {})", e.method, e.path, e.status, e.via);
    emit(
        "audit",
        None,
        &serde_json::to_value(e).unwrap_or(Value::Null),
        Some(JournalLine::new(
            "audit",
            level,
            "api_change",
            e.addr.as_deref(),
            &msg,
        )),
    );
}

/// An install's step: an `install` event (`{phase, addr, ok, message, ...data}`) and a journal
/// line.
pub fn install(phase: &str, addr: &str, ok: bool, msg: &str, mut data: Value) -> u64 {
    if !data.is_object() {
        data = json!({});
    }
    if let Some(o) = data.as_object_mut() {
        o.insert("phase".into(), json!(phase));
        o.insert("addr".into(), json!(addr));
        o.insert("ok".into(), json!(ok));
        o.insert("message".into(), json!(msg));
    }
    let level = if ok { "info" } else { "warn" };
    emit(
        "install",
        None,
        &data,
        Some(JournalLine::new(
            "install",
            level,
            &format!("install_{phase}"),
            Some(addr),
            msg,
        )),
    )
}

fn resync_body(dropped: u64) -> String {
    json!({ "resync": true, "dropped": dropped }).to_string()
}

fn resync_event(dropped: u64) -> Event {
    Event::default().event("resync").data(resync_body(dropped))
}

/// The SSE items for a subscription: `resync` first when events are gone, the backlog, then live.
pub fn event_stream(sub: Subscription) -> impl Stream<Item = Result<Event, Infallible>> {
    let head: Vec<Result<Event, Infallible>> = sub
        .missed
        .map(resync_event)
        .into_iter()
        .chain(sub.backlog.iter().map(|e| e.to_sse()))
        .map(Ok)
        .collect();
    let live = stream::unfold(sub.rx, |mut rx| async move {
        let ev = match rx.recv().await {
            Ok(ev) => ev.to_sse(),
            // Live events were dropped under this client: it fetches again instead of guessing.
            Err(broadcast::error::RecvError::Lagged(n)) => resync_event(n),
            Err(broadcast::error::RecvError::Closed) => return None,
        };
        Some((Ok(ev), rx))
    });
    stream::iter(head).chain(live)
}

/// `GET /api/events` — Server-Sent Events: transfers, jobs, queue, install, op, notification,
/// audit. Send `Last-Event-ID` (or `?last_event_id=`) to get what the ring still has after it.
pub async fn events_handler(
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<EventsQuery>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let last = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .or(q.last_event_id);
    Sse::new(event_stream(bus().subscribe(last))).keep_alive(KeepAlive::default())
}

#[derive(serde::Deserialize)]
pub struct EventsQuery {
    /// The same as the `Last-Event-ID` header, for a client that cannot set headers.
    pub last_event_id: Option<u64>,
}

/// What the watcher saw last: a fingerprint per transfer, queue item and scan.
#[derive(Default)]
pub struct Seen {
    marks: HashMap<String, (String, String)>,
}

impl Seen {
    /// `(changed, state changed)` for `key` now at `state` with `mark` (its figures).
    fn see(&mut self, key: &str, state: &str, mark: String) -> (bool, bool) {
        match self.marks.get_mut(key) {
            Some((s, m)) => {
                let state_changed = s != state;
                let changed = state_changed || *m != mark;
                *s = state.to_string();
                *m = mark;
                (changed, state_changed)
            }
            None => {
                self.marks
                    .insert(key.to_string(), (state.to_string(), mark));
                (true, true)
            }
        }
    }

    fn keep_only(&mut self, keys: &std::collections::HashSet<String>) {
        self.marks.retain(|k, _| keys.contains(k));
    }
}

fn str_of(v: &Value, field: &str) -> String {
    v.get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One look at transfers, the queue and the folder scans: an event for each that changed, and a
/// journal line for each whose state changed.
pub fn watch_once(st: &AppState, seen: &mut Seen) {
    let mut keys = std::collections::HashSet::new();
    for v in st.transfers.list() {
        let data = serde_json::to_value(&v).unwrap_or(Value::Null);
        let key = format!("transfer:{}", v.id);
        let state = str_of(&data, "state");
        let mark = format!(
            "{}/{}/{}/{:?}",
            v.bytes_done, v.files_done, v.stalled, v.paused_by
        );
        keys.insert(key.clone());
        let (changed, state_changed) = seen.see(&key, &state, mark);
        if changed {
            let line = state_changed.then(|| {
                let level = if state == "failed" { "warn" } else { "info" };
                let msg = match &v.error {
                    Some(e) => format!("{} -> {}: {state} ({e})", v.src, v.dest),
                    None => format!("{} -> {}: {state}", v.src, v.dest),
                };
                JournalLine::new(
                    "transfers",
                    level,
                    &format!("transfer_{state}"),
                    Some(&v.addr),
                    &msg,
                )
                .with_id(&v.id)
            });
            emit("transfers", Some(key), &data, line);
        }
    }
    for item in st.queue.items() {
        let data = serde_json::to_value(&item).unwrap_or(Value::Null);
        let key = format!("queue:{}", item.id);
        let state = str_of(&data, "status");
        let mark = format!(
            "{}/{}/{}",
            item.phase.as_deref().unwrap_or_default(),
            item.progress
                .as_ref()
                .map(Value::to_string)
                .unwrap_or_default(),
            item.runs
        );
        keys.insert(key.clone());
        let (changed, state_changed) = seen.see(&key, &state, mark);
        if changed {
            let line = state_changed.then(|| {
                let level = if state == "failed" { "warn" } else { "info" };
                let msg = match &item.error {
                    Some(e) => format!("{}: {state} ({e})", item.label),
                    None => format!("{}: {state}", item.label),
                };
                JournalLine::new(
                    "queue",
                    level,
                    &format!("queue_{state}"),
                    Some(&item.addr),
                    &msg,
                )
                .with_id(&item.id)
            });
            emit("queue", Some(key), &data, line);
        }
    }
    for scan in st.scans.all() {
        let data = scan.summary();
        let key = format!("scan:{}", scan.id);
        let state = str_of(&data, "state");
        let mark = format!("{}/{}", data["files"], data["bytes"]);
        keys.insert(key.clone());
        let (changed, state_changed) = seen.see(&key, &state, mark);
        if changed {
            let line = (state_changed && state != "running").then(|| {
                JournalLine::new(
                    "jobs",
                    if state == "failed" { "warn" } else { "info" },
                    &format!("scan_{state}"),
                    Some(&scan.addr),
                    &format!("{} of {}: {state}", scan.kind, scan.path),
                )
                .with_id(&scan.id)
            });
            emit("jobs", Some(key), &data, line);
        }
    }
    seen.keep_only(&keys);
}

/// Starts the watcher (once per process: the bus is the process's).
pub fn start_watcher(st: AppState) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    tokio::spawn(async move {
        let mut seen = Seen::default();
        let mut tick = tokio::time::interval(WATCH_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            watch_once(&st, &mut seen);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_of_one_thing_do_not_push_other_events_out_of_the_replay() {
        let bus = EventBus::new(4, 100);
        let first = bus.publish("queue", None, "{\"n\":1}".into());
        for tick in 0..50 {
            bus.publish(
                "transfers",
                Some("transfer:t".into()),
                format!("{{\"tick\":{tick}}}"),
            );
        }
        let sub = bus.subscribe(Some(first - 1));
        assert_eq!(sub.missed, None, "a replaced tick is not a loss");
        assert_eq!(sub.backlog.len(), 2);
        assert_eq!(sub.backlog[0].kind, "queue");
        assert!(sub.backlog[1].data.contains("\"tick\":49"));
        assert_eq!(bus.key_seq("transfer:t"), bus.last_seq());
        assert_eq!(bus.key_seq("nope"), 0);
    }

    #[test]
    fn a_client_too_far_behind_is_told_to_resync() {
        let bus = EventBus::new(3, 10);
        for n in 0..10 {
            bus.publish("notification", None, format!("{n}"));
        }
        // 10..=19 were sent; the ring holds 17, 18, 19.
        let sub = bus.subscribe(Some(12));
        assert_eq!(sub.missed, Some(4));
        assert_eq!(sub.backlog.len(), 3);
        let up_to_date = bus.subscribe(Some(19));
        assert_eq!(up_to_date.missed, None);
        assert!(up_to_date.backlog.is_empty());
        // A number this engine never sent (from before a restart, say).
        assert_eq!(bus.subscribe(Some(1_000)).missed, Some(0));
        // No Last-Event-ID: live only.
        let live = bus.subscribe(None);
        assert!(live.backlog.is_empty() && live.missed.is_none());
    }

    #[tokio::test]
    async fn the_stream_replays_then_goes_live() {
        let bus = EventBus::new(10, 1);
        bus.publish("queue", None, "a".into());
        bus.publish("install", None, "b".into());
        let sub = bus.subscribe(Some(1));
        let mut s = Box::pin(event_stream(sub));
        bus.publish("op", None, "c".into());
        let mut got = Vec::new();
        for _ in 0..2 {
            got.push(s.next().await.unwrap().unwrap());
        }
        // `Event` has no getters: its text form is what a client reads.
        let text: String = got.iter().map(|e| format!("{e:?}")).collect();
        assert!(text.contains("install") && text.contains("op"), "{text}");
    }

    #[test]
    fn the_watcher_sees_changes_and_state_changes() {
        let mut seen = Seen::default();
        assert_eq!(seen.see("k", "running", "1".into()), (true, true));
        assert_eq!(seen.see("k", "running", "1".into()), (false, false));
        assert_eq!(seen.see("k", "running", "2".into()), (true, false));
        assert_eq!(seen.see("k", "done", "2".into()), (true, true));
        seen.keep_only(&Default::default());
        assert_eq!(seen.see("k", "done", "2".into()), (true, true));
    }
}
