//! The engine's MCP (Model Context Protocol) server: agents drive PS4Upload through it, with
//! nothing extra to install, wherever the engine runs (the desktop app's engine, the Docker images).
//!
//! * `http.rs`: `POST /mcp`, behind the same guard as the API (`net::guard`: this computer and
//!   `PS4UPLOAD_ALLOW_IP`, and no page from another site).
//! * `stdio.rs`: `ps4upload-engine mcp`, a pure bridge from a client's stdio to that endpoint.
//!   It never runs an engine of its own: the running engine is the one that talks to the PS4s.
//! * `dispatch.rs`: the protocol's methods, for both eras of the protocol (see below).
//! * `tools/`, `resources.rs`, `prompts.rs`: what the methods offer.
//!
//! The server is stateless. Two eras of the protocol are answered side by side, per request: the
//! modern revision (2026-07-28: every request carries its version and capabilities in
//! `params._meta`, and its method and target in HTTP headers) and the initialize-based legacy
//! revisions (2024-11-05 to 2025-11-25).
//!
//! Tools call the engine's HTTP API in-process ([`McpState::api_call`]): a clone of the router,
//! so a tool and a script see the same behaviour and the same errors, and nothing is written
//! twice.

pub(crate) mod access;
mod ask;
pub(crate) mod catalog_routes;
mod dispatch;
mod http;
mod jsonrpc;
mod prompts;
mod resources;
pub(crate) mod stdio;
mod tools;

#[cfg(test)]
mod tests;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::Router;
use futures_util::StreamExt as _;
use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tower::ServiceExt as _;

pub(crate) use http::router;

/// Largest answer of the API a tool takes in. Above this it says so: the route is for a script.
const MAX_REPLY_BYTES: usize = 32 * 1024 * 1024;
/// How long reading an answer's body may take once the route has answered. The handlers answer
/// when their work is done, so this only ever waits on a body that is sent slowly.
const REPLY_BODY_WAIT: Duration = Duration::from_secs(300);

/// Everything the MCP routes share. Cheap to clone.
#[derive(Clone)]
pub(crate) struct McpState(Arc<Inner>);

struct Inner {
    /// The engine's API, with its state: what tools call.
    api: Router,
    /// Whether agents may change things (`access.rs`): read when each call runs.
    access: access::AgentAccess,
    /// Questions put to the person before a tool that can lose something (`ask.rs`).
    asks: ask::Asks,
}

impl McpState {
    /// `api` is the engine's API router, already holding its state; `data_dir` is where the
    /// owner's switch for agents is kept (none: in memory).
    pub(crate) fn new(api: Router, data_dir: Option<&Path>) -> Self {
        Self::build(api, access::AgentAccess::from_environment(data_dir))
    }

    fn build(api: Router, access: access::AgentAccess) -> Self {
        Self(Arc::new(Inner {
            api,
            access,
            asks: ask::Asks::from_environment(),
        }))
    }

    /// Agents may only look: anything that can change something is refused. Read at call time:
    /// the owner can flip it in the app while the engine runs.
    pub(crate) fn read_only(&self) -> bool {
        self.0.access.read_only()
    }

    pub(crate) fn access(&self) -> &access::AgentAccess {
        &self.0.access
    }

    pub(crate) fn asks(&self) -> &ask::Asks {
        &self.0.asks
    }

    /// The request for one call of the engine's API, or why it cannot be made.
    fn request(
        &self,
        caller: &Caller,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Request<Body>, String> {
        let label = format!("{method} {path}");
        // Every in-process call passes here (curated tools, resources, api_request): none may reach
        // the switch that decides what agents may do, however the path is written. The route is
        // also mounted outside the router this calls, so it would not be found anyway.
        if catalog_routes::reaches_agent_access(path) {
            return Err(format!(
                "{label} is refused: whether agents can change things is the owner's to decide, \
                 in the app under MCP & API › Connect an agent."
            ));
        }
        // Nor the owner's experimental switches (launching games can crash the PS4).
        if catalog_routes::reaches_experimental(path) {
            return Err(format!(
                "{label} is refused: experimental features are the owner's to turn on, in the app \
                 under Settings › Experimental."
            ));
        }
        // Nor who may open Minion, the PS4 browser pages (minion module).
        if catalog_routes::reaches_minion_settings(path) {
            return Err(format!(
                "{label} is refused: whether a PS4 browser may open Minion is the owner's to \
                 decide, in the app under Settings."
            ));
        }
        // Nor Minion on a PS4 itself: turning it on or off, or letting other devices open it.
        if catalog_routes::changes_ps4_minion(method.as_str(), path) {
            return Err(format!(
                "{label} is refused: Minion on the PS4, and whether other devices may open it, \
                 is the owner's to decide, in the app under Settings › This PS4 › Minion."
            ));
        }
        // Nor where the alerts go: that holds secrets, and each message leaves the house.
        if catalog_routes::changes_alerts(method.as_str(), path) {
            return Err(format!(
                "{label} is refused: where alerts go is the owner's to decide, in the app under \
                 Settings › Notifications."
            ));
        }
        // Nor the Home Assistant connection, for the same reason.
        if catalog_routes::changes_home_assistant(method.as_str(), path) {
            return Err(format!(
                "{label} is refused: what Home Assistant sees and may do is the owner's to \
                 decide, in the app under Settings › Home Assistant."
            ));
        }
        // Nor what a PS4 keeps that holds keys: saved PS4s, settings backups, drive passwords.
        if catalog_routes::reaches_a_key_document(path, query, body) {
            return Err(format!(
                "{label} is refused: that document holds keys or passwords. drive_list says what \
                 drives there are."
            ));
        }
        // The engine's guard stands in front of `/mcp`, not of the API a tool calls: what it keeps
        // to this computer is kept here too.
        if catalog_routes::reaches_strict_local(path)
            && !caller.peer.ip().to_canonical().is_loopback()
        {
            return Err(format!(
                "{label} is refused: only the computer the engine runs on may use this route."
            ));
        }
        let mut builder = Request::builder()
            .method(method)
            .uri(with_query(path, query))
            .header(header::HOST, caller.host.clone())
            .header(crate::audit::VIA_HEADER, "mcp");
        let request_body = match body {
            Some(json) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let mut request = builder
            .body(request_body)
            .map_err(|e| format!("{label} cannot be asked for: {e}"))?;
        request.extensions_mut().insert(ConnectInfo(caller.peer));
        Ok(request)
    }

    /// One call of the engine's API, in-process. `Err` is a sentence for the user: the call could
    /// not be made, or its answer cannot be carried by a tool. A route's own failure (any status)
    /// is an `Ok` reply.
    pub(crate) async fn api_call(
        &self,
        caller: &Caller,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<ApiReply, String> {
        let label = format!("{method} {path}");
        let hide_links = catalog_routes::is_share_read(method.as_str(), path);
        let hide_sign_in = catalog_routes::may_hold_sign_in(path);
        let hide_cloud_sign_in = catalog_routes::may_hold_cloud_sign_in(path);
        let request = self.request(caller, method, path, query, body)?;
        let response = self
            .0
            .api
            .clone()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});

        let (parts, body) = response.into_parts();
        let content_type = parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        if answers_a_stream(&content_type) {
            return Err(format!(
                "{label} answers a live stream ({content_type}), which a tool call cannot carry: \
                 read that URL directly from the engine."
            ));
        }
        let body =
            match tokio::time::timeout(REPLY_BODY_WAIT, to_bytes(body, MAX_REPLY_BYTES)).await {
                Ok(Ok(bytes)) => bytes,
                Ok(Err(_)) => {
                    return Err(format!(
                    "The answer to {label} is too large for a tool call (over {} MiB): read that \
                     URL directly from the engine.",
                    MAX_REPLY_BYTES / (1024 * 1024)
                ))
                }
                Err(_) => {
                    return Err(format!(
                        "The answer to {label} did not finish within {} s.",
                        REPLY_BODY_WAIT.as_secs()
                    ))
                }
            };
        let body = match serde_json::from_slice::<Value>(&body) {
            Ok(mut v) if hide_links => {
                catalog_routes::without_share_links(&mut v);
                Bytes::from(v.to_string())
            }
            Ok(mut v) if hide_sign_in => {
                catalog_routes::without_sign_in_links(&mut v);
                Bytes::from(v.to_string())
            }
            Ok(mut v) if hide_cloud_sign_in => {
                catalog_routes::without_cloud_sign_in(path, &mut v);
                Bytes::from(v.to_string())
            }
            _ if hide_links || hide_sign_in => Bytes::new(),
            _ => body,
        };
        Ok(ApiReply {
            status: parts.status,
            content_type,
            body,
        })
    }

    /// A `GET` whose answer, when it succeeds, is written to `dest` on this computer as it comes,
    /// whatever its size (a file read from the PS4). A failure's answer comes back read in full;
    /// `dest` is then left alone. `Ok((reply, bytes))`: `reply.body` is empty on success.
    pub(crate) async fn api_download(
        &self,
        caller: &Caller,
        path: &str,
        query: &[(&str, String)],
        dest: &Path,
    ) -> Result<(ApiReply, u64), String> {
        let label = format!("GET {path}");
        let request = self.request(caller, Method::GET, path, query, None)?;
        let response = self
            .0
            .api
            .clone()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        let (parts, body) = response.into_parts();
        let content_type = parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        if !parts.status.is_success() {
            let body = to_bytes(body, MAX_REPLY_BYTES).await.unwrap_or_default();
            return Ok((
                ApiReply {
                    status: parts.status,
                    content_type,
                    body,
                },
                0,
            ));
        }
        // A new file only: never one that is already there.
        let partial = partial_path(dest);
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .await
            .map_err(|e| format!("Cannot write {}: {e}", partial.display()))?;
        let mut written = 0u64;
        let mut stream = body.into_data_stream();
        let outcome: Result<(), String> = async {
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| format!("{label} stopped: {e}"))?;
                file.write_all(&chunk)
                    .await
                    .map_err(|e| format!("Cannot write {}: {e}", partial.display()))?;
                written += chunk.len() as u64;
            }
            file.flush()
                .await
                .map_err(|e| format!("Cannot write {}: {e}", partial.display()))?;
            Ok(())
        }
        .await;
        drop(file);
        if let Err(problem) = outcome {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(problem);
        }
        // Renamed into place only when whole, and still never over a file that appeared meanwhile.
        if tokio::fs::try_exists(dest).await.unwrap_or(true) {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(format!(
                "{} appeared while the download ran: nothing was replaced.",
                dest.display()
            ));
        }
        if let Err(e) = tokio::fs::rename(&partial, dest).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(format!("Cannot write {}: {e}", dest.display()));
        }
        Ok((
            ApiReply {
                status: parts.status,
                content_type,
                body: Bytes::new(),
            },
            written,
        ))
    }
}

/// Where a download is written until it is whole: beside `dest`, so the rename stays on one drive.
fn partial_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string());
    dest.with_file_name(format!(".{name}.{}.part", std::process::id()))
}

/// An answer that never ends, or that only makes sense as one.
fn answers_a_stream(content_type: &str) -> bool {
    let kind = content_type.trim_start().to_ascii_lowercase();
    kind.starts_with("text/event-stream") || kind.starts_with("video/")
}

/// Who a call of the API is made for: the peer and `Host` of the request that asked for it.
#[derive(Clone)]
pub(crate) struct Caller {
    peer: SocketAddr,
    host: HeaderValue,
}

impl Caller {
    /// The address a call came from, without its port.
    pub(crate) fn address(&self) -> String {
        self.peer.ip().to_string()
    }

    /// This computer, as a local script addresses it. For a call no connection stands behind.
    pub(crate) fn local() -> Self {
        Self {
            peer: SocketAddr::from(([127, 0, 0, 1], 1)),
            host: HeaderValue::from_static("127.0.0.1"),
        }
    }

    /// The caller behind an HTTP request: its real peer and `Host` go along.
    pub(crate) fn of(parts: &Parts) -> Self {
        let local = Self::local();
        Self {
            peer: parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map_or(local.peer, |info| info.0),
            host: parts
                .headers
                .get(header::HOST)
                .cloned()
                .unwrap_or(local.host),
        }
    }
}

/// A route's answer, read in full.
#[derive(Debug)]
pub(crate) struct ApiReply {
    pub status: StatusCode,
    pub content_type: String,
    pub body: Bytes,
}

impl ApiReply {
    pub(crate) fn is_success(&self) -> bool {
        self.status.is_success()
    }

    pub(crate) fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// `path?a=1&b=2`, values percent-encoded.
fn with_query(path: &str, query: &[(&str, String)]) -> String {
    let mut uri = path.to_string();
    for (i, (key, value)) in query.iter().enumerate() {
        uri.push(if i == 0 { '?' } else { '&' });
        uri.push_str(&encode_component(key));
        uri.push('=');
        uri.push_str(&encode_component(value));
    }
    uri
}

/// A value's percent-encoded form, for a query or one path segment: nothing in it can end the
/// segment or start another.
pub(crate) fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn query_values_cannot_change_the_request() {
        assert_eq!(
            with_query(
                "/api/ps4/fs/list",
                &[("path", "/data/a b&c=d".into()), ("addr", "[::1]".into())]
            ),
            "/api/ps4/fs/list?path=%2Fdata%2Fa%20b%26c%3Dd&addr=%5B%3A%3A1%5D"
        );
        assert_eq!(with_query("/api/transfers", &[]), "/api/transfers");
        assert_eq!(encode_component("a/../b?c"), "a%2F..%2Fb%3Fc");
        assert_eq!(encode_component("ゲ"), "%E3%82%B2");
    }

    #[test]
    fn a_live_stream_is_recognised_by_its_type() {
        assert!(answers_a_stream("text/event-stream"));
        assert!(answers_a_stream("video/mp2t"));
        assert!(!answers_a_stream("application/json"));
        assert!(!answers_a_stream("image/png"));
        assert!(!answers_a_stream(""));
    }

    #[test]
    fn a_partial_download_sits_beside_its_file() {
        let partial = partial_path(Path::new("/tmp/x/game.pkg"));
        assert_eq!(partial.parent(), Some(Path::new("/tmp/x")));
        assert!(partial
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".game.pkg."));
    }
}
