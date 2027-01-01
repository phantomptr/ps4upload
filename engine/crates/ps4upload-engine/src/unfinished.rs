//! Unfinished uploads on a PS4, and a preview of what an upload of a folder would change.
//!
//! * `GET /api/ps4/unfinished?addr=` → the uploads this engine started there that never
//!   finished (the helper keeps them 7 days: AVA1 `job.parked`), each with the transfer that can
//!   resume it, when this engine still has it.
//! * `POST /api/ps4/unfinished/discard {addr, job_id}` → deletes one, with its partial files
//!   (`job.discard`). A transfer resumes one by giving its `job_id` again (`POST /api/transfers`).
//! * `POST /api/ps4/fs/diff {addr, src, dest}` → what uploading the folder `src` (this computer)
//!   to `dest` (the PS4) would do: files only here, only there, of another size, the same. Read
//!   only, on both sides.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::walk::{join, list_all};
use crate::{api_err, ava1_err, is_missing, AppState};

/// Pages of 64 read at most.
const MAX_PAGES: u32 = 64;
/// The most files a diff looks at, on each side.
pub const DIFF_MAX_FILES: usize = 50_000;

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

fn job_row(j: &ava1::gen::ParkedJob, transfer: Option<&crate::transfers::View>) -> Value {
    json!({
        "job_id": ava1::hex::encode(&j.job_id),
        "root": j.root,
        "files_done": j.files_done,
        "files_total": j.files_total,
        "bytes_done": j.bytes_done,
        "bytes_total": j.bytes_total,
        "mtime": j.mtime,
        "running": j.running != 0,
        "staged": j.staged != 0,
        // This engine's transfer for it, to resume with POST /api/transfers/{id}/retry.
        "transfer": transfer.map(|t| json!({ "id": t.id, "src": t.src, "state": t.state })),
    })
}

/// `GET /api/ps4/unfinished?addr=` — `{jobs:[{job_id, root, files_done, files_total,
/// bytes_done, bytes_total, mtime, running, staged, transfer?}]}`, newest first. A helper without
/// it: 501 `unsupported`.
pub async fn list(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    use ava1::wire::Message;
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let mut jobs: Vec<ava1::gen::ParkedJob> = Vec::new();
    for _ in 0..MAX_PAGES {
        let req = ava1::gen::JobParkedList {
            offset: jobs.len() as u32,
            limit: 64,
        };
        let body = match req.to_bytes() {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
        let reply = match c
            .call(
                &addr,
                gen::METHOD_JOB_PARKED,
                &body,
                ps4upload_ava1::CALL_TIMEOUT,
            )
            .await
        {
            Ok(r) => r,
            Err(e) => return ava1_err(&e),
        };
        let page = match ava1::gen::JobParkedResult::decode(&reply) {
            Ok(p) => p,
            Err(e) => {
                return api_err(
                    StatusCode::BAD_GATEWAY,
                    "bad_reply",
                    format!("the helper's list could not be read: {e}"),
                )
            }
        };
        let n = page.jobs.len();
        jobs.extend(page.jobs);
        if n == 0 || jobs.len() as u32 >= page.total {
            break;
        }
    }
    let mut seen = std::collections::HashSet::new();
    jobs.retain(|j| seen.insert(j.job_id));
    let transfers = st.transfers.list();
    let rows: Vec<Value> = jobs
        .iter()
        .map(|j| {
            let id = ava1::hex::encode(&j.job_id);
            job_row(j, transfers.iter().find(|t| t.job_id == id))
        })
        .collect();
    Json(json!({ "jobs": rows })).into_response()
}

#[derive(Deserialize)]
pub struct DiscardBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub job_id: Option<String>,
}

/// How long a discard waits for an upload that is still closing. The app waits 8 s for the answer.
const LETS_GO: std::time::Duration = std::time::Duration::from_secs(5);

/// `POST /api/ps4/unfinished/discard {addr, job_id}` — `{ok:true}`. Not this engine's or gone:
/// 404 `not_found`; being sent now: 409 `busy`.
pub async fn discard(State(st): State<AppState>, Json(b): Json<DiscardBody>) -> Response {
    use ava1::wire::Message;
    let (c, addr) = match crate::api::client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(job_id) = b.job_id.as_deref().and_then(crate::transfers::parse_job_id) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "job_id is 32 hex digits",
        );
    };
    let body = match (ava1::gen::JobRef { job_id }).to_bytes() {
        Ok(b) => b,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    };
    // One that was cancelled a moment ago still lets go of its files, longer on a slow drive: the
    // PS4 says busy until then. Waited for a little, like one that really runs is not.
    let until = tokio::time::Instant::now() + LETS_GO;
    let answer = loop {
        let r = c
            .call(
                &addr,
                gen::METHOD_JOB_DISCARD,
                &body,
                ps4upload_ava1::CALL_TIMEOUT,
            )
            .await;
        match &r {
            Err(ava1::Ava1Error::Refused { code, message })
                if *code == gen::ERR_BUSY
                    && !message.contains("is running")
                    && tokio::time::Instant::now() < until =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            _ => break r,
        }
    };
    match answer {
        Ok(_) => {
            ps4upload_core::clog!(
                Info,
                "transfer",
                "discarded the unfinished upload {} on {addr}",
                ava1::hex::encode(&job_id)
            );
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct DiffBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The folder on this computer.
    pub src: Option<String>,
    /// The folder on the PS4 it would go into (its contents, not a folder of its name).
    pub dest: Option<String>,
}

/// Every file under `root` on this computer: path relative to it (with `/`) → size.
pub fn local_files(root: &Path, max: usize) -> std::io::Result<(BTreeMap<String, u64>, bool)> {
    let mut out = BTreeMap::new();
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in std::fs::read_dir(&dir)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let ft = e.file_type()?;
            if ft.is_dir() {
                stack.push((e.path(), r));
            } else if ft.is_file() {
                if out.len() >= max {
                    return Ok((out, true));
                }
                out.insert(r, e.metadata()?.len());
            }
        }
    }
    Ok((out, false))
}

/// Every file under `root` on the PS4: relative path → size. A missing folder is empty.
async fn ps4_files(
    c: &ps4upload_ava1::Client,
    addr: &str,
    root: &str,
    max: usize,
) -> Result<(BTreeMap<String, u64>, bool), ava1::Ava1Error> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_string(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let list = match list_all(c, addr, &dir).await {
            Ok(l) => l,
            Err(e) if rel.is_empty() && is_missing(&e) => return Ok((out, false)),
            Err(e) => return Err(e),
        };
        for e in list {
            let r = if rel.is_empty() {
                e.name.clone()
            } else {
                format!("{rel}/{}", e.name)
            };
            if e.is_dir() {
                stack.push((join(&dir, &e.name), r));
            } else if e.is_file() {
                if out.len() >= max {
                    return Ok((out, true));
                }
                out.insert(r, e.size);
            }
        }
    }
    Ok((out, false))
}

/// What an upload of `local` over `remote` would change.
pub fn diff(local: &BTreeMap<String, u64>, remote: &BTreeMap<String, u64>) -> Value {
    let mut new = Vec::new();
    let mut changed = Vec::new();
    let mut same = 0u64;
    let mut bytes = 0u64;
    for (p, n) in local {
        match remote.get(p) {
            None => {
                new.push(json!({ "path": p, "size": n }));
                bytes += n;
            }
            Some(r) if r != n => {
                changed.push(json!({ "path": p, "size": n, "ps4_size": r }));
                bytes += n;
            }
            Some(_) => same += 1,
        }
    }
    let only_ps4: Vec<Value> = remote
        .iter()
        .filter(|(p, _)| !local.contains_key(*p))
        .map(|(p, n)| json!({ "path": p, "size": n }))
        .collect();
    json!({
        "new": new,
        "changed": changed,
        "only_on_ps4": only_ps4,
        "same": same,
        "bytes_to_send": bytes,
    })
}

/// `POST /api/ps4/fs/diff {addr, src, dest}` — `{src, dest, new:[{path,size}], changed:[{path,
/// size, ps4_size}], only_on_ps4:[{path,size}], same, bytes_to_send, truncated}`. Files are told
/// apart by their size: one of the same size counts as the same.
pub async fn diff_route(State(st): State<AppState>, Json(b): Json<DiffBody>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (Some(src), Some(dest)) = (
        b.src.filter(|s| !s.trim().is_empty()),
        b.dest.filter(|d| d.starts_with('/')),
    ) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "src is a folder on this computer and dest an absolute PS4 folder",
        );
    };
    let root = PathBuf::from(&src);
    if !root.is_dir() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{src} is not a folder on this computer"),
        );
    }
    let local = match tokio::task::spawn_blocking(move || local_files(&root, DIFF_MAX_FILES)).await
    {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("reading {src}: {e}"),
            )
        }
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    };
    let remote = match ps4_files(&c, &addr, &dest, DIFF_MAX_FILES).await {
        Ok(v) => v,
        Err(e) => return ava1_err(&e),
    };
    let mut v = diff(&local.0, &remote.0);
    v["src"] = json!(src);
    v["dest"] = json!(dest);
    v["truncated"] = json!(local.1 || remote.1);
    Json(v).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_diff_tells_new_changed_same_and_ps4_only() {
        let local: BTreeMap<String, u64> = [("a", 1), ("b/c", 2), ("d", 3)]
            .iter()
            .map(|(p, n)| (p.to_string(), *n))
            .collect();
        let remote: BTreeMap<String, u64> = [("a", 1), ("b/c", 5), ("e", 9)]
            .iter()
            .map(|(p, n)| (p.to_string(), *n))
            .collect();
        let v = diff(&local, &remote);
        assert_eq!(v["new"], json!([{ "path": "d", "size": 3 }]));
        assert_eq!(
            v["changed"],
            json!([{ "path": "b/c", "size": 2, "ps4_size": 5 }])
        );
        assert_eq!(v["only_on_ps4"], json!([{ "path": "e", "size": 9 }]));
        assert_eq!(v["same"], 1);
        assert_eq!(v["bytes_to_send"], 5);
    }
}
