//! The audit log, as the sibling app's: every request that changes something (not a GET, not the
//! Remote Play controller's stream of input), with when, what, on which PS4, who asked (the app,
//! an AI assistant over MCP, the install queue, a schedule or Home Assistant) and how it ended.
//!
//! `GET /api/audit?limit=` → `{"entries":[{"at_ms","method","path","addr","via","status","ms"}]}`,
//! newest first. Kept in memory (the last [`KEEP`]) and in `<data>/audit.jsonl` (cut back to the
//! newest half when it passes [`FILE_MAX`]), so it outlives a restart. Only the route and the PS4's
//! address are kept: never a request's body, a password or a file's contents.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use axum::body::{to_bytes, Body};
use axum::extract::{Query, Request};
use axum::http::{header, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Entries kept in memory.
pub const KEEP: usize = 2000;
/// The file is cut back past this size.
pub const FILE_MAX: u64 = 4 << 20;
/// A JSON body larger than this is not read for its `addr`.
const BODY_PEEK: usize = 64 << 10;
/// The header an internal caller names itself with: "mcp", "queue", "schedule", "minion",
/// "home_assistant".
pub const VIA_HEADER: &str = "x-ps4upload-via";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub at_ms: u64,
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addr: Option<String>,
    pub via: String,
    pub status: u16,
    pub ms: u64,
}

struct Log {
    entries: VecDeque<Entry>,
    file: Option<PathBuf>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// Starts the log (once per process), reading what `<data>/audit.jsonl` already holds.
pub fn install(data_dir: Option<&std::path::Path>) {
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_some() {
        return;
    }
    let file = data_dir.map(|d| d.join("audit.jsonl"));
    let mut entries = VecDeque::new();
    if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
        for line in text.lines() {
            if let Ok(e) = serde_json::from_str::<Entry>(line) {
                entries.push_back(e);
            }
        }
        while entries.len() > KEEP {
            entries.pop_front();
        }
    }
    *g = Some(Log { entries, file });
}

/// Whether a request is one the log keeps.
pub fn recorded(method: &Method, path: &str) -> bool {
    if *method == Method::GET || *method == Method::HEAD || *method == Method::OPTIONS {
        return false;
    }
    let path = path.trim_end_matches('/');
    // What each window is doing, said again every few seconds; keeping a PS4 awake meanwhile.
    if path == "/api/mesh/activity" || path == "/api/ps4/power/tick" {
        return false;
    }
    // The controller's input arrives many times a second; the passcode and keyboard are typing.
    if path.starts_with("/api/ps4/rp/input")
        || path.starts_with("/api/ps4/pad/")
        || path == "/api/ps4/rp/keyboard"
        || path == "/api/ps4/rp/passcode"
    {
        return false;
    }
    path.starts_with("/api/") || path == "/mcp"
}

fn push(e: Entry) {
    crate::events::audit(&e);
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let Some(log) = g.as_mut() else { return };
    if let Some(f) = &log.file {
        if let Ok(line) = serde_json::to_string(&e) {
            let too_big = std::fs::metadata(f).is_ok_and(|m| m.len() > FILE_MAX);
            if too_big {
                // The newest half stays.
                let keep: Vec<String> = log
                    .entries
                    .iter()
                    .skip(log.entries.len() / 2)
                    .filter_map(|x| serde_json::to_string(x).ok())
                    .collect();
                let kept = keep.join("\n") + "\n";
                let _ = crate::settings_store::write_atomic(f, kept.as_bytes());
            }
            if let Ok(mut out) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(f)
            {
                let _ = writeln!(out, "{line}");
            }
        }
    }
    log.entries.push_back(e);
    while log.entries.len() > KEEP {
        log.entries.pop_front();
    }
}

/// The length of a request's body when it is known before it is read: what the client said, else
/// what the body itself knows (the engine's own callers send no `Content-Length`).
pub(crate) fn body_len(req: &Request) -> Option<u64> {
    use axum::body::HttpBody as _;
    req.headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .or_else(|| req.body().size_hint().exact())
}

/// Who may name itself as the asker: the engine's own callers.
fn is_via(v: &str) -> bool {
    matches!(
        v,
        "mcp" | "queue" | "schedule" | "minion" | "home_assistant"
    )
}

fn addr_in_query(q: Option<&str>) -> Option<String> {
    q?.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        matches!(k, "addr" | "console" | "host")
            .then(|| v.replace("%3A", ":").replace("%3a", ":"))
            // An address, as in a body: never a long text kept 2,000 times over.
            .filter(|v| !v.is_empty() && v.len() <= 64)
    })
}

fn addr_in_json(bytes: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    ["addr", "console", "host"]
        .iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_str()).map(str::to_string))
        .filter(|s| !s.is_empty() && s.len() <= 64)
}

/// The PS4s the changes running now are about (host, lower case), one entry each.
static CHANGING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A change that runs, until it is dropped: ended, or its caller went away.
pub(crate) struct Changing(Vec<String>);

impl Changing {
    pub(crate) fn begin(addrs: impl IntoIterator<Item = String>) -> Changing {
        let hosts: Vec<String> = addrs
            .into_iter()
            .map(|a| ps4upload_ava1::client::host_of(&a).to_ascii_lowercase())
            .collect();
        let mut g = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        g.extend(hosts.iter().cloned());
        Changing(hosts)
    }
}

impl Drop for Changing {
    fn drop(&mut self) {
        let mut g = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        for h in &self.0 {
            if let Some(at) = g.iter().position(|x| x == h) {
                g.swap_remove(at);
            }
        }
    }
}

/// Whether a change of the PS4 at `addr` runs now: a save copied by hand, files moved, a payload
/// sent... (What goes on after its answer, an upload or an install, has a list of its own.)
pub(crate) fn changing(addr: &str) -> bool {
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    CHANGING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&host)
}

/// How many changes of that PS4 run now.
pub(crate) fn changes(addr: &str) -> usize {
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    let g = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    g.iter().filter(|h| **h == host).count()
}

/// The other PS4 of a copy between two (`to`).
fn to_in_json(bytes: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let to = v.get("to")?.as_str()?;
    (!to.is_empty() && to.len() <= 64).then(|| to.to_string())
}

/// The middleware: records each request [`recorded`] says to keep.
pub async fn record(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    if !recorded(&method, &path) {
        return next.run(req).await;
    }
    let via = req
        .headers()
        .get(VIA_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|v| is_via(v))
        .unwrap_or(if path == "/mcp" { "mcp" } else { "app" })
        .to_string();
    let mut addr = addr_in_query(req.uri().query());
    let is_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let small = body_len(&req).is_some_and(|n| n <= BODY_PEEK as u64);
    let mut to = None;
    let req = if addr.is_none() && is_json && small {
        let (parts, body) = req.into_parts();
        match to_bytes(body, BODY_PEEK).await {
            Ok(bytes) => {
                addr = addr_in_json(&bytes);
                to = to_in_json(&bytes);
                Request::from_parts(parts, Body::from(bytes))
            }
            Err(_) => Request::from_parts(parts, Body::empty()),
        }
    } else {
        req
    };
    let started = Instant::now();
    // An automation's own requests are not work somebody else does there.
    let running = (via != "schedule").then(|| Changing::begin(addr.iter().cloned().chain(to)));
    let resp = next.run(req).await;
    drop(running);
    let at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    push(Entry {
        at_ms,
        method: method.to_string(),
        path,
        addr,
        via,
        status: resp.status().as_u16(),
        ms: started.elapsed().as_millis() as u64,
    });
    resp
}

#[derive(Deserialize)]
pub struct ListQuery {
    limit: Option<usize>,
}

/// `GET /api/audit?limit=`
pub async fn list(Query(q): Query<ListQuery>) -> Response {
    let limit = q.limit.unwrap_or(500).clamp(1, KEEP);
    let g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let entries: Vec<Entry> = g
        .as_ref()
        .map(|l| l.entries.iter().rev().take(limit).cloned().collect())
        .unwrap_or_default();
    Json(json!({ "entries": entries })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_own_callers_are_named() {
        for v in ["mcp", "queue", "schedule", "minion", "home_assistant"] {
            assert!(is_via(v), "{v}");
        }
        assert!(!is_via("app") && !is_via("") && !is_via("someone"));
    }

    /// A schedule's or an assistant's call has no connection and no `Content-Length`: its PS4 is
    /// in the log all the same, and the route still gets the whole body.
    #[tokio::test]
    async fn an_in_process_call_is_kept_with_its_ps4() {
        use tower::ServiceExt as _;
        install(None);
        let app = axum::Router::new()
            .route(
                "/api/audit-in-process",
                axum::routing::post(|body: String| async move { body }),
            )
            .layer(axum::middleware::from_fn(record));
        let sent = r#"{"addr":"192.0.2.78"}"#;
        let req = Request::post("/api/audit-in-process")
            .header(header::CONTENT_TYPE, "application/json")
            .header(VIA_HEADER, "schedule")
            .body(Body::from(sent))
            .unwrap();
        assert!(!req.headers().contains_key(header::CONTENT_LENGTH));
        let back = app.oneshot(req).await.unwrap().into_body();
        assert_eq!(to_bytes(back, 1024).await.unwrap(), sent);
        let g = LOG.lock().unwrap();
        let e = g
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .find(|e| e.path == "/api/audit-in-process")
            .unwrap();
        assert_eq!(e.addr.as_deref(), Some("192.0.2.78"));
        assert_eq!(e.via, "schedule");
    }

    #[test]
    fn only_changes_are_kept_and_not_the_controller_stream() {
        assert!(recorded(&Method::POST, "/api/ps4/fs/delete"));
        assert!(recorded(&Method::DELETE, "/api/sources/x"));
        assert!(!recorded(&Method::GET, "/api/ps4/fs/list"));
        assert!(!recorded(&Method::POST, "/api/ps4/rp/input"));
        assert!(!recorded(&Method::POST, "/api/ps4/rp/passcode"));
        assert!(!recorded(&Method::POST, "/api/ps4/power/tick"));
        assert!(recorded(&Method::POST, "/api/ps4/power"));
        assert!(!recorded(&Method::POST, "/index.html"));
    }

    #[test]
    fn the_ps4_is_read_from_the_query_or_the_json() {
        assert_eq!(
            addr_in_query(Some("x=1&addr=192.0.2.10")).as_deref(),
            Some("192.0.2.10")
        );
        assert_eq!(addr_in_query(Some("x=1")), None);
        assert_eq!(
            addr_in_json(br#"{"addr":"192.0.2.10","path":"/data"}"#).as_deref(),
            Some("192.0.2.10")
        );
        assert_eq!(addr_in_json(b"not json"), None);
    }
}
