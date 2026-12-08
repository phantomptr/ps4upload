//! PS4Upload's engine: a small HTTP API on 127.0.0.1:19123 (`PS4UPLOAD_ENGINE_PORT`) that the app
//! talks to, and that talks to the PS4 (DDP discovery, the payload loader, the helper over AVA1).
//!
//! No authentication (the owner's choice): it listens on loopback only.
//!
//! Errors are JSON: `{"error": "<message>"}`, plus `"reason": "<token>"` when the client can act
//! on it (`helper_not_running`, `not_paired`, `wrong_console`, `unreachable`, ...).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ps4upload_ava1::{classify, gen, Client};
use ps4upload_core::payload::{self, Lifecycle, Shutdown};
use serde::Deserialize;
use serde_json::json;

/// The engine's default port (PS5Upload's is 19113, so both run on one computer).
pub const DEFAULT_PORT: u16 = 19123;
pub const PORT_ENV: &str = "PS4UPLOAD_ENGINE_PORT";
/// Where the helper ELF is when a send has no body: this file, else `ps4upload.elf` next to the
/// engine's executable.
pub const HELPER_ELF_ENV: &str = "PS4UPLOAD_HELPER_ELF";
pub const HELPER_FILE_NAME: &str = "ps4upload.elf";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long discovery listens for answers by default, and at most.
const DISCOVER_DEFAULT: Duration = Duration::from_millis(1500);
const DISCOVER_MAX: Duration = Duration::from_secs(5);

/// What the handlers share.
#[derive(Clone)]
pub struct AppState {
    /// This engine's AVA1 side; `None` without a data folder (every helper call then fails).
    pub client: Option<Arc<Client>>,
    /// Discovery's targets and the socket it sends from. `None` = the real broadcast; tests
    /// point it at a stand-in on loopback.
    pub discover: Option<(Vec<SocketAddr>, String)>,
    /// The payload send's timings (tests shorten them).
    pub lifecycle: Arc<Lifecycle>,
    /// The helper sent when `/api/payload/send` has no body.
    pub helper_elf: Option<PathBuf>,
}

impl AppState {
    /// The engine's state: the AVA1 identity in `<data dir>/ava`.
    pub fn from_env() -> AppState {
        let client = match ps4upload_core::state_dir::state_dir() {
            Some(dir) => match Client::open(&dir.join("ava")) {
                Ok(c) => Some(Arc::new(c)),
                Err(e) => {
                    ps4upload_core::clog!(
                        Error,
                        "ava1",
                        "no AVA1 identity in {}: {e}",
                        dir.display()
                    );
                    None
                }
            },
            None => {
                ps4upload_core::clog!(
                    Error,
                    "ava1",
                    "no data folder (set {} or HOME): the helper cannot be reached",
                    ps4upload_core::state_dir::DATA_DIR_ENV
                );
                None
            }
        };
        AppState {
            client,
            discover: None,
            lifecycle: Arc::new(Lifecycle::default()),
            helper_elf: helper_elf_path(),
        }
    }
}

/// `PS4UPLOAD_HELPER_ELF`, else `ps4upload.elf` beside the executable, when it exists.
pub fn helper_elf_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(HELPER_ELF_ENV).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(HELPER_FILE_NAME);
    p.is_file().then_some(p)
}

/// The port from `PS4UPLOAD_ENGINE_PORT`, else [`DEFAULT_PORT`].
pub fn port_from_env() -> u16 {
    std::env::var(PORT_ENV)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// A JSON error: `{"error": msg}`.
pub fn json_err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

/// A failed helper call: 502 with the message and its reason token.
fn ava1_err(e: &ava1::Ava1Error) -> Response {
    let f = classify(e);
    let code = match f.reason {
        ps4upload_ava1::client::REFUSED => StatusCode::UNPROCESSABLE_ENTITY,
        // Not on this helper: the feature is unavailable, the console is fine.
        ps4upload_ava1::client::UNSUPPORTED => StatusCode::NOT_IMPLEMENTED,
        _ => StatusCode::BAD_GATEWAY,
    };
    (
        code,
        Json(json!({ "error": f.message, "reason": f.reason })),
    )
        .into_response()
}

fn no_client() -> Response {
    json_err(
        StatusCode::SERVICE_UNAVAILABLE,
        "the engine has no data folder, so it has no AVA1 identity (set PS4UPLOAD_DATA_DIR)",
    )
}

/// The routes.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/version", get(version))
        .route("/api/consoles/discover", get(discover))
        .route("/api/ps4/status", get(ps4_status))
        .route("/api/ps4/shutdown", post(ps4_shutdown))
        .route("/api/ps4/fs/list", get(fs_list))
        .route(
            "/api/payload/send",
            post(payload_send).layer(DefaultBodyLimit::max(
                payload::PAYLOAD_MAX_BYTES as usize + 1,
            )),
        )
        .layer(cors())
        .with_state(state)
}

/// The app's own pages may call the API from the browser side: the desktop app's WebView
/// (`tauri://localhost`, `http(s)://tauri.localhost`) and the dev server on 1430. Any other site
/// gets no CORS headers, so a web page can't drive the engine from a user's browser.
pub const ALLOWED_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "http://127.0.0.1:1430",
    "http://localhost:1430",
];

fn cors() -> tower_http::cors::CorsLayer {
    use axum::http::{header, HeaderValue, Method};
    tower_http::cors::CorsLayer::new()
        .allow_origin(
            ALLOWED_ORIGINS
                .iter()
                .filter_map(|o| HeaderValue::from_str(o).ok())
                .collect::<Vec<_>>(),
        )
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE])
}

/// Serves the API on `listener` until the task is dropped.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    axum::serve(listener, router(state)).await
}

/// `GET /api/version`
async fn version() -> Json<serde_json::Value> {
    Json(json!({ "name": "ps4upload-engine", "version": VERSION }))
}

#[derive(Deserialize)]
struct DiscoverQuery {
    timeout_ms: Option<u64>,
}

/// `GET /api/consoles/discover?timeout_ms=` — the PS4s that answer DDP on UDP 987.
async fn discover(State(st): State<AppState>, Query(q): Query<DiscoverQuery>) -> Response {
    let wait = q
        .timeout_ms
        .map(Duration::from_millis)
        .unwrap_or(DISCOVER_DEFAULT)
        .min(DISCOVER_MAX);
    let r = tokio::task::spawn_blocking(move || match st.discover {
        Some((targets, bind)) => ps4upload_core::ddp::discover_at(&targets, &bind, wait),
        None => ps4upload_core::ddp::discover(wait),
    })
    .await;
    match r {
        Ok(Ok(found)) => Json(json!({ "consoles": found })).into_response(),
        Ok(Err(e)) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

fn need_addr(addr: Option<String>) -> Option<String> {
    addr.map(|a| a.trim().to_string()).filter(|a| !a.is_empty())
}

fn missing_addr() -> Response {
    json_err(StatusCode::BAD_REQUEST, "missing addr")
}

/// `GET /api/ps4/status?addr=` — the helper's `node.status`.
async fn ps4_status(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client else {
        return no_client();
    };
    match c.node_status(&addr).await {
        Ok(s) => Json(status_json(&s)).into_response(),
        Err(e) => ava1_err(&e),
    }
}

/// The PS4 helper sends ps5upload's typed reply: its firmware ("9.00") is in the field named
/// `ps5_kernel`, and `caps` is JSON (`{"platform":"ps4","fw":"9.00","data":1}`), passed on as an
/// object (as text if it does not parse).
fn status_json(s: &gen::NodeStatus) -> serde_json::Value {
    let caps = s
        .caps
        .as_deref()
        .map(|c| serde_json::from_str::<serde_json::Value>(c).unwrap_or_else(|_| json!(c)));
    let platform = caps
        .as_ref()
        .and_then(|c| c.get("platform"))
        .and_then(|p| p.as_str())
        .unwrap_or("ps4")
        .to_string();
    json!({
        "connected": true,
        "platform": platform,
        "version": s.version,
        "firmware": s.ps5_kernel,
        "instance_id": s.instance_id,
        "started_at_unix": s.started_at_unix,
        "command_count": s.command_count,
        "startup_reason": s.startup_reason,
        "ucred_elevated": s.ucred_elevated != 0,
        "max_transfer_streams": s.max_transfer_streams,
        "prior_instance": s.prior_instance,
        "caps": caps,
    })
}

/// `POST /api/ps4/shutdown?addr=` — asks the helper to exit.
async fn ps4_shutdown(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client else {
        return no_client();
    };
    match c.node_shutdown(&addr).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    offset: Option<u32>,
    limit: Option<u16>,
}

fn kind_name(k: u8) -> &'static str {
    match k {
        gen::ENTRY_FILE => "file",
        gen::ENTRY_DIR => "dir",
        gen::ENTRY_LINK => "link",
        gen::ENTRY_OTHER => "other",
        _ => "unknown",
    }
}

/// `GET /api/ps4/fs/list?addr=&path=[&offset=&limit=]` — one page of a folder.
async fn fs_list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(path) = q.path.filter(|p| p.starts_with('/')) else {
        return json_err(StatusCode::BAD_REQUEST, "path must be absolute");
    };
    let Some(c) = st.client else {
        return no_client();
    };
    match c
        .fs_list(&addr, &path, q.offset.unwrap_or(0), q.limit.unwrap_or(0))
        .await
    {
        Ok(r) => {
            let entries: Vec<_> = r
                .entries
                .iter()
                .map(|e| {
                    json!({
                        "name": e.name,
                        "kind": kind_name(e.kind),
                        "size": e.size,
                        "mtime": e.mtime,
                        "mode": e.mode,
                    })
                })
                .collect();
            Json(json!({
                "path": path,
                "entries": entries,
                "more": r.more != 0,
                "total_scanned": r.total_scanned,
            }))
            .into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
struct SendQuery {
    host: Option<String>,
    port: Option<u16>,
}

/// The `node.shutdown` the payload send uses to stop a running helper (on its own thread).
fn shutdown_hook(client: Option<Arc<Client>>) -> Shutdown {
    let handle = tokio::runtime::Handle::current();
    Arc::new(move |host: &str| match &client {
        Some(c) => handle.block_on(c.node_shutdown(host)).is_ok(),
        None => false,
    })
}

/// The stamp a helper image gets: this engine's key and a launch token.
fn stamp_with(client: Option<Arc<Client>>) -> impl FnMut(&mut Vec<u8>) {
    move |v: &mut Vec<u8>| {
        let why = match &client {
            Some(c) => c.stamp_helper(v).err(),
            None => Some("no AVA1 identity".to_string()),
        };
        if let Some(why) = why {
            ps4upload_core::clog!(Warn, "payload", "helper sent unstamped: {why}");
        }
    }
}

/// `POST /api/payload/send?host=&port=` — the body (an ELF) to the loader, or the helper when
/// the body is empty. Port defaults to 9021.
async fn payload_send(
    State(st): State<AppState>,
    Query(q): Query<SendQuery>,
    body: Bytes,
) -> Response {
    let Some(host) = need_addr(q.host) else {
        return missing_addr();
    };
    let port = q.port.unwrap_or(ps4upload_core::LOADER_PORT);
    let image = if body.is_empty() {
        let Some(path) = st.helper_elf.clone() else {
            return json_err(
                StatusCode::NOT_FOUND,
                format!("no helper to send: put {HELPER_FILE_NAME} next to the engine or set {HELPER_ELF_ENV}"),
            );
        };
        match tokio::fs::read(&path).await {
            Ok(b) => b,
            Err(e) => {
                return json_err(
                    StatusCode::NOT_FOUND,
                    format!("read {}: {e}", path.display()),
                )
            }
        }
    } else {
        body.to_vec()
    };
    if let Err(e) = payload::check_image(&image, st.lifecycle.max_bytes) {
        return json_err(StatusCode::BAD_REQUEST, e);
    }
    let shutdown = shutdown_hook(st.client.clone());
    let mut stamp = stamp_with(st.client.clone());
    let lc = st.lifecycle.clone();
    let r = tokio::task::spawn_blocking(move || {
        payload::send_payload_with(&host, port, &image, &mut stamp, shutdown, &lc)
    })
    .await;
    match r {
        Ok(Ok(sent)) => Json(json!({
            "ok": true,
            "bytes": sent.bytes,
            "helper": sent.helper,
            "evicted": sent.evicted,
            "status": sent.status,
        }))
        .into_response(),
        Ok(Err(e)) => json_err(StatusCode::BAD_GATEWAY, e),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `ps4upload-engine send-payload --host <ip> --port <port> <elf>`: one send from the command
/// line, the same way the API sends. Returns the process exit code.
pub fn send_payload_cli(args: &[String]) -> i32 {
    let mut host = None;
    let mut port = ps4upload_core::LOADER_PORT;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--host" => host = it.next().cloned(),
            "--port" => match it.next().and_then(|p| p.parse().ok()) {
                Some(p) => port = p,
                None => {
                    eprintln!("--port needs a number");
                    return 2;
                }
            },
            f if !f.starts_with("--") && file.is_none() => file = Some(f.to_string()),
            other => {
                eprintln!("unknown argument {other}\n{USAGE}");
                return 2;
            }
        }
    }
    let (Some(host), Some(file)) = (host, file) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return 1;
        }
    };
    let st = AppState::from_env();
    let r = rt.block_on(async move {
        let shutdown = shutdown_hook(st.client.clone());
        let mut stamp = stamp_with(st.client.clone());
        tokio::task::spawn_blocking(move || {
            payload::send_payload_file(&host, port, &file, &mut stamp, shutdown)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
    });
    match r {
        Ok(sent) => {
            println!("{}", sent.status);
            0
        }
        Err(e) => {
            eprintln!("send failed: {e}");
            1
        }
    }
}

pub const USAGE: &str = "usage:
  ps4upload-engine                       serve the API on 127.0.0.1:19123 (PS4UPLOAD_ENGINE_PORT)
  ps4upload-engine send-payload --host <ip> [--port 9021] <file.elf>";

#[cfg(test)]
mod tests;
