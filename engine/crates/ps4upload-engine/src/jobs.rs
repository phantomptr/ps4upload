//! `GET /api/jobs`: one list of everything that runs for a while: transfers (computer to PS4),
//! folder scans (disk usage, cleanup), long requests (`Prefer: respond-async`, `ops.rs`) and,
//! when a PS4 is named, the helper's own jobs there. Each row has the number of its newest event
//! (`seq`, from `GET /api/events`), so a poller passes `since_seq` and gets only what changed.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::events::bus;
use crate::AppState;

#[derive(Deserialize)]
pub struct JobsQuery {
    /// Only rows whose newest event is numbered after this (rows with no event yet are always
    /// in). Pass the answer's `last_seq` next time.
    pub since_seq: Option<u64>,
    /// A PS4: its helper's jobs too (they have no events; they are always listed).
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

pub(crate) fn keep(seq: u64, since: Option<u64>) -> bool {
    since.is_none_or(|s| seq == 0 || seq > s)
}

/// The rows from this engine's own lists (no PS4 asked).
pub fn local_rows(st: &AppState, since: Option<u64>) -> Vec<Value> {
    let b = bus();
    let mut rows = Vec::new();
    for t in st.transfers.list() {
        let seq = b.key_seq(&format!("transfer:{}", t.id));
        if !keep(seq, since) {
            continue;
        }
        let state = serde_json::to_value(t.state).unwrap_or(Value::Null);
        rows.push(json!({
            "id": format!("transfer:{}", t.id),
            "source": "transfer",
            "kind": if t.archive.is_some() { "archive" } else { "upload" },
            "addr": t.addr,
            "state": state,
            "done": t.bytes_done,
            "total": t.bytes_total,
            "error": t.error,
            "seq": seq,
            "detail": t,
        }));
    }
    for s in st.scans.all() {
        let seq = b.key_seq(&format!("scan:{}", s.id));
        if !keep(seq, since) {
            continue;
        }
        let v = s.summary();
        rows.push(json!({
            "id": format!("scan:{}", s.id),
            "source": "scan",
            "kind": s.kind,
            "addr": s.addr,
            "state": v["state"],
            "done": v["files"],
            "total": Value::Null,
            "error": v["error"],
            "seq": seq,
            "detail": v,
        }));
    }
    for (_, op) in crate::ops::list_rows() {
        let id = op["id"].as_str().unwrap_or_default().to_string();
        let seq = b.key_seq(&format!("op:{id}"));
        if !keep(seq, since) {
            continue;
        }
        rows.push(json!({
            "id": id,
            "source": "op",
            "kind": op["path"],
            "addr": Value::Null,
            "state": op["status"],
            "done": Value::Null,
            "total": Value::Null,
            "error": Value::Null,
            "seq": seq,
            "detail": op,
        }));
    }
    rows.extend(st.payload_waits.rows(since));
    // What goes to or comes from a friend now (share/mod.rs).
    rows.extend(crate::share::job_rows());
    rows
}

/// `GET /api/jobs?since_seq=&addr=` — `{"jobs":[{id, source, kind, addr, state, done, total,
/// error, seq, detail}], "last_seq"}`.
pub async fn list(State(st): State<AppState>, Query(q): Query<JobsQuery>) -> Response {
    // Read before the lists, so nothing that changes meanwhile is missed next time.
    let last_seq = bus().last_seq();
    let mut rows = local_rows(&st, q.since_seq);
    let mut helper_error = Value::Null;
    if let (Some(addr), Some(c)) = (crate::given_addr(q.addr), st.client.clone()) {
        match c.job_list(&addr).await {
            Ok(list) => {
                for j in list {
                    let (done, total) = if j.kind == 4 {
                        (u64::from(j.files_done), u64::from(j.files_total))
                    } else {
                        (j.bytes_done, j.bytes_total)
                    };
                    rows.push(json!({
                        "id": format!("helper:{}", ava1::hex::encode(&j.job_id)),
                        "source": "helper",
                        "kind": crate::api::job_kind(j.kind),
                        "addr": addr,
                        "state": match j.state { 0 => "running", 1 => "done", _ => "failed" },
                        "done": done,
                        "total": total,
                        "error": Value::Null,
                        "seq": 0,
                    }));
                }
            }
            Err(e) => {
                let f = ps4upload_ava1::classify(&e);
                helper_error = json!({ "reason": f.reason, "error": f.message });
            }
        }
    }
    Json(json!({
        "jobs": rows,
        "last_seq": last_seq,
        "helper_error": helper_error,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_seq_keeps_rows_that_changed_and_rows_with_no_event_yet() {
        assert!(keep(5, None));
        assert!(keep(0, Some(10)));
        assert!(keep(11, Some(10)));
        assert!(!keep(10, Some(10)));
        assert!(!keep(3, Some(10)));
    }
}
