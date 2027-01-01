//! A payload that waits for the installs on its PS4: `POST /api/ps4/payloads/send` with
//! `wait_for_install`. It answers with a job at once; the job sends the payload one time when no
//! install of this engine runs or waits its turn on that PS4, or ends without sending it.
//!
//! - It watches the engine's own record of installs and asks the PS4 nothing while it waits, except
//!   whether an install at another address is on the same PS4.
//! - Every check is made again right before the send, the ones that need no PS4 before every connect
//!   to its loader (a loader that is closed for a moment is tried for a while), and the file must still be the one that was
//!   named: another build in its place is not sent.
//! - One waiting payload per PS4 goes at a time, in the order they came.
//! - An install the PS4 stopped answering about may still go on there: the job ends, unsent.
//! - Cancel and the expiry hold until the loader is connected to. A send whose end is not known is never made
//!   again: the job says so.
//! - In memory only: a payload must not go out as a surprise after an engine restart.
//! - Never PS4Upload's helper: nothing replaces a running helper while nobody is looking.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::extract::{Path, State as St};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tokio::time::Instant;

use crate::payloads::{Checked, SendBody, Undelivered};
use crate::{api_err, AppState};

const DEFAULT_WAIT_S: u64 = 60 * 60;
pub(crate) const MAX_WAIT_S: u64 = 12 * 60 * 60;
/// Payloads waiting at once, over all PS4s.
const MAX_WAITING: usize = 8;
/// Ended jobs kept for the lists.
const KEEP_ENDED: usize = 64;
/// How often a waiting job looks at the engine's own record and at the clock.
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });

const INSTALL: &str = "install";
const ANOTHER_SEND: &str = "another_send";
const LOADER: &str = "loader";

const HELPER_NEVER_WAITS: &str =
    "PS4Upload's own helper can't wait for an install: a running helper is never replaced while \
     nobody is looking. Send it yourself once the install has finished.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Sending,
    Sent,
    Failed,
    Cancelled,
    Expired,
    /// The send broke after the loader took the connection.
    Unknown,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            State::Waiting => "waiting",
            State::Sending => "sending",
            State::Sent => "sent",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
            State::Expired => "expired",
            State::Unknown => "unknown",
        }
    }

    /// The state as every job has it.
    fn status(self) -> &'static str {
        match self {
            State::Waiting | State::Sending => "running",
            State::Sent => "done",
            _ => "failed",
        }
    }

    fn over(self) -> bool {
        self.status() != "running"
    }
}

/// How a job ended, other than sent.
struct Ending(State, &'static str, String);

fn failed(reason: &'static str, error: impl Into<String>) -> Ending {
    Ending(State::Failed, reason, error.into())
}

fn unknown(why: &str) -> Ending {
    Ending(
        State::Unknown,
        "outcome_unknown",
        format!(
            "It is not known whether the PS4 runs this payload, and it is not sent again. Check the \
             PS4 before you send it again. ({why})"
        ),
    )
}

fn expired() -> Ending {
    let why = "The PS4 was not free in time, so nothing was sent.";
    Ending(State::Expired, "expired", why.into())
}

struct Job {
    /// Counts up: who came first goes first.
    number: u64,
    state: State,
    waiting_for: Option<&'static str>,
    console: String,
    port: u16,
    payload: String,
    only_if_running: Option<String>,
    started_at_ms: u64,
    expires_at_ms: u64,
    deadline: Instant,
    ended_at_ms: Option<u64>,
    bytes_sent: u64,
    reason: Option<&'static str>,
    error: Option<String>,
}

impl Job {
    /// By the timer or by the clock, whichever comes first: timers stand still while the computer
    /// sleeps, and a clock can be set back.
    fn time_is_up(&self) -> bool {
        Instant::now() >= self.deadline || crate::logs::now_ms() >= self.expires_at_ms
    }

    fn view(&self) -> Value {
        let mut v = json!({
            "status": self.state.status(),
            "state": self.state.word(),
            "console": self.console,
            "port": self.port,
            "payload": self.payload,
            "started_at_ms": self.started_at_ms,
            "expires_at_ms": self.expires_at_ms,
            "bytes_sent": self.bytes_sent,
        });
        if let Some(what) = self.waiting_for.filter(|_| self.state == State::Waiting) {
            v["waiting_for"] = what.into();
        }
        if let Some(title) = &self.only_if_running {
            v["only_if_running"] = title.as_str().into();
        }
        if let Some(at) = self.ended_at_ms {
            v["completed_at_ms"] = at.into();
        }
        if let (Some(reason), Some(error)) = (self.reason, &self.error) {
            v["error_reason"] = reason.into();
            v["error"] = error.as_str().into();
        }
        v
    }
}

/// The waiting payloads and the ones that ended lately.
#[derive(Default)]
pub struct PayloadWaits {
    jobs: Mutex<BTreeMap<String, Job>>,
}

/// What a job does next.
enum Next {
    Over,
    NotItsTurn,
    Go,
}

fn key(id: &str) -> String {
    format!("payload:{id}")
}

/// Under the jobs' lock, so the events keep the order of the changes.
fn publish(id: &str, job: &Job) {
    let v = json!({ "job_id": id, "job": job.view() });
    crate::events::bus().publish("payload", Some(key(id)), v.to_string());
}

/// One spelling per address: the ways to write this computer and an IPv6 address are many.
fn plain(console: &str) -> String {
    let host = ps4upload_ava1::client::host_of(console).to_ascii_lowercase();
    let host = host.trim_matches(['[', ']']).to_string();
    if host == "localhost" {
        return "127.0.0.1".into();
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(ip)) if ip.is_loopback() => "127.0.0.1".into(),
        Ok(ip) => ip.to_canonical().to_string(),
        Err(_) => host,
    }
}

impl PayloadWaits {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Job>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What keeps this computer or phone awake now (id, name): one that is being sent, and one whose
    /// PS4 installs at this moment, as a device that slept would miss the time to send. Not one that
    /// waits for a PS4 that is off.
    pub fn working(&self) -> Vec<(String, String)> {
        let installs = crate::install_runs::running_hosts();
        let at_it = |j: &Job| {
            j.state == State::Sending
                || (j.state == State::Waiting
                    && installs.iter().any(|h| plain(h) == plain(&j.console)))
        };
        let jobs = self.lock();
        let all = jobs.iter().filter(|(_, j)| at_it(j));
        all.map(|(id, j)| (key(id), j.payload.clone())).collect()
    }

    /// The rows of `GET /api/jobs`.
    pub(crate) fn rows(&self, since: Option<u64>) -> Vec<Value> {
        let jobs = self.lock();
        let rows = jobs.iter().filter_map(|(id, j)| {
            let seq = crate::events::bus().key_seq(&key(id));
            crate::jobs::keep(seq, since).then(|| {
                json!({
                    "id": key(id), "source": "payload", "kind": "payload", "addr": j.console,
                    "state": j.state.status(), "done": Value::Null, "total": Value::Null,
                    "error": j.error, "seq": seq, "detail": j.view(),
                })
            })
        });
        rows.collect()
    }

    fn add(&self, id: &str, mut job: Job) -> Option<Value> {
        let mut jobs = self.lock();
        if jobs.values().filter(|j| !j.state.over()).count() >= MAX_WAITING {
            return None;
        }
        let ended = jobs
            .iter()
            .filter_map(|(id, j)| Some((j.ended_at_ms?, id.clone())));
        let mut ended: Vec<_> = ended.collect();
        ended.sort();
        let excess = (ended.len() + 1).saturating_sub(KEEP_ENDED);
        for (_, old) in ended.into_iter().take(excess) {
            jobs.remove(&old);
        }
        job.number = jobs.values().map(|j| j.number + 1).max().unwrap_or(0);
        publish(id, &job);
        let view = job.view();
        jobs.insert(id.to_string(), job);
        Some(view)
    }

    /// Ends a job that is in the state `from`.
    fn end(&self, id: &str, from: State, Ending(state, reason, error): Ending) -> bool {
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(id).filter(|j| j.state == from) else {
            return false;
        };
        ps4upload_core::clog!(
            Info,
            "payload",
            "waiting payload {} for {}: {} ({reason})",
            job.payload,
            job.console,
            state.word()
        );
        (job.state, job.reason, job.error) = (state, Some(reason), Some(error));
        job.ended_at_ms = Some(crate::logs::now_ms());
        publish(id, job);
        true
    }

    fn sent(&self, id: &str, bytes: u64) {
        if let Some(job) = self.lock().get_mut(id) {
            (job.state, job.bytes_sent) = (State::Sent, bytes);
            job.ended_at_ms = Some(crate::logs::now_ms());
            publish(id, job);
        }
    }

    fn waits_for(&self, id: &str, what: &'static str) {
        if let Some(job) = self.lock().get_mut(id) {
            if job.state == State::Waiting && job.waiting_for != Some(what) {
                job.waiting_for = Some(what);
                publish(id, job);
            }
        }
    }

    fn next(&self, id: &str) -> Next {
        let (up, turn) = {
            let jobs = self.lock();
            let Some(job) = jobs.get(id).filter(|j| j.state == State::Waiting) else {
                return Next::Over;
            };
            let before = |j: &Job| {
                !j.state.over() && j.number < job.number && plain(&j.console) == plain(&job.console)
            };
            (job.time_is_up(), !jobs.values().any(before))
        };
        if up {
            self.end(id, State::Waiting, expired());
            Next::Over
        } else if turn {
            Next::Go
        } else {
            Next::NotItsTurn
        }
    }

    /// A connect to the loader failed: nothing is under way, and it can be cancelled again.
    fn back(&self, id: &str) {
        if let Some(job) = self
            .lock()
            .get_mut(id)
            .filter(|j| j.state == State::Sending)
        {
            job.state = State::Waiting;
            job.waiting_for = Some(LOADER);
            publish(id, job);
        }
    }

    /// From here on the job is sent and can't be cancelled. False: it ended, or its time is up.
    fn claim(&self, id: &str) -> bool {
        if !matches!(self.next(id), Next::Go) {
            return false;
        }
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(id).filter(|j| j.state == State::Waiting) else {
            return false;
        };
        job.state = State::Sending;
        publish(id, job);
        true
    }
}

/// What a send that waits asked for.
pub(crate) struct Wait {
    limit: Duration,
    only_if_running: Option<String>,
}

/// None: the send goes now, as ever. The options without `wait_for_install` are refused, not
/// ignored: a payload meant for one game would go whatever runs.
pub(crate) fn asked(b: &SendBody) -> Result<Option<Wait>, String> {
    if !b.wait_for_install {
        return if b.wait_s.is_some() || b.only_if_running.is_some() {
            Err("wait_s and only_if_running go with wait_for_install: true".into())
        } else {
            Ok(None)
        };
    }
    let wait_s = b.wait_s.unwrap_or(DEFAULT_WAIT_S);
    if wait_s == 0 || wait_s > MAX_WAIT_S {
        return Err(format!("wait_s must be from 1 to {MAX_WAIT_S} seconds"));
    }
    let title = b.only_if_running.as_ref();
    let only_if_running = title.map(|t| t.trim().to_ascii_uppercase());
    if only_if_running
        .as_deref()
        .is_some_and(|t| !crate::games::title_id_ok(t))
    {
        return Err("only_if_running must be a title ID, like CUSA00001".into());
    }
    Ok(Some(Wait {
        limit: Duration::from_secs(wait_s),
        only_if_running,
    }))
}

struct Order {
    /// The send as it was asked for: the file is read again when its time has come.
    body: SendBody,
    file_sha: String,
    console: String,
    only_if_running: Option<String>,
    started_at_ms: u64,
}

/// Starts the job of a send that waits: 202 with its id, or why it is not taken.
pub(crate) fn start(st: &AppState, b: &SendBody, p: &Checked, wait: Wait) -> Response {
    if ps4upload_core::payload::is_helper_image(&p.image)
        || crate::one_file::has_room_for_a_helper(&p.image)
    {
        return api_err(
            StatusCode::CONFLICT,
            "helper_never_waits",
            HELPER_NEVER_WAITS,
        );
    }
    // `192.168.1.5:9130`: the loader's port is `port`, and nothing would answer at such an address.
    let host = ps4upload_ava1::client::host_of(&p.addr);
    if p.addr.trim().trim_matches(['[', ']']) != host {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "addr is the PS4's address without a port",
        );
    }
    if p.image.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the payload is empty",
        );
    }
    let Ok(id) = ava1::keys::random_bytes::<16>() else {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "no random number",
        );
    };
    let id = ava1::hex::encode(&id);
    let started_at_ms = crate::logs::now_ms();
    let console = plain(&p.addr);
    let busy = busy_hosts(st).iter().any(|h| plain(h) == console);
    let job = Job {
        number: 0,
        state: State::Waiting,
        waiting_for: busy.then_some(INSTALL),
        console: p.addr.clone(),
        port: p.port,
        payload: p.file_name(),
        only_if_running: wait.only_if_running.clone(),
        started_at_ms,
        expires_at_ms: started_at_ms + wait.limit.as_millis() as u64,
        deadline: Instant::now() + wait.limit,
        ended_at_ms: None,
        bytes_sent: 0,
        reason: None,
        error: None,
    };
    let Some(view) = st.payload_waits.add(&id, job) else {
        return api_err(
            StatusCode::CONFLICT,
            "too_many_waiting",
            "Too many payloads wait already. Cancel one first.",
        );
    };
    let order = Order {
        body: SendBody {
            addr: b.addr.clone(),
            path: b.path.clone(),
            port: b.port,
            raw: b.raw,
            ..SendBody::default()
        },
        file_sha: p.file_sha.clone(),
        console,
        only_if_running: wait.only_if_running,
        started_at_ms,
    };
    tokio::spawn(run(st.clone(), id.clone(), order));
    let answer = json!({ "job_id": id, "sent": false, "job": view });
    (StatusCode::ACCEPTED, Json(answer)).into_response()
}

/// The PS4s an install runs on or is going to, by this engine's own record, as they were written.
fn busy_hosts(st: &AppState) -> BTreeSet<String> {
    let mut all = crate::install_runs::running_hosts();
    all.extend(st.queue.installs_ahead());
    for (host, items) in st.archive_links.installing_on() {
        let paused = |id: &String| {
            let item = st.queue.item(id);
            item.is_some_and(|i| i.status == crate::queue::Status::Paused)
        };
        if !items.iter().any(paused) {
            all.push(host);
        }
    }
    all.into_iter().collect()
}

/// How soon a PS4 that could not be told from this one is asked about again.
const ASK_AGAIN: Duration = Duration::from_secs(60);

/// Which other addresses are this PS4 too: it may have two, or a name.
struct Addresses {
    console: String,
    /// With when it was asked, for one that is not known.
    same: Mutex<HashMap<String, (bool, Option<Instant>)>>,
}

impl Addresses {
    fn known(&self, host: &str) -> Option<bool> {
        if plain(host) == self.console {
            return Some(true);
        }
        let same = self.same.lock().unwrap_or_else(|e| e.into_inner());
        let (is, asked) = same.get(host)?;
        asked.is_none_or(|t| t.elapsed() < ASK_AGAIN).then_some(*is)
    }

    /// Whether one of `hosts` is this PS4. Asks about those nobody has told yet.
    async fn among(&self, st: &AppState, hosts: impl IntoIterator<Item = String>) -> bool {
        for h in hosts {
            let is = match self.known(&h) {
                Some(is) => is,
                None => {
                    let said = crate::console_move::same_ps4(st, &h, &self.console).await;
                    let is = said == Some(true);
                    let asked = said.is_none().then(Instant::now);
                    let mut same = self.same.lock().unwrap_or_else(|e| e.into_inner());
                    same.insert(h, (is, asked));
                    is
                }
            };
            if is {
                return true;
            }
        }
        false
    }

    /// Whether the PS4 is free, as far as it is known without asking anything.
    fn free(&self, st: &AppState) -> bool {
        busy_hosts(st).iter().all(|h| self.known(h) == Some(false))
    }
}

/// A job whose task is gone (it panicked) does not stay running.
struct EndOnDrop(Arc<PayloadWaits>, String);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        let stopped = "The send stopped unexpectedly (see the engine log)";
        let waiting = failed("internal", format!("{stopped}. Nothing was sent."));
        if !self.0.end(&self.1, State::Waiting, waiting) {
            self.0.end(&self.1, State::Sending, unknown(stopped));
        }
    }
}

async fn run(st: AppState, id: String, order: Order) {
    let waits = st.payload_waits.clone();
    let _end = EndOnDrop(waits.clone(), id.clone());
    let addr = order.body.addr.clone().unwrap_or_default();
    let addresses = Arc::new(Addresses {
        console: order.console.clone(),
        same: Mutex::default(),
    });
    let mut first = true;
    loop {
        if !std::mem::take(&mut first) {
            tokio::time::sleep(LOOK).await;
        }
        match waits.next(&id) {
            Next::Over => return,
            Next::NotItsTurn => {
                waits.waits_for(&id, ANOTHER_SEND);
                continue;
            }
            Next::Go => {}
        }
        if addresses.among(&st, busy_hosts(&st)).await {
            waits.waits_for(&id, INSTALL);
            continue;
        }
        let lost = crate::install_runs::lost_since(order.started_at_ms);
        if addresses.among(&st, lost).await {
            let why = "The PS4 stopped answering about its install, which may still go on, so \
                       nothing was sent. Look at the PS4.";
            waits.end(&id, State::Waiting, failed("install_lost", why));
            return;
        }
        // A request that changes something there runs: an install may be about to begin in it.
        if crate::audit::changes(&addr) > 0 {
            waits.waits_for(&id, LOADER);
            continue;
        }
        let Some(_slot) = st.sending.take(&addr) else {
            waits.waits_for(&id, LOADER);
            continue;
        };
        let payload = match ready(&st, &order).await {
            Ok(p) => p,
            Err(e) => {
                waits.end(&id, State::Waiting, e);
                return;
            }
        };
        // For whoever looks whether something changes on that PS4, as a send of its own request is.
        let _changing = crate::audit::Changing::begin([addr.clone()]);
        let gate = ps4upload_core::payload::Gate {
            take: {
                let (st, waits, id) = (st.clone(), waits.clone(), id.clone());
                let (addr, addresses) = (addr.clone(), addresses.clone());
                // (One change is this send.)
                Arc::new(move || {
                    addresses.free(&st) && crate::audit::changes(&addr) <= 1 && waits.claim(&id)
                })
            },
            give_back: {
                let (waits, id) = (waits.clone(), id.clone());
                Arc::new(move || waits.back(&id))
            },
        };
        let pass = crate::helper_send::Pass::new(false, false);
        match crate::payloads::deliver(&st, payload, pass, Some(gate)).await {
            Ok(sent) => waits.sent(&id, sent.bytes),
            Err(Undelivered::Failed(e)) if ps4upload_core::payload::was_held(&e) => continue,
            Err(e) => {
                // Only from the connect on may anything have been sent.
                if !waits.end(&id, State::Sending, unknown(&said(&e))) {
                    waits.end(&id, State::Waiting, ending(e));
                }
            }
        }
        return;
    }
}

fn said(e: &Undelivered) -> String {
    match e {
        Undelivered::Refused(r) => format!("HTTP {}", r.status()),
        Undelivered::Failed(e) | Undelivered::Internal(e) => e.clone(),
    }
}

/// Of a send that never reached the loader.
fn ending(e: Undelivered) -> Ending {
    let why = said(&e);
    match e {
        Undelivered::Refused(_) => failed(
            "send_refused",
            format!("This is not a PS4 that takes a payload now, so nothing was sent. ({why})"),
        ),
        Undelivered::Failed(_) => failed(
            "loader_unreachable",
            format!("The PS4's loader did not answer, so nothing was sent. ({why})"),
        ),
        Undelivered::Internal(_) => failed("internal", format!("{why}. Nothing was sent.")),
    }
}

/// Every check again, and the payload to send.
async fn ready(st: &AppState, order: &Order) -> Result<Checked, Ending> {
    let addr = order.body.addr.clone().unwrap_or_default();
    if crate::falls_asleep::resting(&addr).await {
        let why = "The PS4 is in rest mode, so nothing was sent.";
        return Err(failed("console_resting", why));
    }
    let p = crate::payloads::checked(st, &order.body).await;
    let p = p.map_err(|r| {
        failed(
            "payload_unreadable",
            format!("The payload can't be sent any more (HTTP {}): its file is gone, or the PS4 is only \
                     reached from away. Nothing was sent.", r.status()),
        )
    })?;
    if p.file_sha != order.file_sha {
        let why =
            "The file is not the one it was when the send was asked for, so nothing was sent.";
        return Err(failed("payload_changed", why));
    }
    if let Some(title) = &order.only_if_running {
        let running = match &st.client {
            Some(c) => crate::console_tools::running_titles(st, c, &addr)
                .await
                .map_err(|e| ps4upload_ava1::classify(&e).message),
            None => Err("no connection to the helper".into()),
        };
        let running = running.map_err(|why| {
            failed(
                "running_game_unknown",
                format!("The PS4 did not say which game runs, so nothing was sent. ({why})"),
            )
        })?;
        if !running.contains(title) {
            return Err(Ending(
                State::Cancelled,
                "game_not_running",
                format!("{title} is not the running game, so nothing was sent."),
            ));
        }
    }
    Ok(p)
}

/// `GET /api/ps4/payloads/waiting` → `{jobs: [{job_id, job}]}`: the payloads that wait for an
/// install, and the ones that ended lately (kept until the engine stops), the oldest first.
pub async fn list(St(st): St<AppState>) -> Response {
    let jobs = st.payload_waits.lock();
    let mut all: Vec<_> = jobs.iter().collect();
    all.sort_by_key(|(_, j)| (j.started_at_ms, j.number));
    let all: Vec<_> = all
        .into_iter()
        .map(|(id, j)| json!({ "job_id": id, "job": j.view() }))
        .collect();
    Json(json!({ "jobs": all })).into_response()
}

fn no_such_job() -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        "no such waiting payload",
    )
}

/// `GET /api/ps4/payloads/waiting/{id}` → `{job_id, job}`. `job.state`: `waiting` (with
/// `waiting_for`: `install`, `another_send` or `loader`), `sending`, `sent`, `failed`, `cancelled`,
/// `expired`, or `unknown` (the send broke midway: look at the PS4 before sending it again). Only
/// `sent` means sent. `status` is the same as `running`, `done` or `failed`.
pub async fn get(St(st): St<AppState>, Path(id): Path<String>) -> Response {
    let job = st.payload_waits.lock().get(&id).map(Job::view);
    match job {
        Some(job) => Json(json!({ "job_id": id, "job": job })).into_response(),
        None => no_such_job(),
    }
}

/// `POST /api/ps4/payloads/waiting/{id}/cancel` → `{ok, cancelled, job}`: ends a payload that still
/// waits. `cancelled` is false when it is being sent or is over.
pub async fn cancel(St(st): St<AppState>, Path(id): Path<String>) -> Response {
    let why = "Cancelled before it was sent.".to_string();
    let ending = Ending(State::Cancelled, "cancelled", why);
    let cancelled = st.payload_waits.end(&id, State::Waiting, ending);
    let job = st.payload_waits.lock().get(&id).map(Job::view);
    match job {
        Some(job) => {
            Json(json!({ "ok": true, "cancelled": cancelled, "job": job })).into_response()
        }
        None => no_such_job(),
    }
}
