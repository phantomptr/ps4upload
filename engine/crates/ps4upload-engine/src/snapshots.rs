//! Console snapshots: files and folders the helper copies into `/data/ps4upload/backups` on the
//! PS4 itself, and puts back from there (payload/src/backup.c). Files › Snapshots shows them.
//!
//! `POST /api/ps4/backup/snapshot`, `GET /api/ps4/backup/list`, `POST /api/ps4/backup/restore`,
//! `POST /api/ps4/backup/delete`. Making one and putting one back run as a job on the PS4
//! (`/api/ps4/jobs` lists it and can stop it); the request answers when it ends.

use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{client_and_addr_pub, started_jobs};
use crate::{api_err, ava1_err, path_policy, AppState};

const POLL: Duration = Duration::from_millis(400);
/// Answers in a row the PS4 may miss while a job runs before the request gives up on it.
const MISSES: u32 = 15;

#[derive(Deserialize)]
pub struct SnapshotBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The snapshot's name: 1 to 32 letters, digits, `-` or `_`.
    pub tag: Option<String>,
    /// The file or folder on the PS4.
    pub path: Option<String>,
}

#[derive(Deserialize)]
pub struct SnapshotRef {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub tag: Option<String>,
    /// When it was made, in seconds (as the list gives it).
    pub timestamp: Option<i64>,
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// Only this name's snapshots.
    pub tag: Option<String>,
}

/// 1 to 32 ASCII letters, digits, `-` or `_`: what the helper takes.
pub fn valid_tag(tag: &str) -> bool {
    (1..=32).contains(&tag.len())
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn bad(what: &str) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", what)
}

/// A failed job's cause as an HTTP error.
fn job_failed(cause: &str) -> Response {
    let (code, reason, text) = match cause {
        "backup_no_space" => (
            StatusCode::INSUFFICIENT_STORAGE,
            "no_room",
            "the PS4's drive is full",
        ),
        c if c.starts_with("backup_in_use") => (
            StatusCode::CONFLICT,
            "busy",
            "something on the PS4 deletes, moves or ejects it right now: try again in a moment",
        ),
        "backup_path_not_allowed" => (
            StatusCode::FORBIDDEN,
            "not_allowed",
            "the helper makes no snapshot of that path",
        ),
        "backup_not_found" => (
            StatusCode::NOT_FOUND,
            "not_found",
            "the PS4 has no such snapshot (any more)",
        ),
        "backup_nothing_copied" => (
            StatusCode::NOT_FOUND,
            "not_found",
            "there is nothing to copy there",
        ),
        "backup_nothing_restored" => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "nothing_to_restore",
            "none of its files could be put back",
        ),
        "cancelled" => (StatusCode::CONFLICT, "cancelled", "it was stopped"),
        other => {
            return api_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "refused",
                if other.is_empty() {
                    "the PS4 refused"
                } else {
                    other
                },
            )
        }
    };
    api_err(code, reason, text)
}

/// Runs one of the two operations on the PS4 and answers its result when it ends.
async fn run(
    st: &AppState,
    addr: Option<String>,
    op: u8,
    kind: &'static str,
    args: Value,
) -> Response {
    let (c, addr) = match client_and_addr_pub(st, addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let job = match c.job_run(&addr, op, args.to_string().as_bytes()).await {
        Ok(j) => j,
        Err(e) => return ava1_err(&e),
    };
    let id = ava1::hex::encode(&job);
    started_jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), kind);
    ps4upload_core::clog!(Info, "files", "{kind} {args}: job {id}");
    let mut missed = 0;
    loop {
        match c.job_status(&addr, job).await {
            Ok(s) => {
                missed = 0;
                match s.state {
                    Some(1) => {
                        let v: Value = s
                            .result
                            .as_deref()
                            .and_then(|b| serde_json::from_slice(b).ok())
                            .unwrap_or_else(|| json!({ "ok": true }));
                        return Json(v).into_response();
                    }
                    Some(2) => return job_failed(s.current.as_deref().unwrap_or("")),
                    _ => {}
                }
            }
            // The PS4 knows the job no more (its helper started again), or stopped answering.
            Err(e @ ava1::Ava1Error::Refused { .. }) => return ava1_err(&e),
            Err(e) => {
                missed += 1;
                if missed >= MISSES {
                    return ava1_err(&e);
                }
            }
        }
        tokio::time::sleep(POLL).await;
    }
}

/// `POST /api/ps4/backup/snapshot {addr, tag, path}` → `{ok, tag, timestamp, files, bytes,
/// skipped, failed}` once made: a copy of a file or folder kept on the PS4 itself. Only the newest
/// five of a name are kept. `failed` files could not be copied.
pub async fn snapshot(State(st): State<AppState>, Json(b): Json<SnapshotBody>) -> Response {
    let tag = b.tag.unwrap_or_default().trim().to_string();
    if !valid_tag(&tag) {
        return bad("tag is 1 to 32 letters, digits, - or _");
    }
    let path = b.path.unwrap_or_default();
    let path = match path.trim().trim_end_matches('/') {
        "" => return bad("path is an absolute PS4 path"),
        p => p.to_string(),
    };
    if !path_policy::may_delete(&path) {
        // The helper puts back only where it may write.
        return job_failed("backup_path_not_allowed");
    }
    run(
        &st,
        b.addr,
        gen::JOB_OP_BACKUP_SNAPSHOT,
        "snapshot",
        json!({ "tag": tag, "path": path }),
    )
    .await
}

/// `GET /api/ps4/backup/list?addr=&tag=` → `{snapshots: [{tag, timestamp, files, bytes}],
/// truncated?}`: the snapshots kept on the PS4.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    match crate::api::text_call_raw(
        &st,
        q.addr,
        gen::METHOD_BACKUP_LIST,
        json!({ "tag": q.tag.unwrap_or_default() }),
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// `POST /api/ps4/backup/restore {addr, tag, timestamp}` → `{ok, tag, timestamp, files, bytes,
/// skipped, failed}` once done: a snapshot's files put back where they were, over what is there
/// now. `skipped` lines named a place the helper does not write to; `failed` files could not be
/// written.
pub async fn restore(State(st): State<AppState>, Json(b): Json<SnapshotRef>) -> Response {
    let (tag, timestamp) = match taken(b.tag, b.timestamp) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    run(
        &st,
        b.addr,
        gen::JOB_OP_BACKUP_RESTORE,
        "restore",
        json!({ "tag": tag, "timestamp": timestamp }),
    )
    .await
}

/// `POST /api/ps4/backup/delete {addr, tag, timestamp}` → `{ok:true}`: deletes one snapshot.
pub async fn delete(State(st): State<AppState>, Json(b): Json<SnapshotRef>) -> Response {
    let (tag, timestamp) = match taken(b.tag, b.timestamp) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    ps4upload_core::clog!(Info, "files", "delete snapshot {tag}/{timestamp}");
    crate::api::text_call_pub(
        &st,
        b.addr,
        gen::METHOD_BACKUP_DELETE,
        json!({ "tag": tag, "timestamp": timestamp }),
    )
    .await
}

fn taken(tag: Option<String>, timestamp: Option<i64>) -> Result<(String, i64), Box<Response>> {
    match (tag, timestamp) {
        (Some(t), Some(ts)) if valid_tag(&t) && ts > 0 => Ok((t, ts)),
        _ => Err(Box::new(bad("tag and timestamp name a snapshot"))),
    }
}

#[cfg(test)]
mod tests {
    use super::valid_tag;

    #[test]
    fn names() {
        assert!(valid_tag("cheats-2026-12-11"));
        assert!(valid_tag(&"a".repeat(32)));
        assert!(!valid_tag(&"a".repeat(33)));
        assert!(!valid_tag(""));
        assert!(!valid_tag("../x"));
        assert!(!valid_tag("caf\u{e9}"));
    }
}
