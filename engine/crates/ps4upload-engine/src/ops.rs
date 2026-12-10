//! One way to run any slow call and watch it: `Prefer: respond-async` on an `/api/*` POST.
//!
//! The layer runs the route on a task of its own and answers `202 {"op_id": "..."}` at once
//! (with `Location: /api/ops/<id>` and `Preference-Applied: respond-async`). `GET /api/ops/{id}`
//! then says `{status: running|done, http_status, body}`: the answer the route would have given.
//! No reverse proxy or client timeout can cut a long call off, and nothing about a route changes
//! unless a caller asks. Each start and end is also an `op` event (`events.rs`).
//!
//! `POST /api/ops/{id}/cancel` stops waiting: the route's task is dropped, and what the PS4 was
//! already doing may still finish there (a helper call cannot be recalled).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body};
use axum::extract::{MatchedPath, OriginalUri, Path, Query, Request};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::task::AbortHandle;

use crate::api_err;

/// At most this many operations are remembered; the oldest finished ones go first.
pub const MAX_OPS: usize = 256;
/// A finished operation is kept this long.
pub const KEEP_FINISHED: Duration = Duration::from_secs(3600);
/// A request body bigger than this is refused with `Prefer: respond-async` (it is held while the
/// task runs). Uploads go through the transfer routes, which report their own progress.
const MAX_REQUEST_BODY: usize = 64 << 20;
/// One answer kept in full up to this size.
const MAX_RESPONSE_BODY: usize = 4 << 20;

#[derive(Debug)]
struct Op {
    id: String,
    method: String,
    path: String,
    started_at_ms: u64,
    finished_at_ms: Option<u64>,
    finished: Option<Instant>,
    http_status: Option<u16>,
    body: Value,
    body_truncated: bool,
    abandoned: bool,
    abort: Option<AbortHandle>,
}

impl Op {
    fn status(&self) -> &'static str {
        if self.finished.is_some() {
            "done"
        } else {
            "running"
        }
    }

    fn summary(&self) -> Value {
        let mut v = json!({
            "id": self.id,
            "op_id": self.id,
            "status": self.status(),
            "http_status": self.http_status,
            "method": self.method,
            "path": self.path,
            "started_at_ms": self.started_at_ms,
            "finished_at_ms": self.finished_at_ms,
        });
        if self.abandoned {
            v["abandoned"] = json!(true);
        }
        v
    }

    fn full(&self) -> Value {
        let mut v = self.summary();
        v["body"] = self.body.clone();
        if self.body_truncated {
            v["body_truncated"] = json!(true);
        }
        v
    }
}

/// The operations this engine remembers.
#[derive(Default)]
pub struct OpRegistry {
    ops: Mutex<HashMap<String, Op>>,
}

fn registry() -> &'static OpRegistry {
    static REG: OnceLock<OpRegistry> = OnceLock::new();
    REG.get_or_init(OpRegistry::default)
}

fn new_op_id() -> String {
    let mut b = [0u8; 12];
    if getrandom::fill(&mut b).is_err() {
        // A clock and a counter are unique enough for ids kept an hour.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        b[..8].copy_from_slice(&crate::logs::now_ms().to_le_bytes());
        b[8..].copy_from_slice(&(n as u32).to_le_bytes());
    }
    format!("op-{}", ava1::hex::encode(&b))
}

impl OpRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Op>> {
        self.ops.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Room for one more, or false when every slot is still running.
    fn insert(&self, op: Op) -> bool {
        let mut g = self.lock();
        prune(&mut g, Instant::now());
        if g.len() >= MAX_OPS {
            return false;
        }
        g.insert(op.id.clone(), op);
        true
    }

    fn set_abort(&self, id: &str, abort: AbortHandle) {
        if let Some(op) = self.lock().get_mut(id) {
            op.abort = Some(abort);
        }
    }

    /// Records the answer. An operation already done (abandoned) keeps its record.
    fn finish(&self, id: &str, status: StatusCode, body: Value, truncated: bool) {
        let mut g = self.lock();
        let Some(op) = g.get_mut(id) else { return };
        if op.finished.is_some() {
            return;
        }
        op.finished = Some(Instant::now());
        op.finished_at_ms = Some(crate::logs::now_ms());
        op.http_status = Some(status.as_u16());
        op.body = body;
        op.body_truncated = truncated;
        op.abort = None;
        let event = op.summary();
        drop(g);
        crate::events::emit("op", Some(format!("op:{id}")), &event, None);
    }

    fn get(&self, id: &str) -> Option<Value> {
        let mut g = self.lock();
        prune(&mut g, Instant::now());
        g.get(id).map(Op::full)
    }

    fn list(&self) -> Vec<(u64, Value)> {
        let mut g = self.lock();
        prune(&mut g, Instant::now());
        g.values().map(|o| (o.started_at_ms, o.summary())).collect()
    }
}

/// Finished operations past their time, then the oldest finished ones past the count. A running
/// one is never dropped: nothing else knows about it.
fn prune(ops: &mut HashMap<String, Op>, now: Instant) {
    ops.retain(|_, o| {
        o.finished
            .is_none_or(|t| now.saturating_duration_since(t) < KEEP_FINISHED)
    });
    if ops.len() < MAX_OPS {
        return;
    }
    let mut done: Vec<(Instant, String)> = ops
        .values()
        .filter_map(|o| o.finished.map(|t| (t, o.id.clone())))
        .collect();
    done.sort();
    for (_, id) in done {
        if ops.len() < MAX_OPS {
            break;
        }
        ops.remove(&id);
    }
}

/// `Prefer: respond-async`, among any other preferences (RFC 7240: comma-separated, each with
/// optional `;` parameters, not case-sensitive).
pub fn prefers_async(headers: &HeaderMap) -> bool {
    headers
        .get_all("prefer")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|p| {
            p.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("respond-async")
        })
}

/// An answer as `{status, body}` holds it: its JSON, or its text.
async fn read_answer(resp: Response) -> (StatusCode, Value, bool) {
    let status = resp.status();
    match to_bytes(resp.into_body(), MAX_RESPONSE_BODY).await {
        Ok(b) => {
            let body = match serde_json::from_slice::<Value>(&b) {
                Ok(v) => v,
                Err(_) if b.is_empty() => Value::Null,
                Err(_) => Value::String(String::from_utf8_lossy(&b).into_owned()),
            };
            (status, body, false)
        }
        Err(_) => (status, Value::Null, true),
    }
}

/// The layer (see the module comment). Inside the network guard, so a refused caller starts
/// nothing, and outside the audit log, so the log shows the route's real answer.
pub async fn respond_async(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let eligible = req.method() == Method::POST
        && prefers_async(req.headers())
        && path.starts_with("/api/")
        && path != "/api/ops"
        && !path.starts_with("/api/ops/")
        // No route: the 404 belongs in this answer.
        && req.extensions().get::<MatchedPath>().is_some();
    if !eligible {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    // Where the status route is for this client: under the engine's URL prefix, if any.
    let prefix = parts
        .extensions
        .get::<OriginalUri>()
        .and_then(|u| u.0.path().strip_suffix(path.as_str()).map(str::to_string))
        .unwrap_or_default();
    let body = match to_bytes(body, MAX_REQUEST_BODY).await {
        Ok(b) => b,
        Err(_) => {
            return api_err(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "this body is too big to run in the background; send it without \
                 Prefer: respond-async",
            )
        }
    };
    let reg = registry();
    let id = new_op_id();
    let op = Op {
        id: id.clone(),
        method: parts.method.to_string(),
        path: path.clone(),
        started_at_ms: crate::logs::now_ms(),
        finished_at_ms: None,
        finished: None,
        http_status: None,
        body: Value::Null,
        body_truncated: false,
        abandoned: false,
        abort: None,
    };
    let started = op.summary();
    if !reg.insert(op) {
        return api_err(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "too many operations are running; wait for one to finish",
        );
    }
    crate::events::emit("op", Some(format!("op:{id}")), &started, None);
    let req = Request::from_parts(parts, Body::from(body));
    let task = tokio::spawn(async move { read_answer(next.run(req).await).await });
    reg.set_abort(&id, task.abort_handle());
    let watcher_id = id.clone();
    // A separate task, so a route that panics still ends as an answer.
    tokio::spawn(async move {
        match task.await {
            Ok((status, body, truncated)) => reg.finish(&watcher_id, status, body, truncated),
            // Aborted: the cancel already recorded it.
            Err(e) if e.is_cancelled() => {}
            Err(e) => {
                ps4upload_core::clog!(Warn, "ops", "operation {watcher_id} failed: {e}");
                reg.finish(
                    &watcher_id,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({
                        "error": "the call stopped unexpectedly (see the engine log)",
                        "reason": "internal",
                    }),
                    false,
                );
            }
        }
    });
    let mut resp = (StatusCode::ACCEPTED, Json(json!({ "op_id": id }))).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        "preference-applied",
        HeaderValue::from_static("respond-async"),
    );
    if let Ok(v) = HeaderValue::from_str(&format!("{prefix}/api/ops/{id}")) {
        headers.insert(header::LOCATION, v);
    }
    resp
}

/// `(started_at_ms, summary)` of every operation kept (`GET /api/jobs` lists them too).
pub fn list_rows() -> Vec<(u64, Value)> {
    registry().list()
}

#[derive(Deserialize)]
pub struct ListQuery {
    /// At most this many, newest first.
    pub limit: Option<usize>,
}

/// `GET /api/ops?limit=` — the operations kept (an hour after they end), newest first, without
/// their answers.
pub async fn list(Query(q): Query<ListQuery>) -> Response {
    let mut rows = registry().list();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let ops: Vec<Value> = rows
        .into_iter()
        .take(q.limit.unwrap_or(usize::MAX))
        .map(|r| r.1)
        .collect();
    Json(json!({ "ops": ops })).into_response()
}

/// `GET /api/ops/{id}` — `{status: running|done, http_status, body, ...}`.
pub async fn get_op(Path(id): Path<String>) -> Response {
    match registry().get(&id) {
        Some(v) => Json(v).into_response(),
        None => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no such operation: it ended over an hour ago, the engine restarted, or it never was",
        ),
    }
}

/// `POST /api/ops/{id}/cancel` — stops waiting for a running operation.
pub async fn cancel(Path(id): Path<String>) -> Response {
    let reg = registry();
    let abort = {
        let mut g = reg.lock();
        let Some(op) = g.get_mut(&id) else {
            return api_err(StatusCode::NOT_FOUND, "not_found", "no such operation");
        };
        if op.finished.is_some() {
            return Json(json!({ "cancelled": false, "status": "done" })).into_response();
        }
        op.abandoned = true;
        op.abort.take()
    };
    if let Some(a) = abort {
        a.abort();
    }
    reg.finish(
        &id,
        StatusCode::CONFLICT,
        json!({
            "error": "stopped waiting for this call; what the PS4 was already doing may still finish",
            "reason": "abandoned",
        }),
        false,
    );
    Json(json!({
        "cancelled": true,
        "abandoned": true,
        "message": "The engine stopped waiting for this call. What the PS4 was already doing may \
                    still finish there.",
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("prefer", HeaderValue::from_str(v).unwrap());
        h
    }

    #[test]
    fn prefer_is_read_the_way_rfc_7240_writes_it() {
        assert!(prefers_async(&headers("respond-async")));
        assert!(prefers_async(&headers("wait=10, Respond-Async")));
        assert!(prefers_async(&headers("respond-async; x=1")));
        assert!(!prefers_async(&headers("return=minimal")));
        assert!(!prefers_async(&headers("respond-asynchronously")));
        assert!(!prefers_async(&HeaderMap::new()));
    }

    fn op(id: &str, finished: Option<Instant>) -> Op {
        Op {
            id: id.into(),
            method: "POST".into(),
            path: "/api/x".into(),
            started_at_ms: 0,
            finished_at_ms: None,
            finished,
            http_status: None,
            body: Value::Null,
            body_truncated: false,
            abandoned: false,
            abort: None,
        }
    }

    #[test]
    fn old_and_extra_finished_ops_go_but_running_ones_stay() {
        let now = Instant::now();
        let mut ops = HashMap::new();
        let old = now - KEEP_FINISHED - Duration::from_secs(1);
        ops.insert("old".into(), op("old", Some(old)));
        ops.insert("run".into(), op("run", None));
        prune(&mut ops, now);
        assert!(!ops.contains_key("old"));
        assert!(ops.contains_key("run"));
        for n in 0..MAX_OPS + 10 {
            let id = format!("d{n}");
            ops.insert(
                id.clone(),
                op(&id, Some(now - Duration::from_secs(n as u64 + 1))),
            );
        }
        prune(&mut ops, now);
        assert!(ops.len() < MAX_OPS);
        assert!(ops.contains_key("run"), "a running op is never dropped");
        assert!(ops.contains_key("d0"), "the newest finished stay");
    }
}
