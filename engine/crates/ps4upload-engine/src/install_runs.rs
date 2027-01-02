//! An install, step by step: **resolve** (what the package is), **deliver** (the PS4 can get it:
//! the package server runs and the PS4 reaches it, or the file is already on the PS4),
//! **install** (the PS4's installer has it, until all of it is in) and **verify** (the game's
//! folder is there afterwards). Every install the engine starts (`/api/ps4/install`,
//! `/api/ps4/install/stream`) is a run: its steps go out as `install` events, and its end is
//! kept per PS4 in `<data>/install-history/<console>.jsonl` (`GET /api/ps4/install/history`).
//!
//! The reach check (`GET /api/ps4/install/reach`, and the deliver step of every stream install):
//! the engine connects to its own package server at the address it gives the PS4, then asks the
//! helper to connect to it from the PS4 (`net.reach`). A PS4 that cannot reach it (a firewall on
//! this computer, usually) fails the install at once with the reason, before the PS4's installer
//! is handed a link it would wait on. A computer on the PS4's network twice (a cable and Wi-Fi)
//! has its other addresses tried first: a firewall may block only one of them. A helper without `net.reach` never blocks an install.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{api_err, AppState};

pub const PHASES: [&str; 4] = ["resolve", "deliver", "install", "verify"];
/// Runs kept in memory (running and just ended).
const KEEP_RUNS: usize = 64;
/// A history file past this keeps its newest half.
pub const HISTORY_MAX: u64 = 1 << 20;
/// How long the follower waits between looks at a running install, at most.
const POLL_MAX: Duration = Duration::from_secs(3);
/// Looks that fail in a row before the install counts as lost.
const MAX_POLL_FAILURES: u32 = 40;
/// The longest an install is followed.
const FOLLOW_MAX: Duration = Duration::from_secs(12 * 3600);
/// The PS4's connect to the package server may take this long.
pub const REACH_TIMEOUT_MS: u32 = 4000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Phase {
    pub name: String,
    /// `running`, `done`, `failed` or `skipped`.
    pub state: String,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One install, as the history keeps it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Run {
    pub id: String,
    pub addr: String,
    /// `console` (a package already on the PS4), `stream` (this computer), `remote` (a saved
    /// network source), `ps4` (installed on another PS4) or `link` (an http(s) link the PS4
    /// downloads itself).
    pub source: String,
    pub src: String,
    /// `running`, `done` or `failed`.
    pub state: String,
    /// The step it is at, or ended at.
    pub phase: String,
    pub phases: Vec<Phase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    /// `nexhen`: the PS4's own installer could not be used, so nexHEN's did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// `PS4GD` (game), `PS4AC` / `PS4AL` (add-on), `PS4DP` (patch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default)]
    pub patch: bool,
    /// The PS4 installer's task number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// The link the PS4 was given (stream and link installs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<Value>,
    /// The folder the verify step found the content in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The PS4's own code, when it refused or failed (`0x80990088`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ps4_code: Option<String>,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
}

fn runs() -> &'static Mutex<VecDeque<Arc<Mutex<Run>>>> {
    static RUNS: OnceLock<Mutex<VecDeque<Arc<Mutex<Run>>>>> = OnceLock::new();
    RUNS.get_or_init(Default::default)
}

/// The file in the data folder that keeps the installs being followed.
const RUNNING_FILE: &str = "install-running.json";

/// Writes down the installs the PS4s have in hand, for [`go_on`].
fn save_running(data_dir: Option<&Path>) {
    static SAVING: Mutex<()> = Mutex::new(());
    let Some(dir) = data_dir else { return };
    let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let rows: Vec<Run> = runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .filter(|r| r.state == "running" && r.task.is_some())
        .collect();
    let bytes = serde_json::to_vec(&rows).unwrap_or_default();
    if let Err(e) = crate::settings_store::write_atomic(&dir.join(RUNNING_FILE), &bytes) {
        ps4upload_core::clog!(Warn, "install", "cannot keep the running installs: {e}");
    }
}

/// Follows again the installs an earlier engine left in a PS4's hands.
pub fn go_on(st: &AppState) {
    let Some(dir) = &st.data_dir else { return };
    let rows: Vec<Run> = std::fs::read(dir.join(RUNNING_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    for r in rows.into_iter().filter(|r| r.task.is_some()) {
        ps4upload_core::clog!(Info, "install", "{}: following it again", r.id);
        let run = Arc::new(Mutex::new(r));
        runs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(run.clone());
        follow(
            st.clone(),
            RunHandle {
                run,
                data_dir: st.data_dir.clone(),
                turn: None,
            },
        );
    }
}

/// The runs in memory, the oldest first: those that run, and the last ones that ended.
pub(crate) fn recent() -> Vec<Run> {
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .collect()
}

/// Whether an install the engine follows runs on `host` (lower case).
pub fn running_on(host: &str) -> bool {
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|r| {
            let r = r.lock().unwrap_or_else(|e| e.into_inner());
            r.state == "running"
                && ps4upload_ava1::client::host_of(&r.addr).eq_ignore_ascii_case(host)
        })
}

/// The PS4s an install the engine follows runs on, as they were written.
pub(crate) fn running_hosts() -> Vec<String> {
    let all = recent().into_iter().filter(|r| r.state == "running");
    all.map(|r| ps4upload_ava1::client::host_of(&r.addr))
        .collect()
}

/// The PS4s that stopped answering about an install since `since_ms`: it may still go on there.
pub(crate) fn lost_since(since_ms: u64) -> Vec<String> {
    let lost = recent().into_iter().filter(|r| {
        r.reason.as_deref() == Some("install_lost")
            && r.finished_at_ms.is_some_and(|at| at >= since_ms)
    });
    lost.map(|r| ps4upload_ava1::client::host_of(&r.addr))
        .collect()
}

/// What the installs the engine follows on `host` (lower case) install: each package's path or
/// link.
pub fn running_sources(host: &str) -> Vec<String> {
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter_map(|r| {
            let r = r.lock().unwrap_or_else(|e| e.into_inner());
            (r.state == "running"
                && ps4upload_ava1::client::host_of(&r.addr).eq_ignore_ascii_case(host))
            .then(|| r.src.clone())
        })
        .collect()
}

/// Whether the install that was given the link `url` is over for good. Not one the PS4 stopped
/// answering about: it may be in rest mode, and go on. False when the engine knows of none.
pub fn over(url: &str) -> bool {
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|r| {
            let r = r.lock().unwrap_or_else(|e| e.into_inner());
            r.url.as_deref() == Some(url)
                && (r.state == "done"
                    || (r.state == "failed" && r.reason.as_deref() != Some("install_lost")))
        })
}

/// The link the running install `task` on `addr` was given.
pub(crate) fn url_of(addr: &str, task: i64) -> Option<String> {
    let host = ps4upload_ava1::client::host_of(addr);
    let task = task.to_string();
    let runs = runs().lock().unwrap_or_else(|e| e.into_inner());
    runs.iter().rev().find_map(|r| {
        let r = r.lock().unwrap_or_else(|e| e.into_inner());
        (r.state == "running"
            && r.task.as_deref() == Some(task.as_str())
            && ps4upload_ava1::client::host_of(&r.addr).eq_ignore_ascii_case(&host))
        .then(|| r.url.clone())
        .flatten()
    })
}

/// The packages on the PS4 `host` (lower case) that an install the engine follows reads now:
/// their paths on the PS4.
pub fn installing_from(host: &str) -> Vec<String> {
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter_map(|r| {
            let r = r.lock().unwrap_or_else(|e| e.into_inner());
            (r.state == "running"
                && r.source == "console"
                && ps4upload_ava1::client::host_of(&r.addr).eq_ignore_ascii_case(host))
            .then(|| r.src.clone())
        })
        .collect()
}

/// Drops the runs past [`KEEP_RUNS`], those that ended first: by their end, as the install that
/// took hours ended last. Running ones stay.
fn forget_old(runs: &mut VecDeque<Arc<Mutex<Run>>>) {
    while runs.len() > KEEP_RUNS {
        let first = runs
            .iter()
            .enumerate()
            .filter_map(|(at, r)| {
                let r = r.lock().unwrap_or_else(|e| e.into_inner());
                (r.state != "running").then(|| (r.finished_at_ms.unwrap_or(0), at))
            })
            .min();
        let Some((_, at)) = first else { break };
        runs.remove(at);
    }
}

/// A run being made: what the install routes hold.
#[derive(Clone)]
pub struct RunHandle {
    run: Arc<Mutex<Run>>,
    data_dir: Option<PathBuf>,
    /// This engine's turn to install there, kept until the run's last handle goes.
    turn: Option<Arc<crate::mesh_api::InstallLock>>,
}

fn now() -> u64 {
    crate::logs::now_ms()
}

impl RunHandle {
    /// A new run, at its first step.
    pub fn begin(st: &AppState, addr: &str, source: &str, src: &str) -> RunHandle {
        let mut id = [0u8; 8];
        if getrandom::fill(&mut id).is_err() {
            id = now().to_le_bytes();
        }
        let run = Run {
            id: format!("inst-{}", ava1::hex::encode(&id)),
            addr: addr.to_string(),
            source: source.to_string(),
            src: src.to_string(),
            state: "running".into(),
            started_at_ms: now(),
            ..Run::default()
        };
        let run = Arc::new(Mutex::new(run));
        {
            let mut g = runs().lock().unwrap_or_else(|e| e.into_inner());
            g.push_back(run.clone());
            forget_old(&mut g);
        }
        let h = RunHandle {
            run,
            data_dir: st.data_dir.clone(),
            turn: None,
        };
        h.phase("resolve");
        h
    }

    /// Holds this engine's turn to install until the run ends.
    pub(crate) fn holding(mut self, turn: Option<Arc<crate::mesh_api::InstallLock>>) -> RunHandle {
        self.turn = turn;
        self
    }

    pub fn id(&self) -> String {
        self.snapshot().id
    }

    pub fn snapshot(&self) -> Run {
        self.run.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update(&self, f: impl FnOnce(&mut Run)) {
        f(&mut self.run.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// Ends the step running now as done and starts `name`.
    pub fn phase(&self, name: &str) {
        self.next(name, "running", None);
    }

    /// Marks `name` skipped (nothing to do there), after ending the step running now.
    pub fn skip(&self, name: &str, why: &str) {
        self.next(name, "skipped", Some(why));
    }

    fn next(&self, name: &str, state: &str, msg: Option<&str>) {
        let t = now();
        let snap = {
            let mut r = self.run.lock().unwrap_or_else(|e| e.into_inner());
            for p in r.phases.iter_mut().filter(|p| p.state == "running") {
                p.state = "done".into();
                p.ended_at_ms = Some(t);
            }
            r.phases.push(Phase {
                name: name.into(),
                state: state.into(),
                started_at_ms: t,
                ended_at_ms: (state != "running").then_some(t),
                message: msg.map(str::to_string),
            });
            r.phase = name.into();
            r.clone()
        };
        emit(&snap, true, msg.unwrap_or(name));
    }

    /// The run failed at the step it is at.
    pub fn fail(&self, reason: &str, msg: &str, ps4_code: Option<String>) {
        let t = now();
        let snap = {
            let mut r = self.run.lock().unwrap_or_else(|e| e.into_inner());
            if r.state != "running" {
                return;
            }
            for p in r.phases.iter_mut().filter(|p| p.state == "running") {
                p.state = "failed".into();
                p.ended_at_ms = Some(t);
                p.message = Some(msg.into());
            }
            r.state = "failed".into();
            r.reason = Some(reason.into());
            r.error = Some(msg.into());
            r.ps4_code = ps4_code;
            r.finished_at_ms = Some(t);
            r.clone()
        };
        emit(&snap, false, msg);
        self.keep(&snap);
    }

    /// The run ended well.
    pub fn finish(&self, msg: &str) {
        let t = now();
        let snap = {
            let mut r = self.run.lock().unwrap_or_else(|e| e.into_inner());
            if r.state != "running" {
                return;
            }
            for p in r.phases.iter_mut().filter(|p| p.state == "running") {
                p.state = "done".into();
                p.ended_at_ms = Some(t);
            }
            r.state = "done".into();
            r.finished_at_ms = Some(t);
            r.clone()
        };
        emit(&snap, true, msg);
        self.keep(&snap);
    }

    /// Fails the run from a route's error answer (its `reason`, `error`, `code`), and gives the
    /// answer back unchanged.
    pub async fn fail_from(&self, resp: Response) -> Response {
        let status = resp.status();
        let (parts, body) = resp.into_parts();
        let bytes = axum::body::to_bytes(body, 1 << 20)
            .await
            .unwrap_or_default();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let reason = v["reason"].as_str().unwrap_or("internal").to_string();
        let msg = v["error"]
            .as_str()
            .map_or_else(|| format!("the engine answered {status}"), str::to_string);
        let code = crate::queue::ps4_code(&v);
        self.fail(&reason, &msg, code);
        Response::from_parts(parts, axum::body::Body::from(bytes))
    }

    fn keep(&self, run: &Run) {
        save_running(self.data_dir.as_deref());
        let Some(dir) = &self.data_dir else { return };
        let file = history_file(dir, &run.addr);
        let line = match serde_json::to_string(run) {
            Ok(l) => l,
            Err(_) => return,
        };
        if let Err(e) = append_line(&file, &line) {
            ps4upload_core::clog!(
                Warn,
                "install",
                "cannot keep the install history in {}: {e}",
                file.display()
            );
        }
    }
}

fn emit(run: &Run, ok: bool, msg: &str) {
    let data = serde_json::to_value(run).unwrap_or(Value::Null);
    let phase = if run.state == "running" {
        run.phase.as_str()
    } else {
        run.state.as_str()
    };
    crate::events::install(phase, &run.addr, ok, msg, data);
}

/// `<data>/install-history/<console>.jsonl`; the console's name made safe for a file name.
pub fn history_file(data_dir: &Path, addr: &str) -> PathBuf {
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    let safe: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    data_dir
        .join("install-history")
        .join(format!("{safe}.jsonl"))
}

fn append_line(file: &Path, line: &str) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() > HISTORY_MAX) {
        // The newest lines that fit in half the limit stay.
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let mut keep: Vec<&str> = Vec::new();
        let mut size = 0u64;
        for l in text.lines().rev() {
            size += l.len() as u64 + 1;
            if size > HISTORY_MAX / 2 {
                break;
            }
            keep.push(l);
        }
        keep.reverse();
        let mut out = keep.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        crate::settings_store::write_atomic(file, out.as_bytes())?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    writeln!(f, "{line}")
}

/// The ended runs kept for `addr`, newest first.
pub fn read_history(data_dir: &Path, addr: &str, limit: usize) -> Vec<Run> {
    let Ok(f) = std::fs::File::open(history_file(data_dir, addr)) else {
        return Vec::new();
    };
    let mut out: Vec<Run> = std::io::BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect();
    out.reverse();
    out.truncate(limit);
    out
}

/// Forgets the ended runs kept for `addr`; the running ones stay.
pub fn clear_history(data_dir: Option<&Path>, addr: &str) -> std::io::Result<()> {
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|r| {
            let r = r.lock().unwrap_or_else(|e| e.into_inner());
            r.state == "running"
                || ps4upload_ava1::client::host_of(&r.addr).to_ascii_lowercase() != host
        });
    let Some(dir) = data_dir else { return Ok(()) };
    match std::fs::remove_file(history_file(dir, addr)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// What the reach check found.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Reach {
    /// The address and port the PS4 is given.
    pub host: String,
    pub port: u16,
    /// The engine reached its own package server there.
    pub engine_ok: bool,
    /// `ok`, `failed` or `not_checked` (the helper has no `net.reach`, or did not answer).
    pub console: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Reach {
    /// Whether an install may go on: nothing proved that the PS4 cannot reach the server.
    pub fn passable(&self) -> bool {
        self.engine_ok && self.console != "failed"
    }
}

/// This computer's other addresses on the PS4's own network (at most two): `locals` are its
/// addresses and their networks' prefix lengths.
pub fn other_ips(first: IpAddr, console: &str, locals: &[(Ipv4Addr, u8)]) -> Vec<IpAddr> {
    let Ok(console) = ps4upload_ava1::client::host_of(console).parse::<Ipv4Addr>() else {
        return Vec::new();
    };
    let net = |ip: Ipv4Addr, prefix: u8| {
        u32::from(ip)
            & u32::MAX
                .checked_shl(32 - u32::from(prefix.min(32)))
                .unwrap_or(0)
    };
    let mut out: Vec<IpAddr> = Vec::new();
    for (ip, prefix) in locals {
        let new = IpAddr::V4(*ip);
        let there = !ip.is_loopback() && net(*ip, *prefix) == net(console, *prefix);
        if there && new != first && !out.contains(&new) {
            out.push(new);
        }
    }
    out.truncate(2);
    out
}

/// [`check_reach`] for the address the PS4 would be given, then for this computer's others on
/// the same network when the PS4 cannot reach that one.
pub async fn find_reach(st: &AppState, addr: &str, ip: IpAddr, port: u16) -> Reach {
    let first = check_reach(st, addr, ip, port).await;
    if first.passable() || crate::pad_link::pinned_ip().is_some() {
        return first;
    }
    let locals: Vec<(Ipv4Addr, u8)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) => Some((a.ip, a.prefixlen)),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect();
    for other in other_ips(ip, addr, &locals) {
        let r = check_reach(st, addr, other, port).await;
        if r.engine_ok && r.console == "ok" {
            ps4upload_core::clog!(
                Info,
                "install",
                "{addr} cannot reach {ip} but reaches {other}: using that"
            );
            return r;
        }
    }
    // One lost packet is no reason to fail an install.
    check_reach(st, addr, ip, port).await
}

/// The reach check (see the module comment) for a package server on `port` at `ip`.
pub async fn check_reach(st: &AppState, addr: &str, ip: IpAddr, port: u16) -> Reach {
    let target = SocketAddr::new(ip, port);
    // An address someone named (a container's host) is not this engine's own to try.
    let engine_ok = crate::pad_link::pinned_ip() == Some(ip)
        || tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::TcpStream::connect(target),
        )
        .await
        .is_ok_and(|r| r.is_ok());
    let mut reach = Reach {
        host: ip.to_string(),
        port,
        engine_ok,
        console: "not_checked".into(),
        console_ms: None,
        error: (!engine_ok)
            .then(|| format!("this computer's package server does not answer at {target}")),
    };
    let body = json!({
        "host": ip.to_string(),
        "port": port.to_string(),
        "timeout_ms": REACH_TIMEOUT_MS.to_string(),
    });
    match crate::api::text_call_raw(
        st,
        Some(addr.to_string()),
        ps4upload_ava1::gen::METHOD_NET_REACH,
        body,
    )
    .await
    {
        Ok(v) if v["ok"] == json!(true) => {
            reach.console = "ok".into();
            reach.console_ms = v["ms"].as_u64();
        }
        Ok(v) if v["err"] == json!("bad_request") || v["err"] == json!("bad_address") => {}
        Ok(v) => {
            reach.console = "failed".into();
            reach.console_ms = v["ms"].as_u64();
            let how = if v["timed_out"] == json!(true) {
                "no answer"
            } else {
                "the connection was refused"
            };
            reach.error = Some(format!(
                "the PS4 cannot reach this computer at {target} ({how}): a firewall on this \
                 computer may block port {port}"
            ));
        }
        // An older helper, or one that did not answer: not a reason to stop.
        Err(_) => {}
    }
    reach
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// History: at most this many (default 50).
    pub limit: Option<usize>,
}

/// An error answer when this PS4 cannot reach the package server; a check that could not be made
/// is none. Asked before something on the PS4 is removed to make place for a package from here.
pub async fn must_reach(st: &AppState, addr: &str) -> Result<(), Box<Response>> {
    let Ok(ip) = crate::pkg_host::lan_ip_for(addr) else {
        return Ok(());
    };
    let Ok(port) = st.pkg_host.ensure_listening().await else {
        return Ok(());
    };
    let r = find_reach(st, addr, ip, port).await;
    if r.passable() {
        return Ok(());
    }
    Err(Box::new(api_err(
        StatusCode::BAD_GATEWAY,
        "console_cannot_reach",
        r.error
            .unwrap_or_else(|| "the PS4 cannot reach this computer".into()),
    )))
}

/// `GET /api/ps4/install/reach?addr=` — can this PS4 reach the package server?
/// `{"ok", "host", "port", "engine_ok", "console": "ok"|"failed"|"not_checked", "error"?}`.
pub async fn reach_route(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    let ip = match crate::pkg_host::lan_ip_for(&addr) {
        Ok(ip) => ip,
        Err(e) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unreachable",
                format!("no route to {addr}: {e}"),
            )
        }
    };
    let port = match st.pkg_host.ensure_listening().await {
        Ok(p) => p,
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("the package server could not start: {e}"),
            )
        }
    };
    let r = find_reach(&st, &addr, ip, port).await;
    let mut v = serde_json::to_value(&r).unwrap_or(Value::Null);
    v["ok"] = json!(r.passable());
    Json(v).into_response()
}

#[derive(Deserialize)]
pub struct ClearBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `POST /api/ps4/install/history/clear {addr}` → `{ok:true}`: forgets this PS4's ended installs
/// (the running ones stay). Nothing on the PS4 changes.
pub async fn clear_route(State(st): State<AppState>, Json(b): Json<ClearBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let dir = st.data_dir.clone();
    let done = tokio::task::spawn_blocking(move || clear_history(dir.as_deref(), &addr)).await;
    match done {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "io", e.to_string()),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// `GET /api/ps4/install/history?addr=&limit=` — this PS4's installs, newest first: the
/// running ones, then the ended ones kept on this computer.
pub async fn history_route(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 1000);
    let host = ps4upload_ava1::client::host_of(&addr).to_ascii_lowercase();
    let mut running: Vec<Run> = runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .filter(|r| {
            r.state == "running"
                && ps4upload_ava1::client::host_of(&r.addr).to_ascii_lowercase() == host
        })
        .collect();
    running.reverse();
    let ended = match st.data_dir.clone() {
        Some(dir) => {
            let a = addr.clone();
            tokio::task::spawn_blocking(move || read_history(&dir, &a, limit))
                .await
                .unwrap_or_default()
        }
        // No data folder: the ended runs this engine still holds.
        None => {
            let mut v: Vec<Run> = runs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).clone())
                .filter(|r| {
                    r.state != "running"
                        && ps4upload_ava1::client::host_of(&r.addr).to_ascii_lowercase() == host
                })
                .collect();
            v.reverse();
            v
        }
    };
    let mut all = running;
    all.extend(ended);
    all.truncate(limit);
    Json(json!({ "addr": addr, "runs": all })).into_response()
}

pub(crate) fn num(v: &Value, k: &str) -> u64 {
    v.get(k)
        .and_then(|x| {
            x.as_u64()
                .or_else(|| x.as_str().and_then(|t| t.parse().ok()))
        })
        .unwrap_or(0)
}

fn ok_code(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    c.strip_prefix("0x")
        .unwrap_or(&c)
        .bytes()
        .all(|b| b == b'0')
}

/// Where an installed package's content is: patches under /user/patch, add-ons under
/// /user/addcont, games under /user/app.
pub fn installed_dir(kind: Option<&str>, patch: bool, title_id: &str) -> String {
    let base = match kind {
        _ if patch => "/user/patch",
        Some("PS4DP") => "/user/patch",
        Some("PS4AC") | Some("PS4AL") => "/user/addcont",
        _ => "/user/app",
    };
    format!("{base}/{title_id}")
}

/// What [`installed_dir`] is below: the PS4's own storage, or an extended storage drive.
const ROOTS: [&str; 3] = ["", "/mnt/ext0", "/mnt/ext1"];

/// How long an ended install's folder is looked for, and how often.
const VERIFY_MAX: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 120 });
const VERIFY_EVERY: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });

/// Follows a started install on the PS4 to its end (the install step), then looks for its folder
/// (the verify step). Runs on its own task.
pub fn follow(st: AppState, run: RunHandle) {
    tokio::spawn(async move {
        let snap = run.snapshot();
        let addr = snap.addr.clone();
        let task: i64 = snap
            .task
            .as_deref()
            .and_then(|t| t.parse().ok())
            .unwrap_or(-1);
        // (Time this computer slept does not count: the PS4 went on, or waited for it.)
        let started = crate::awake::Moment::now();
        let mut wait = Duration::from_millis(200);
        let mut failures = 0u32;
        let mut watched_fetch = snap.url.as_deref().and_then(token_of).is_none();
        loop {
            if started.elapsed() > FOLLOW_MAX {
                run.fail(
                    "install_lost",
                    "the install did not end within 12 hours; look at the PS4",
                    None,
                );
                return;
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(POLL_MAX);
            // A stream install the PS4 has not asked for within a minute: say so once.
            if !watched_fetch && started.elapsed() > Duration::from_secs(60) {
                watched_fetch = true;
                let fetched = snap
                    .url
                    .as_deref()
                    .and_then(token_of)
                    .and_then(|t| st.pkg_host.fetches(t))
                    .unwrap_or(1);
                if fetched == 0 {
                    crate::events::notify(
                        "warn",
                        "install_not_fetched",
                        Some(&addr),
                        "the PS4 has not asked this computer for the package yet: a firewall on \
                         this computer may block the package server",
                    );
                }
            }
            let s = crate::api::install_state(&st, Some(addr.clone()), task).await;
            if st.queue.install_was_stopped(&addr, task) {
                run.fail("cancelled", "the install was cancelled", None);
                return;
            }
            let s = match s {
                Ok(s) => s,
                Err(_) => {
                    failures += 1;
                    if failures >= MAX_POLL_FAILURES {
                        run.fail(
                            "install_lost",
                            "the PS4 stopped answering about this install; look at the PS4",
                            None,
                        );
                        return;
                    }
                    continue;
                }
            };
            failures = 0;
            // Told on the PS4's screen once, whether or not anyone else looks at this install.
            crate::messages::install_status_seen(&st, &addr, task, &s);
            let code = s.get("error").and_then(Value::as_str).unwrap_or("");
            if !ok_code(code) {
                // Off the PS4's download list: a failed one left there makes it refuse the next
                // try as already installed.
                if !crate::nexhen::is_task(task) {
                    st.queue.install_failed(&addr, task, &s);
                    let _ = crate::api::text_call_value(
                        &st,
                        Some(addr.clone()),
                        ps4upload_ava1::gen::METHOD_INSTALL_CANCEL,
                        json!({ "task": task }),
                    )
                    .await;
                }
                run.fail(
                    "install_failed",
                    &s["message"].as_str().map_or_else(
                        || format!("the PS4 stopped the install (code {code})"),
                        str::to_string,
                    ),
                    Some(code.to_string()),
                );
                return;
            }
            let (transferred, length) = (num(&s, "transferred"), num(&s, "length"));
            if length > 0 && transferred >= length {
                break;
            }
        }
        run.phase("verify");
        let snap = run.snapshot();
        let Some(tid) = snap.title_id.clone().filter(|t| !t.is_empty()) else {
            run.finish("installed (its folder was not looked for: no title ID)");
            return;
        };
        let dir = installed_dir(snap.kind.as_deref(), snap.patch, &tid);
        let mut unsure = st.client.is_none();
        let looked = crate::awake::Moment::now();
        // The PS4 says the download ended a moment before it has put the game in place (over a
        // second for a 37 MB app): looked for again until it is there.
        loop {
            for (c, root) in st.client.iter().flat_map(|c| ROOTS.map(|r| (c, r))) {
                let at = format!("{root}{dir}");
                match c.fs_stat(&addr, &at).await {
                    Ok(_) => {
                        run.update(|r| r.verified = Some(at.clone()));
                        run.finish(&format!("installed: {at} is there"));
                        return;
                    }
                    Err(e) => unsure |= !crate::is_missing(&e),
                }
            }
            if unsure || looked.elapsed() >= VERIFY_MAX {
                break;
            }
            tokio::time::sleep(VERIFY_EVERY).await;
        }
        if unsure {
            run.finish("installed (the PS4 did not say where its folder is)");
        } else {
            run.fail(
                "not_verified",
                &format!("the PS4 said the install ended, but {dir} is not there"),
                None,
            );
        }
    });
}

/// The token in a package server link (`.../pkg-host/<token>/<name>.pkg`).
pub fn token_of(url: &str) -> Option<&str> {
    let rest = url.split("/pkg-host/").nth(1)?;
    rest.split('/').next().filter(|t| !t.is_empty())
}

/// Fills the run from an install's start answer (`task`, `content_id`, `title_id`, `type`,
/// `size`, `patch`, `url`) and starts following it.
pub fn started(st: &AppState, run: &RunHandle, answer: &Value) {
    run.update(|r| {
        let s = |k: &str| {
            answer.get(k).and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
        };
        r.task = s("task");
        r.content_id = s("content_id").or(r.content_id.take());
        r.title_id = s("title_id").or(r.title_id.take());
        r.kind = s("type").or(r.kind.take());
        r.size = answer
            .get("size")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|t| t.parse().ok()))
            })
            .or(r.size);
        if let Some(p) = answer.get("patch").and_then(Value::as_bool) {
            r.patch = p;
        }
        r.url = s("url").or(r.url.take());
    });
    if let Some(t) = answer.get("task").and_then(Value::as_i64) {
        st.queue.install_began(&run.snapshot().addr, t);
    }
    save_running(st.data_dir.as_deref());
    crate::messages::install_started(&run.snapshot().addr, answer);
    follow(st.clone(), run.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_is_looked_for_where_its_kind_goes() {
        assert_eq!(
            installed_dir(Some("PS4GD"), false, "CUSA1"),
            "/user/app/CUSA1"
        );
        assert_eq!(
            installed_dir(Some("PS4GD"), true, "CUSA1"),
            "/user/patch/CUSA1"
        );
        assert_eq!(
            installed_dir(Some("PS4DP"), false, "CUSA1"),
            "/user/patch/CUSA1"
        );
        assert_eq!(
            installed_dir(Some("PS4AC"), false, "CUSA1"),
            "/user/addcont/CUSA1"
        );
        assert_eq!(installed_dir(None, false, "CUSA1"), "/user/app/CUSA1");
    }

    /// A long install ends after dozens of small ones that started later.
    #[test]
    fn the_install_that_ended_last_is_kept() {
        let run = |id: &str, state: &str, end: Option<u64>| {
            Arc::new(Mutex::new(Run {
                id: id.into(),
                state: state.into(),
                finished_at_ms: end,
                ..Run::default()
            }))
        };
        let mut all =
            VecDeque::from([run("runs", "running", None), run("long", "done", Some(900))]);
        for n in 0..KEEP_RUNS as u64 {
            all.push_back(run(&format!("s{n}"), "done", Some(100 + n)));
        }
        forget_old(&mut all);
        let ids: Vec<String> = all.iter().map(|r| r.lock().unwrap().id.clone()).collect();
        assert_eq!(ids.len(), KEEP_RUNS);
        assert_eq!(&ids[..3], ["runs", "long", "s2"]);
    }

    #[test]
    fn the_token_is_read_from_a_package_link() {
        assert_eq!(
            token_of("http://10.0.0.2:19311/pkg-host/abcd/UP0000.pkg"),
            Some("abcd")
        );
        assert_eq!(token_of("http://example.com/x.pkg"), None);
    }

    #[test]
    fn history_files_are_per_console_and_trimmed() {
        let dir = crate::test_tmp::temp_path(format!(
            "ps4u-install-history-{}-{}",
            std::process::id(),
            now()
        ));
        assert_eq!(
            history_file(&dir, "192.168.1.5:9130"),
            dir.join("install-history").join("192.168.1.5.jsonl")
        );
        assert_eq!(
            history_file(&dir, "My/PS4"),
            dir.join("install-history").join("my_ps4.jsonl")
        );
        let file = history_file(&dir, "10.0.0.1");
        for n in 0..3 {
            let run = Run {
                id: format!("r{n}"),
                addr: "10.0.0.1".into(),
                state: "done".into(),
                ..Run::default()
            };
            append_line(&file, &serde_json::to_string(&run).unwrap()).unwrap();
        }
        let back = read_history(&dir, "10.0.0.1", 2);
        assert_eq!(
            back.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["r2", "r1"]
        );
        let big = "x".repeat(HISTORY_MAX as usize + 10);
        append_line(&file, &big).unwrap();
        append_line(&file, "{}").unwrap();
        assert!(std::fs::metadata(&file).unwrap().len() < HISTORY_MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_addresses_on_the_ps4s_network_are_tried_instead() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let locals = [
            (ip("127.0.0.1"), 8),
            (ip("192.168.1.10"), 24),
            (ip("10.8.0.2"), 24),
            (ip("192.168.1.11"), 24),
        ];
        let first = IpAddr::V4(ip("192.168.1.10"));
        assert_eq!(
            other_ips(first, "192.168.1.50:9130", &locals),
            [IpAddr::V4(ip("192.168.1.11"))]
        );
        assert!(other_ips(first, "ps4.local", &locals).is_empty());
    }

    #[test]
    fn only_a_failed_console_check_stops_an_install() {
        let mut r = Reach {
            host: "10.0.0.2".into(),
            port: 19311,
            engine_ok: true,
            console: "not_checked".into(),
            console_ms: None,
            error: None,
        };
        assert!(r.passable());
        r.console = "failed".into();
        assert!(!r.passable());
        r.console = "ok".into();
        r.engine_ok = false;
        assert!(!r.passable());
    }
}
