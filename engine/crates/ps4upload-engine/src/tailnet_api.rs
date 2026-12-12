//! Tailscale: this device's own node, how each PS4 is reached, and the PS4's node.
//!
//! The engine's own node (Settings › Tailscale; `tailnet_engine.rs`):
//!
//! * `GET  /api/tailnet` -> `{ok, enabled, state, login_url, ip, name, control_url, hostname,
//!   default_hostname, renamed_to, signed_in, home_derp, derp_connected, home_latency_ms,
//!   key_expiry, error, warning, backend, system:{detected, ip, iface, choice}, peers:[{name, ip,
//!   online, path, direct, derp_region, latency_ms}], consoles:[{host, ip, name, via,
//!   latency_ms, tested_at}]}`; `tested_at` (unix ms, 0 never): when "Try Tailscale now" last
//!   reached that console through Tailscale
//! * `POST /api/tailnet` `{op, control_url?, hostname?, authkey?, choice?, host?, ip?, secs?}`:
//!   `op` is `enable`, `disable` (pause), `logout`, `rename`, `renew`, `system_choice`
//!   (`choice`: `system` to use the system's Tailscale app, `own` to sign PS4Upload in itself),
//!   `remember` (`host`, `ip`, `name?`), `forget` (`host`) or `test_path` (`host`, `secs`: send
//!   that console through Tailscale for a while from home, to see it work; 0 ends it) -> the same
//!   status
//! * `GET  /api/tailnet/via?addr=` -> `{via: lan|direct|relayed|system, latency_ms}`
//! * `GET  /api/tailnet/route?addr=` -> why the engine reaches that console the way it does
//! * `GET  /api/tailnet/check?addr=` -> the Connection check by path: `{home:[{port, open,
//!   error}], tailnet:{backend, ip, online, checks:[...]}|null, used, device:{...}}`
//! * `GET  /api/tailnet/consoles`: the consoles on this device's Tailscale network
//!   (`tailnet_discover.rs`)
//!
//! The PS4's own node ("Put this PS4 on Tailscale"; the helper's `tailnet` method):
//!
//! * `GET  /api/ps4/tailnet?addr=` -> `{ok, enabled, state, login_url, ip, name, hostname,
//!   signed_in, allow_mode, allow, ..., blocked_recent:[{ip, name, port, proto, count, first,
//!   last}]}`; `state` is `off`, `connecting`, `needs-login` (open `login_url`), `wait-approval`,
//!   `running`, `paused`, `backoff` or `signed-out`
//! * `POST /api/ps4/tailnet` `{addr, op, ...}` (tailnet_op.rs): `enable`, `disable` (pause),
//!   `logout`, `rename`, `renew`, `allow`, `allow_add`, `blocked_ignore`, `ports`, `endpoints`
//!
//! Errors are `{error, reason}`; `unsupported` (501) when the PS4's helper has no Tailscale.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::tailnet_engine::Backend;
use crate::tailnet_op as tn;
use crate::{api_err, missing_addr, need_addr, AppState};

/// How long the PS4's node has to answer: turning it on starts its threads.
const CALL_WAIT: Duration = Duration::from_secs(20);

/// Engine start: the node (when turned on), the router, and what a change of way lets go of.
/// Blocking.
pub(crate) fn boot(client: Option<Arc<Client>>, data_dir: Option<&std::path::Path>) {
    if let (Some(c), Ok(rt)) = (client, tokio::runtime::Handle::try_current()) {
        // A console now reached another way: the session dialled the old way is let go of.
        ps4upload_core::route::on_change(move |host| {
            let (c, host) = (c.clone(), host.to_string());
            rt.spawn(async move { c.forget(&host).await });
        });
    }
    crate::tailnet_engine::boot(data_dir);
}

#[derive(Deserialize)]
pub(crate) struct AddrQuery {
    #[serde(alias = "console", alias = "host")]
    addr: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct EngineOpBody {
    op: String,
    /// op `remember`, `forget`, `test_path`: the console's address as the app knows it.
    #[serde(default)]
    host: String,
    /// op `remember`: the console's tailnet address.
    #[serde(default)]
    ip: String,
    /// op `remember`: the console's name on the tailnet (optional).
    #[serde(default)]
    name: String,
    #[serde(default)]
    control_url: String,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    authkey: String,
    /// op `system_choice`: "system" or "own".
    #[serde(default)]
    choice: String,
    /// op `test_path`: how long, 0 to end it.
    #[serde(default)]
    secs: u64,
}

fn failed(e: impl std::fmt::Display) -> Response {
    api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
}

/// `GET /api/tailnet` — this device's Tailscale: its state, the sign-in link while one is needed,
/// its peers, and the PS4s it knows there.
pub(crate) async fn engine_status() -> Response {
    match tokio::task::spawn_blocking(|| crate::tailnet_engine::engine().status_json()).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => failed(e),
    }
}

/// `POST /api/tailnet {op, ...}` — turns this device's Tailscale on or off, signs it out, renames
/// it, or says how to use the Tailscale app on this device; answers the status.
pub(crate) async fn engine_op(Json(req): Json<EngineOpBody>) -> Response {
    // The auth key is a secret: never logged.
    crate::log_at!(Info, "tailnet", "tailnet (this device) {}", req.op);
    let r = tokio::task::spawn_blocking(move || {
        let e = crate::tailnet_engine::engine();
        let need_host = || {
            if req.host.trim().is_empty() {
                anyhow::bail!("host (the console's address) is required");
            }
            Ok(())
        };
        match req.op.as_str() {
            "remember" => {
                need_host()?;
                let ip: Ipv4Addr = req
                    .ip
                    .parse()
                    .ok()
                    .filter(|ip| crate::tailnet_guest::is_tailnet_v4(*ip))
                    .ok_or_else(|| anyhow::anyhow!("ip must be the console's Tailscale address"))?;
                e.remember(&req.host, ip, req.name.trim());
            }
            "forget" => {
                need_host()?;
                e.forget(&req.host);
            }
            "test_path" => {
                need_host()?;
                e.test_path(&req.host, req.secs)?;
            }
            _ => {}
        }
        e.op(
            &req.op,
            &req.control_url,
            &req.hostname,
            &req.authkey,
            &req.choice,
        )
    })
    .await;
    match r {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => api_err(StatusCode::BAD_REQUEST, "bad_request", format!("{e:#}")),
        Err(e) => failed(e),
    }
}

/// `GET /api/tailnet/route?addr=` — why the engine reaches that console the way it does now: the
/// last home probe and its age, the tailnet address, the way this device has, the last switch.
pub(crate) async fn route(Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    match tokio::task::spawn_blocking(move || crate::tailnet_engine::engine().explain(&addr)).await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => failed(e),
    }
}

/// `GET /api/tailnet/via?addr=` — the way that console is reached now.
pub(crate) async fn via(Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let v = tokio::task::spawn_blocking(move || {
        ps4upload_core::route::via(&ps4upload_core::ddp::bare_host(&addr))
    })
    .await
    .unwrap_or(ps4upload_core::route::Via::Lan);
    let (via, ms) = crate::tailnet_engine::via_json(&v);
    Json(json!({ "via": via, "latency_ms": ms })).into_response()
}

/// Whether `addr` is reached through Tailscale now (off the async threads).
pub(crate) async fn away(addr: &str) -> bool {
    let host = ps4upload_core::ddp::bare_host(addr);
    tokio::task::spawn_blocking(move || ps4upload_core::route::via(&host).is_tailnet())
        .await
        .unwrap_or(false)
}

/// The refusal of something that only works on the home network, when `addr` is reached through
/// Tailscale now. `what`: "Sending a payload".
pub(crate) async fn home_only(addr: &str, what: &str) -> Option<Response> {
    away(addr).await.then(|| {
        api_err(
            StatusCode::CONFLICT,
            "tailnet_home_only",
            ps4upload_core::route::home_only(what),
        )
    })
}

/// The ports the Connection check looks at on the home network: the loader, the helper and
/// Remote Play.
const HOME_PORTS: &[u16] = &[9021, 9130, 9295];
/// Over the tailnet: what the console serves there (9021 never is).
const TAILNET_PORTS: &[u16] = &[9130, 9295];
const CHECK_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long the check waits for each answer through the engine's own node: a first contact over
/// a relay takes a few round trips through it.
const CHECK_TAILNET_WAIT: Duration = Duration::from_secs(10);

fn probe_all(host: &str, ports: &[u16]) -> Vec<Value> {
    let handles: Vec<_> = ports
        .iter()
        .map(|&port| {
            let host = host.to_string();
            std::thread::spawn(move || {
                let open = ps4upload_core::payload::port_is_open(&host, port, CHECK_TIMEOUT);
                row(
                    port,
                    if open {
                        Ok(())
                    } else {
                        Err("no answer".into())
                    },
                )
            })
        })
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok()).collect()
}

fn row(port: u16, r: Result<(), String>) -> Value {
    json!({ "port": port, "open": r.is_ok(), "error": r.err() })
}

/// `GET /api/tailnet/check?addr=` — the Connection check by path: the home network first (the
/// loader, the helper, Remote Play), then the same over Tailscale when nothing answered there.
pub(crate) async fn check(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let rt = tokio::runtime::Handle::current();
    match tokio::task::spawn_blocking(move || check_blocking(&c, &rt, &addr)).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => failed(e),
    }
}

fn check_blocking(c: &Client, rt: &tokio::runtime::Handle, addr: &str) -> Value {
    let e = crate::tailnet_engine::engine();
    let host = ps4upload_core::ddp::bare_host(addr);
    let home = probe_all(&host, HOME_PORTS);
    let home_ok = home.iter().any(|c| c["open"] == true);
    let me = e.status_json();
    let backend = e.backend();
    let ip = e.known_ip(&host);
    let tailnet = match (home_ok, ip) {
        (false, Some(ip)) if backend != Backend::None => {
            let online = e.explain(&host)["tailnet_online"].clone();
            let checks: Vec<Value> = match backend {
                // The system app: the console's tailnet address itself.
                Backend::System => probe_all(&ip.to_string(), TAILNET_PORTS),
                // The built-in node: a local mapping accepts at once whatever is behind it, so
                // each port is asked something only the console answers.
                _ => builtin_checks(
                    online == true,
                    || helper_answers(c, rt, &host),
                    || remote_play_answers(&host),
                ),
            };
            Some(json!({
                "backend": backend.as_str(),
                "ip": ip.to_string(),
                "online": online,
                "checks": checks,
            }))
        }
        _ => None,
    };
    let tail_ok = tailnet.as_ref().is_some_and(|t| {
        t["checks"]
            .as_array()
            .is_some_and(|c| c.iter().any(|x| x["open"] == true))
    });
    let used = match (home_ok, tail_ok) {
        (true, _) => "lan",
        (_, true) => backend.as_str(),
        _ => "none",
    };
    let not_tried = tailnet_not_tried(home_ok, ip.is_some(), backend);
    if used == "none" && tailnet.as_ref().is_some_and(|t| t["online"] == true) {
        // Tailscale has the PS4 online, yet nothing behind it answered: its own list of devices
        // turns this one away, or its helper is not running.
        crate::log_at!(
            Info,
            "tailnet",
            "connection check {host}: Tailscale shows the PS4 online but nothing answered \
             through it. Is this device on the PS4's Tailscale list (connect once at home, or \
             allow it in the PS4's Tailscale settings)? Is the helper running?"
        );
    }
    crate::log_at!(
        Info,
        "tailnet",
        "connection check {host}: home {}; Tailscale {}; used {used}",
        if home_ok {
            "answers"
        } else {
            "does not answer"
        },
        match (&tailnet, not_tried) {
            (Some(t), _) => format!(
                "through {} ({} of {} ports answer)",
                t["backend"].as_str().unwrap_or(""),
                t["checks"]
                    .as_array()
                    .map_or(0, |c| c.iter().filter(|x| x["open"] == true).count()),
                TAILNET_PORTS.len()
            ),
            (None, Some(why)) => format!("not tried ({why})"),
            (None, None) => "not needed".to_string(),
        }
    );
    json!({
        "home": home,
        "tailnet": tailnet,
        "tailnet_ip": ip.map(|i| i.to_string()),
        "tailnet_not_tried": not_tried,
        "used": used,
        "device": {
            "backend": me["backend"],
            "enabled": me["enabled"],
            "signed_in": me["signed_in"],
            "state": me["state"],
            "system_detected": me["system"]["detected"],
        },
    })
}

/// The built-in node's checks: nothing is asked of a console Tailscale does not have online; one
/// that is online is asked on the helper's port and on Remote Play's discovery (`helper`, `rp`:
/// Err with what happened). Both run at once.
fn builtin_checks(
    online: bool,
    helper: impl FnOnce() -> Result<(), String> + Send,
    rp: impl FnOnce() -> Result<(), String> + Send,
) -> Vec<Value> {
    if !online {
        return TAILNET_PORTS
            .iter()
            .map(|&p| row(p, Err("not online on Tailscale".into())))
            .collect();
    }
    let (h, r) = std::thread::scope(|s| {
        let h = s.spawn(helper);
        let r = s.spawn(rp);
        let gone = || Err("check failed".to_string());
        (
            h.join().unwrap_or_else(|_| gone()),
            r.join().unwrap_or_else(|_| gone()),
        )
    });
    // 9295 is Remote Play: its discovery (UDP 987) answering says it is reachable.
    vec![row(9130, h), row(9295, r)]
}

/// Does the helper answer AVA1 at `host` the router's way now (the start of a handshake, nothing
/// pinned or paired)?
fn helper_answers(c: &Client, rt: &tokio::runtime::Handle, host: &str) -> Result<(), String> {
    let dial = crate::tailnet_engine::engine()
        .route(host, 9130, false)
        .ok_or("no way through Tailscale to map")?;
    rt.block_on(c.peek_console(&dial.to_string(), CHECK_TAILNET_WAIT))
        .map(|_| ())
        .map_err(|e| format!("no answer in {} s: {e}", CHECK_TAILNET_WAIT.as_secs()))
}

/// Does Remote Play's discovery (UDP 987) answer at `host` the router's way now?
fn remote_play_answers(host: &str) -> Result<(), String> {
    use ps4upload_core::ddp;
    let dial = crate::tailnet_engine::engine()
        .route(host, ddp::DDP_PORT, true)
        .ok_or("no way through Tailscale to map")?;
    match ddp::probe_at(dial, "0.0.0.0:0", CHECK_TAILNET_WAIT) {
        Ok(_) => Ok(()),
        // A PS4 answers from another port than it was asked on, which a relay may drop: Remote
        // Play's own port says it too.
        Err(_) if ddp::tcp_look(host).remote_play => Ok(()),
        Err(e) => Err(format!("no discovery answer: {e:#}")),
    }
}

/// Why the check did not try Tailscale: home answered or it did (None); "no_address": this device
/// knows no Tailscale address for this PS4; "device_off": it does, but this device is not on
/// Tailscale.
fn tailnet_not_tried(home_ok: bool, known: bool, backend: Backend) -> Option<&'static str> {
    match (home_ok, known, backend) {
        (true, _, _) => None,
        (false, false, _) => Some("no_address"),
        (false, true, Backend::None) => Some("device_off"),
        (false, true, _) => None,
    }
}

// ── The PS4's own node ──────────────────────────────────────────────────────────────────────────

/// One call to the console's node: its status JSON.
async fn console(c: &Client, addr: &str, op: &tn::Op) -> Result<Value, ava1::Ava1Error> {
    // Resolving the control server's name can block.
    let op = op.clone();
    let body = tokio::task::spawn_blocking(move || tn::request_body(&op).to_string())
        .await
        .map_err(|_| ava1::Ava1Error::Closed)?;
    let b = c
        .call(addr, gen::METHOD_TAILNET, body.as_bytes(), CALL_WAIT)
        .await?;
    serde_json::from_slice(&b).map_err(|_| ava1::Ava1Error::Unexpected(0))
}

/// Whether a console's allow-list should get this device: it lists devices, and this device's
/// tailnet address is not on it yet.
fn needs_self_added(status: &Value, me: &str) -> bool {
    if me.is_empty() || status["allow_mode"] != "listed" {
        return false;
    }
    let list = status["allow"].as_str().unwrap_or("");
    !list.split(',').any(|x| x.trim() == me)
}

/// A console's node answered: remember its tailnet address for when it is away, send the relay
/// addresses it cannot look up itself, and, when it was reached at home, put this device on its
/// allow-list (a device that talks to the PS4 at home through PS4Upload is one the user added).
async fn remember(c: &Client, addr: &str, v: &mut Value) {
    let status = v.clone();
    let update =
        tokio::task::spawn_blocking(move || tn::derp_addrs_update(&status, cached_resolve)).await;
    if let Some(op) = update.ok().and_then(|u| u.op) {
        match console(c, addr, &op).await {
            Ok(after) => *v = after,
            Err(e) => crate::log_at!(
                Info,
                "tailnet",
                "tailnet {addr}: relay addresses not sent ({e})"
            ),
        }
    }
    let Some(ip) = tn::tailnet_ip(v).and_then(|s| s.parse().ok()) else {
        return;
    };
    let name = v["name"]
        .as_str()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_string();
    let host = addr.to_string();
    let me = tokio::task::spawn_blocking(move || {
        let e = crate::tailnet_engine::engine();
        e.remember(&host, ip, &name);
        let home = !ps4upload_core::route::via(&ps4upload_core::ddp::bare_host(&host)).is_tailnet();
        e.self_ip().filter(|_| home)
    })
    .await
    .ok()
    .flatten();
    let Some(me) = me.map(|ip| ip.to_string()) else {
        return;
    };
    if needs_self_added(v, &me) {
        if let Ok(after) = console(c, addr, &tn::Op::AllowAdd { ip: me }).await {
            crate::log_at!(
                Info,
                "tailnet",
                "tailnet {addr}: this device added to its list"
            );
            *v = after;
        }
    }
}

/// A session to a PS4 opened at home: when this device is on Tailscale and the PS4 lets only
/// listed devices in, this device goes on its list, so it still gets in once away. Once per PS4
/// and tailnet address while the engine runs.
pub(crate) async fn list_me_at_home(c: &Client, host: &str) {
    static DONE: Mutex<Vec<(String, Ipv4Addr)>> = Mutex::new(Vec::new());
    let done = || DONE.lock().unwrap_or_else(|e| e.into_inner());
    let me = tokio::task::spawn_blocking(|| crate::tailnet_engine::engine().self_ip())
        .await
        .ok()
        .flatten();
    let Some(me) = me else { return };
    if away(host).await {
        return;
    }
    let key = (host.to_string(), me);
    {
        let mut d = done();
        if d.contains(&key) {
            return;
        }
        d.push(key.clone());
    }
    match console(c, host, &tn::Op::Status).await {
        Ok(mut v) => remember(c, host, &mut v).await,
        // Asked again with the next session, unless this helper has no Tailscale.
        Err(e) if ps4upload_ava1::classify(&e).reason != ps4upload_ava1::client::UNSUPPORTED => {
            done().retain(|k| *k != key)
        }
        Err(_) => {}
    }
}

/// How long a lookup result is reused: status is read often while the panel is open.
const DERP_RESOLVE_TTL: Duration = Duration::from_secs(60);

type ResolveCache = HashMap<String, (Instant, Option<Ipv4Addr>)>;

/// A relay name's IPv4 (A record), looked up at most once a minute per name.
fn cached_resolve(host: &str) -> Option<Ipv4Addr> {
    static CACHE: OnceLock<Mutex<ResolveCache>> = OnceLock::new();
    let cache = || {
        CACHE
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    };
    let key = host.to_ascii_lowercase();
    if let Some((at, ip)) = cache().get(&key) {
        if at.elapsed() < DERP_RESOLVE_TTL {
            return *ip;
        }
    }
    let ip = tn::resolve_v4(host);
    let mut c = cache();
    if c.len() > 64 {
        c.retain(|_, (at, _)| at.elapsed() < DERP_RESOLVE_TTL);
    }
    c.insert(key, (Instant::now(), ip));
    ip
}

/// Signs the PS4 at `addr` out of Tailscale if it is set up there: "Remove PS4Upload from this
/// PS4". Not while it is reached that way, which would cut off what comes next.
pub(crate) async fn sign_out(c: &Client, addr: &str) {
    if away(addr).await {
        return;
    }
    let set_up = console(c, addr, &tn::Op::Status)
        .await
        .is_ok_and(|v| v["signed_in"] == true || v["enabled"] == true);
    if set_up {
        let _ = console(c, addr, &tn::Op::Logout).await;
    }
}

/// `GET /api/ps4/tailnet?addr=` — the PS4's own Tailscale.
pub(crate) async fn status(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    ask(&st, &addr, &tn::Op::Status).await
}

/// The call, and its status as the answer.
async fn ask(st: &AppState, addr: &str, op: &tn::Op) -> Response {
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let mut v = match console(&c, addr, op).await {
        Ok(v) => v,
        Err(e) => return crate::ava1_err(&e),
    };
    if v["ok"] == false {
        let err = v["err"].as_str().unwrap_or("refused").to_string();
        return api_err(StatusCode::BAD_REQUEST, "bad_request", err);
    }
    remember(&c, addr, &mut v).await;
    Json(v).into_response()
}

#[derive(Deserialize)]
pub(crate) struct OpBody {
    #[serde(alias = "console", alias = "host")]
    addr: Option<String>,
    op: String,
    #[serde(default)]
    control_url: String,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    authkey: String,
    #[serde(default)]
    allow_mode: String,
    #[serde(default)]
    allow: String,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    extra_ports: Option<String>,
    #[serde(default)]
    all_ports: Option<bool>,
    #[serde(default)]
    ftp_pasv: Option<bool>,
    #[serde(default)]
    extra_endpoints: Option<String>,
}

/// The op a request asks for, checked (a bad one is a 400 before the console is called).
fn parse_op(req: &OpBody) -> anyhow::Result<tn::Op> {
    let op = tn::Op::parse_fields(
        &req.op,
        &tn::OpFields {
            control_url: &req.control_url,
            hostname: &req.hostname,
            authkey: &req.authkey,
            allow_mode: &req.allow_mode,
            allow: &req.allow,
            ip: &req.ip,
            extra_ports: req.extra_ports.as_deref(),
            all_ports: req.all_ports,
            ftp_pasv: req.ftp_pasv,
            extra_endpoints: req.extra_endpoints.as_deref(),
        },
    )?;
    tn::check(&op)?;
    Ok(op)
}

/// `POST /api/ps4/tailnet {addr, op, ...}` — "Put this PS4 on Tailscale": turns it on or off, signs
/// it out, renames it, or says which devices may reach it; answers the status.
pub(crate) async fn op(State(st): State<AppState>, Json(req): Json<OpBody>) -> Response {
    let Some(addr) = need_addr(req.addr.clone()) else {
        return missing_addr();
    };
    let mut op = match parse_op(&req) {
        Ok(op) => op,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, "bad_request", format!("{e:#}")),
    };
    // The auth key is a secret: never logged.
    crate::log_at!(Info, "tailnet", "tailnet {}: addr={addr}", req.op);
    // First enable with no name: the console's own name + "-ps4u", unless one is saved.
    if let (tn::Op::Enable { hostname, .. }, Some(c)) = (&mut op, &st.client) {
        if hostname.is_empty() {
            let saved = console(c, &addr, &tn::Op::Status).await.ok();
            let saved = saved.as_ref().and_then(|v| v["hostname"].as_str());
            if saved.is_none_or(str::is_empty) {
                let a = addr.clone();
                *hostname = tokio::task::spawn_blocking(move || {
                    let ddp = ps4upload_core::ddp::probe(&a, Duration::from_secs(2));
                    crate::tailnet_system::default_console_name(
                        &ddp.map(|s| s.host_name).unwrap_or_default(),
                    )
                })
                .await
                .unwrap_or_default();
            }
        }
    }
    ask(&st, &addr, &op).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_that_lists_devices_gets_this_one_once() {
        let st = |mode: &str, allow: &str| json!({ "allow_mode": mode, "allow": allow });
        assert!(needs_self_added(&st("listed", ""), "100.64.0.2"));
        assert!(needs_self_added(&st("listed", "100.64.0.22"), "100.64.0.2"));
        assert!(!needs_self_added(
            &st("listed", "100.64.0.9, 100.64.0.2"),
            "100.64.0.2"
        ));
        assert!(!needs_self_added(&st("all", ""), "100.64.0.2"));
        assert!(!needs_self_added(&st("listed", ""), ""));
    }

    #[test]
    fn an_online_console_that_does_not_answer_is_not_shown_as_answering() {
        let rows = builtin_checks(true, || Err("no answer".into()), || Ok(()));
        assert_eq!(rows[0]["port"], 9130);
        assert_eq!(rows[0]["open"], false);
        assert_eq!(rows[1]["open"], true);
        let off = builtin_checks(false, || panic!("not asked"), || panic!("not asked"));
        assert!(off.iter().all(|r| r["open"] == false));
    }

    #[test]
    fn the_check_says_why_tailscale_was_not_tried() {
        assert_eq!(tailnet_not_tried(true, false, Backend::None), None);
        assert_eq!(
            tailnet_not_tried(false, false, Backend::Builtin),
            Some("no_address")
        );
        assert_eq!(
            tailnet_not_tried(false, true, Backend::None),
            Some("device_off")
        );
        assert_eq!(tailnet_not_tried(false, true, Backend::System), None);
    }

    #[test]
    fn a_bad_request_is_refused_before_the_console_is_called() {
        let req = |v: Value| -> OpBody { serde_json::from_value(v).unwrap() };
        assert!(parse_op(&req(json!({ "op": "reboot" }))).is_err());
        assert!(parse_op(&req(json!({ "op": "enable", "control_url": "ftp://x" }))).is_err());
        assert!(parse_op(&req(json!({ "op": "ports", "extra_ports": "9132" }))).is_err());
        assert_eq!(
            parse_op(&req(json!({ "op": "disable" }))).unwrap(),
            tn::Op::Disable
        );
    }
}
