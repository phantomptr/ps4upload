//! The routes of docs/API.md beyond the console basics in lib.rs: pairing, files on the PS4,
//! transfers, jobs, logs and the bug report.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::transfers::Change;
use crate::{api_err, ava1_err, kind_name, missing_addr, need_addr, no_client, AppState};

/// Job kinds by `JobEntry.kind`, with the operations this engine started named by what they do.
pub(crate) fn job_kind(kind: u8) -> &'static str {
    match kind {
        1 => "upload",
        2 => "download",
        3 => "copy",
        _ => "operation",
    }
}

/// The console jobs this engine started, by id: what they are (`delete`).
pub fn started_jobs() -> &'static Mutex<HashMap<String, &'static str>> {
    static J: std::sync::OnceLock<Mutex<HashMap<String, &'static str>>> =
        std::sync::OnceLock::new();
    J.get_or_init(Mutex::default)
}

/// How long a cancelled job is still told of: the helper takes a cancelled copy off its list.
const CANCELLED_FOR: Duration = Duration::from_secs(600);

/// A job a PS4 took the cancel of.
struct CancelledJob {
    addr: String,
    id: String,
    kind: &'static str,
    at: Instant,
}

/// The jobs cancelled lately. The helper lists a cancelled operation as failed with the word
/// "cancelled", but a cancelled copy or move no more at all: without this it looked like one
/// whose helper was restarted.
fn cancelled_jobs() -> &'static Mutex<Vec<CancelledJob>> {
    static J: Mutex<Vec<CancelledJob>> = Mutex::new(Vec::new());
    &J
}

fn absolute(p: Option<String>) -> Option<String> {
    p.map(|p| p.trim().to_string())
        .filter(|p| p.starts_with('/') && !p.contains('\0'))
}

fn bad_path() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "path must be absolute",
    )
}

fn client_and_addr(
    st: &AppState,
    addr: Option<String>,
) -> Result<(std::sync::Arc<Client>, String), Box<Response>> {
    let Some(addr) = need_addr(addr) else {
        return Err(Box::new(missing_addr()));
    };
    let Some(c) = st.client.clone() else {
        return Err(Box::new(no_client()));
    };
    Ok((c, addr))
}

/// [`client_and_addr`] for the other route modules.
pub(crate) fn client_and_addr_pub(
    st: &AppState,
    addr: Option<String>,
) -> Result<(std::sync::Arc<Client>, String), Box<Response>> {
    client_and_addr(st, addr)
}

#[derive(Deserialize)]
pub struct PathQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    /// Downloads only: read system files too (Settings › Files & saves › System files).
    #[serde(default)]
    unsafe_read: Option<String>,
}

/// `GET /api/ps4/fs/stat?addr=&path=`
pub async fn fs_stat(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = absolute(q.path) else {
        return bad_path();
    };
    match c.fs_stat(&addr, &path).await {
        Ok(s) => Json(json!({
            "name": path.rsplit('/').find(|n| !n.is_empty()).unwrap_or("/"),
            "kind": kind_name(s.kind),
            "size": s.size,
            "mtime": crate::real_time(Some(s.mtime)).unwrap_or(0),
            "mode": s.mode,
        }))
        .into_response(),
        Err(e) => ava1_err(&e),
    }
}

/// Most a read preview answers: 256 KiB.
const READ_PREVIEW_MAX: u64 = 256 * 1024;

#[derive(Deserialize)]
pub struct ReadPreviewBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
    /// Where to start, in bytes (default 0).
    #[serde(default)]
    offset: u64,
    /// How much at most (default and at most 256 KiB).
    #[serde(default)]
    max_bytes: Option<u64>,
}

/// `POST /api/ps4/fs/read-preview {addr, path, offset?, max_bytes?}` → `{size, eof, base64}`: up
/// to 256 KiB of a PS4 file from `offset`, read the way a download reads it (the folders the
/// helper may read). `eof` true: the read reached the file's end.
pub async fn fs_read_preview(
    State(st): State<AppState>,
    Json(b): Json<ReadPreviewBody>,
) -> Response {
    use base64::Engine as _;
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = absolute(b.path) else {
        return bad_path();
    };
    let want = b
        .max_bytes
        .unwrap_or(READ_PREVIEW_MAX)
        .clamp(1, READ_PREVIEW_MAX);
    let mut data: Vec<u8> = Vec::new();
    let mut eof = false;
    while (data.len() as u64) < want && !eof {
        let left = want - data.len() as u64;
        let at = b.offset.saturating_add(data.len() as u64);
        match c
            .fs_read(
                &addr,
                &path,
                at,
                left.min(u64::from(gen::FS_READ_MAX)) as u32,
            )
            .await
        {
            Ok(r) => {
                eof = r.eof != 0 || r.data.is_empty();
                data.extend_from_slice(&r.data);
            }
            Err(e) => return ava1_err(&e),
        }
    }
    data.truncate(want as usize);
    Json(json!({
        "size": data.len(),
        "eof": eof,
        "base64": base64::engine::general_purpose::STANDARD.encode(&data),
    }))
    .into_response()
}

/// `GET /api/ps4/fs/freespace?addr=&path=`
pub async fn fs_freespace(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let path = absolute(q.path).unwrap_or_else(|| "/data".into());
    match c.fs_freespace(&addr, &path).await {
        Ok(f) => Json(json!({
            "free": f.free,
            "total": f.total,
            "usable": f.usable,
            "reserve": f.reserve,
        }))
        .into_response(),
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct PathBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    path: Option<String>,
}

/// `POST /api/ps4/fs/mkdir {addr, path}` (missing parents too).
pub async fn fs_mkdir(State(st): State<AppState>, Json(b): Json<PathBody>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = absolute(b.path) else {
        return bad_path();
    };
    match c.fs_mkdir(&addr, &path).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct RenameBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

/// `POST /api/ps4/fs/rename {addr, from, to}`: on one drive only (a move between drives is
/// refused with `cross_device`), never over an existing name (`exists`).
pub async fn fs_rename(State(st): State<AppState>, Json(b): Json<RenameBody>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (Some(from), Some(to)) = (absolute(b.from), absolute(b.to)) else {
        return bad_path();
    };
    match c.fs_rename(&addr, &from, &to).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => ava1_err(&e),
    }
}

/// `POST /api/ps4/fs/delete {addr, path}`: a job on the PS4 (`job.run` DELETE). Never a key
/// folder (the pairing keys, the sign-in backup, PS4Upload Play's folder): the two the helper
/// deletes as a whole go only through "Remove PS4Upload from this PS4" and PS4Upload Play's
/// uninstall.
pub async fn fs_delete(st: State<AppState>, Json(b): Json<PathBody>) -> Response {
    if b.path
        .as_deref()
        .is_some_and(|p| crate::path_policy::in_protected(p.trim().trim_end_matches('/')))
    {
        return api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "the helper does not change that path (its own keys, the sign-in backup or PS4Upload \
             Play's folder)",
        );
    }
    fs_delete_job(st, Json(b)).await
}

/// [`fs_delete`] without the key-folder refusal, for the engine's own deletes.
pub(crate) async fn fs_delete_job(State(st): State<AppState>, Json(b): Json<PathBody>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = absolute(b.path) else {
        return bad_path();
    };
    let args = json!({ "path": path }).to_string();
    crate::just_there::wait(&c, &addr).await;
    match c.job_run(&addr, gen::JOB_OP_DELETE, args.as_bytes()).await {
        Ok(id) => {
            let id = ava1::hex::encode(&id);
            started_jobs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), "delete");
            ps4upload_core::clog!(Info, "files", "delete {path}: job {id}");
            Json(json!({ "job": id })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

/// A file name for `Content-Disposition`: the ASCII form, and the exact one percent-encoded.
/// `kind` is `attachment` (save it) or `inline` (show it).
pub(crate) fn disposition_as(kind: &str, path: &str) -> String {
    let name = path
        .rsplit('/')
        .find(|n| !n.is_empty())
        .unwrap_or("download");
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// `GET /api/ps4/fs/download?addr=&path=&unsafe_read=`: the file's bytes, read from the PS4 with
/// `fs.read` as the response streams (a folder: a zip of it). `unsafe_read=1` also reads system
/// files outside the folders the helper writes to (`FSR_UNSAFE`); reading only, never a change.
/// A file also answers `Range` (206), with `If-Range` for the file as it was (`ETag`).
pub async fn fs_download(
    State(st): State<AppState>,
    Query(q): Query<PathQuery>,
    headers: HeaderMap,
) -> Response {
    let flags = if matches!(q.unsafe_read.as_deref(), Some("1" | "true")) {
        gen::FSR_UNSAFE
    } else {
        0
    };
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = absolute(q.path) else {
        return bad_path();
    };
    match c.fs_stat(&addr, &path).await {
        Ok(s) if s.kind == gen::ENTRY_DIR => return folder_download(c, addr, path, flags),
        Ok(_) => {}
        Err(e) => return ava1_err(&e),
    }
    let disp = disposition_as("attachment", &path);
    stream_file(
        c,
        addr,
        path,
        flags,
        "application/octet-stream",
        disp,
        &headers,
    )
    .await
}

/// A PS4 folder as a zip (folder_zip.rs).
fn folder_download(c: std::sync::Arc<Client>, addr: String, path: String, flags: u32) -> Response {
    let name = path
        .rsplit('/')
        .find(|n| !n.is_empty())
        .unwrap_or("PS4")
        .to_string();
    let disp = disposition_as("attachment", &format!("{name}.zip"));
    let zip = crate::folder_zip::stream(c, addr, path, name, flags);
    (
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_DISPOSITION, disp),
        ],
        Body::from_stream(zip),
    )
        .into_response()
}

/// What marks a file as it is now: an answer that broke off goes on only in the same file. None when
/// the PS4 gives no time for it.
fn file_mark(size: u64, mtime: u64) -> Option<String> {
    (mtime != 0).then(|| format!("\"{size:x}-{mtime:x}\""))
}

/// The part of a file a request asks for (`Range`), as the first byte and the one after the last;
/// None is all of it, also when `If-Range` names the file as it was before. Err: no such part.
fn part_asked(
    headers: &HeaderMap,
    size: u64,
    mark: Option<&str>,
) -> Result<Option<(u64, u64)>, ()> {
    let text = |h: header::HeaderName| headers.get(h).and_then(|v| v.to_str().ok());
    if size == 0 || (headers.contains_key(header::IF_RANGE) && text(header::IF_RANGE) != mark) {
        return Ok(None);
    }
    let part = crate::pkg_host::parse_range(text(header::RANGE), size)?;
    Ok(part.map(|(start, last)| (start, last + 1)))
}

/// A PS4 file as the answer's body, read with `fs.read` (`flags`: `FSR_UNSAFE` to read outside
/// the folders the helper writes to) as the response streams: all of it, or the part `asked` for,
/// so that a download that broke off goes on where it stopped. A refusal before the first byte is
/// still a JSON error.
pub(crate) async fn stream_file(
    c: std::sync::Arc<Client>,
    addr: String,
    path: String,
    flags: u32,
    content_type: &str,
    disp: String,
    asked: &HeaderMap,
) -> Response {
    let (size, mtime) = match c.fs_stat(&addr, &path).await {
        Ok(s) if s.kind == gen::ENTRY_FILE => (s.size, s.mtime),
        Ok(_) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "only a file can be downloaded",
            )
        }
        Err(e) => return ava1_err(&e),
    };
    let mark = file_mark(size, mtime);
    let Ok(part) = part_asked(asked, size, mark.as_deref()) else {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [(header::CONTENT_RANGE, format!("bytes */{size}"))],
        )
            .into_response();
    };
    let (from, to) = part.unwrap_or((0, size));
    let first = match c
        .fs_read_flags(&addr, &path, from, gen::FS_READ_MAX, flags)
        .await
    {
        Ok(r) => r,
        Err(e) => return ava1_err(&e),
    };
    let began = crate::folder_zip::Began::new((size, mtime), from, &first.data);
    let start = (Some(first), from);
    let stream = futures_util::stream::unfold(start, move |(pending, offset)| {
        let (c, addr, path) = (c.clone(), addr.clone(), path.clone());
        async move {
            if offset >= to {
                return None;
            }
            let read = match pending {
                Some(r) => Ok(r),
                None => {
                    crate::folder_zip::read_on(&c, &addr, &path, offset, to, flags, &began).await
                }
            };
            let mut data = match read {
                Ok(r) if r.data.is_empty() => Err(format!("{path} ended early")),
                Ok(r) => Ok(r.data),
                Err(e) => Err(e),
            };
            if let Ok(d) = &mut data {
                d.truncate(usize::try_from(to - offset).unwrap_or(usize::MAX));
            }
            match data {
                Ok(d) => {
                    let next = offset + d.len() as u64;
                    Some((Ok::<Bytes, std::io::Error>(Bytes::from(d)), (None, next)))
                }
                Err(e) => {
                    ps4upload_core::clog!(Warn, "files", "download {path} stopped: {e}");
                    Some((Err(std::io::Error::other(e)), (None, u64::MAX)))
                }
            }
        }
    });
    let mut answer = Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_DISPOSITION, disp)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, to - from);
    if let Some(mark) = mark {
        answer = answer.header(header::ETAG, mark);
    }
    if part.is_some() {
        answer = answer.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {from}-{}/{size}", to - 1),
        );
    }
    answer
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Deserialize)]
pub struct PairBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    code: Option<Value>,
}

/// Six decimal digits, as a string (leading zeros) or a number.
fn typed_code(v: &Option<Value>) -> Option<u32> {
    let text = match v.as_ref()? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => format!("{:06}", n.as_u64()?),
        _ => return None,
    };
    (text.len() == 6 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// `POST /api/ps4/pair {addr, code}`: the code the PS4's TV shows. With no code on the TV yet,
/// or a wrong one, the answer is `not_paired` and a (new) code is shown.
pub async fn pair(State(st): State<AppState>, Json(b): Json<PairBody>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(code) = typed_code(&b.code) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the code is the six digits shown on the TV",
        );
    };
    match c.pair(&addr, code).await {
        Ok(()) => {
            ps4upload_core::clog!(Info, "ava1", "paired with {addr}");
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct AddrOnly {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/pair/forget {addr}` → `{ok, had_key}`: the person says that the PS4 answering at
/// this address is theirs although its helper has another key than before (`wrong_console`): the
/// old key is forgotten, and the next call keeps the new one. Nothing changes on the PS4.
pub async fn pair_forget(State(st): State<AppState>, Json(b): Json<AddrOnly>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match c.forget_key(&addr).await {
        Ok(had) => {
            ps4upload_core::clog!(Info, "ava1", "the key kept for {addr} is forgotten");
            Json(json!({ "ok": true, "had_key": had })).into_response()
        }
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the list of keys: {e}"),
        ),
    }
}

/// `GET /api/ps4/jobs?addr=`
pub async fn jobs(State(st): State<AppState>, Query(q): Query<AddrOnly>) -> Response {
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let list = match c.job_list(&addr).await {
        Ok(l) => l,
        Err(e) => return ava1_err(&e),
    };
    let mut out = Vec::with_capacity(list.len());
    for j in list {
        let id = ava1::hex::encode(&j.job_id);
        let named = started_jobs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .copied();
        let (done, total) = if j.kind == 4 {
            (u64::from(j.files_done), u64::from(j.files_total))
        } else {
            (j.bytes_done, j.bytes_total)
        };
        let error = if j.state == 2 {
            match c.job_status(&addr, j.job_id).await {
                Ok(s) => Some(s.current.unwrap_or_else(|| "failed".into())),
                Err(_) => Some("failed".to_string()),
            }
        } else {
            None
        };
        out.push(json!({
            "id": id,
            "kind": named.unwrap_or(job_kind(j.kind)),
            "state": match j.state {
                0 => "running",
                1 => "done",
                _ if error.as_deref() == Some("cancelled") => "cancelled",
                _ => "failed",
            },
            "done": done,
            "total": total,
            "error": error,
        }));
    }
    let mut cancelled = cancelled_jobs().lock().unwrap_or_else(|e| e.into_inner());
    // One whose cancel came too late ended in its own way (AVA1 1.0.33): that is what counts, also
    // once the helper has forgotten it.
    let over = |id: &str| {
        out.iter()
            .any(|o| o["id"] == id && matches!(o["state"].as_str(), Some("done" | "failed")))
    };
    cancelled.retain(|j| j.at.elapsed() < CANCELLED_FOR && !over(&j.id));
    for j in cancelled.iter().filter(|j| j.addr == addr) {
        // Still listed: it is stopping, or it is an operation.
        if !out.iter().any(|o| o["id"] == j.id.as_str()) {
            out.push(json!({
                "id": j.id,
                "kind": j.kind,
                "state": "cancelled",
                "done": 0,
                "total": 0,
                "error": "cancelled",
            }));
        }
    }
    Json(json!({ "jobs": out })).into_response()
}

/// `POST /api/ps4/jobs/{id}/cancel?addr=`
pub async fn job_cancel(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<AddrOnly>,
) -> Response {
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(job) = ava1::hex::decode(&id).and_then(|v| <[u8; 16]>::try_from(v).ok()) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a job id is 32 hex digits",
        );
    };
    match c.job_cancel(&addr, job).await {
        Ok(()) => {
            // In the helper's own writing, whatever case the caller used.
            let id = ava1::hex::encode(&job);
            let kind = started_jobs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&id)
                .copied();
            let at = Instant::now();
            let mut cancelled = cancelled_jobs().lock().unwrap_or_else(|e| e.into_inner());
            cancelled.retain(|j| j.id != id && j.at.elapsed() < CANCELLED_FOR);
            cancelled.push(CancelledJob {
                addr,
                id,
                kind: kind.unwrap_or("copy"),
                at,
            });
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct NewTransfer {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    src: Option<String>,
    dest: Option<String>,
    /// An earlier transfer's `job_id` (32 hex digits): this one resumes it.
    job_id: Option<String>,
    /// Added paused: it waits until it is resumed (Start queue).
    #[serde(default)]
    paused: bool,
}

/// `POST /api/transfers {addr, src, dest, job_id?, paused?}`: queues an upload of a file or folder on this
/// computer into the PS4 folder `dest`. With an earlier transfer's `job_id` it resumes that one.
/// `paused`: it is added paused and waits for a resume.
/// `src` may also be on a saved network source (`remote://<id>/<path>`): it goes to the PS4 as it
/// is read from there, with no copy kept on this computer. Or an http(s) link: this computer
/// downloads it piece by piece as it goes to the PS4, saved under the link's file name (the link
/// must say its size and answer byte ranges).
pub async fn transfer_add(State(st): State<AppState>, Json(b): Json<NewTransfer>) -> Response {
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(dest) = absolute(b.dest) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "dest must be an absolute PS4 folder",
        );
    };
    let remote = b
        .src
        .as_deref()
        .map(str::trim)
        .filter(|s| crate::sources::path::is_remote(s) || crate::link::is_link(s))
        .map(str::to_string);
    let Some(src) = b
        .src
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() || remote.is_some())
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "src must be an absolute path on this computer, a remote:// path on a saved source, or an http(s) link",
        );
    };
    if let Some(link) = remote.as_deref().filter(|s| crate::link::is_link(s)) {
        // Looked at before it is queued: a link that names no file, cannot be reached or cannot
        // be read in pieces says so now, not as a failed upload.
        if let Err(why) = crate::link::save_name(link) {
            return api_err(StatusCode::BAD_REQUEST, "bad_request", why);
        }
        let u = link.to_string();
        match tokio::task::spawn_blocking(move || crate::link::probe(&u)).await {
            Ok(Ok(p)) if p.ranges => {}
            Ok(Ok(_)) => {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "link_no_pieces",
                    "this link's server cannot send the file in pieces",
                )
            }
            Ok(Err(e)) => return crate::link::link_err(&e),
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        }
    } else if let Some(remote) = &remote {
        if let Err(e) = crate::sources::api::stat(remote).await {
            return crate::sources::api::remote_err(&e);
        }
    } else if !src.exists() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{} does not exist", src.display()),
        );
    }
    let job_id = match b.job_id.filter(|j| !j.trim().is_empty()) {
        None => None,
        Some(j) => match crate::transfers::parse_job_id(&j) {
            Some(id) => Some(id),
            None => {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "job_id is 32 hex digits",
                )
            }
        },
    };
    // A copy fetched from a network source goes once its upload is over (sources/fetch.rs).
    let staged = crate::sources::fetch::staging_root()
        .and_then(|root| crate::sources::fetch::staging_dir_of(&root, &src));
    let src = remote.map_or(src, std::path::PathBuf::from);
    match st.transfers.add_job(c, addr, src, dest, job_id, b.paused) {
        Ok(id) => {
            if let Some(dir) = staged {
                crate::sources::fetch::release_after_transfer(st.clone(), id.clone(), dir);
            }
            Json(json!({ "id": id })).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// `GET /api/transfers` → `{transfers, bandwidth_cap_mbps}`: every transfer (of those that ended,
/// the 500 newest), and the speed limit uploads use (null: none).
pub async fn transfer_list(State(st): State<AppState>) -> Response {
    Json(json!({
        "transfers": st.transfers.list(),
        "bandwidth_cap_mbps": st.transfers.settings().bandwidth_cap_mbps,
    }))
    .into_response()
}

fn change(c: Change) -> Response {
    match c {
        Change::Ok => Json(json!({ "ok": true })).into_response(),
        Change::NotFound => api_err(StatusCode::NOT_FOUND, "not_found", "no such transfer"),
        Change::NotNow(state) => api_err(
            StatusCode::CONFLICT,
            "busy",
            format!(
                "only a failed or cancelled transfer can be retried (this one is {})",
                serde_json::to_value(state)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default()
            ),
        ),
    }
}

/// `POST /api/transfers/{id}/cancel`
pub async fn transfer_cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    change(st.transfers.cancel(&id))
}

/// `POST /api/transfers/{id}/retry`: the same job again, so it resumes. One a restore undid
/// (`reason: "undone"`, its words say what was put back): 409 `undone`.
pub async fn transfer_retry(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    if st
        .transfers
        .get(&id)
        .is_some_and(|t| t.reason == Some("undone"))
    {
        return api_err(
            StatusCode::CONFLICT,
            "undone",
            "this transfer was undone and cannot be tried again: start the restore again",
        );
    }
    change(st.transfers.retry(c, &id))
}

#[derive(Deserialize)]
pub struct LogsQuery {
    limit: Option<usize>,
}

/// `GET /api/logs/recent?limit=200`
pub async fn logs_recent(Query(q): Query<LogsQuery>) -> Response {
    let limit = q.limit.unwrap_or(200).min(crate::logs::RING_MAX);
    Json(json!({ "lines": crate::logs::recent(limit) })).into_response()
}

#[derive(Deserialize)]
pub struct LogLevelBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    level: Option<Value>,
    cats: Option<Value>,
    until_s: Option<Value>,
}

/// `GET /api/ps4/log-level?addr=` reads the helper's log levels; `POST /api/ps4/log-level
/// {addr, level?, cats?, until_s?}` sets them (levels 1 error .. 5 trace; a level above info
/// ends after `until_s` seconds, at most a day). Answer: the helper's `{ok, level, cats, until_s}`.
pub async fn log_level_get(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    log_level_call(&st, q.addr, Vec::new()).await
}

pub async fn log_level_set(State(st): State<AppState>, Json(b): Json<LogLevelBody>) -> Response {
    let bad = || {
        api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "level is 1-5, cats is {\"name\": 1-5}, until_s is seconds",
        )
    };
    let mut m = serde_json::Map::new();
    if let Some(l) = b.level {
        let Some(l) = l.as_u64() else { return bad() };
        m.insert("level".into(), json!(l.clamp(1, 5)));
    }
    if let Some(c) = b.cats {
        let Some(c) = c.as_object() else { return bad() };
        let mut cats = serde_json::Map::new();
        for (k, v) in c {
            let Some(v) = v.as_u64() else { return bad() };
            cats.insert(k.clone(), json!(v.clamp(1, 5)));
        }
        m.insert("cats".into(), Value::Object(cats));
    }
    if let Some(u) = b.until_s {
        let Some(u) = u.as_u64() else { return bad() };
        m.insert("until_s".into(), json!(u.min(86_400)));
    }
    let body = serde_json::to_vec(&Value::Object(m)).unwrap_or_default();
    log_level_call(&st, b.addr, body).await
}

async fn log_level_call(st: &AppState, addr: Option<String>, body: Vec<u8>) -> Response {
    let (c, addr) = match client_and_addr(st, addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match c.log_level(&addr, &body).await {
        Ok(reply) => match serde_json::from_slice::<Value>(&reply) {
            Ok(v) if v.get("ok") == Some(&Value::Bool(true)) => Json(v).into_response(),
            Ok(_) => api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "the helper did not take that log level setting",
            ),
            Err(_) => api_err(
                StatusCode::BAD_GATEWAY,
                "unsupported",
                "the helper's answer was not readable",
            ),
        },
        Err(e) => ava1_err(&e),
    }
}

/// A helper method that takes and answers a small JSON object (MgmtText): the body in, the
/// helper's JSON out. `{ok:false, err:"bad_request"}` is a 400; `{ok:false, err:"refused",
/// code}` (the PS4 said no) a 409 with the code; an older helper (unknown method) a 501.
/// [`text_call`] for the other modules (pkg_host's stream install).
pub(crate) async fn text_call_pub(
    st: &AppState,
    addr: Option<String>,
    method: u16,
    body: Value,
) -> Response {
    text_call(st, addr, method, body).await
}

async fn text_call(st: &AppState, addr: Option<String>, method: u16, body: Value) -> Response {
    match text_call_value(st, addr, method, body).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// The helper's JSON answer as it came, `{ok:false, ...}` included (for a caller that keeps
/// something from a refusal, as activation keeps `before`). Unreachable or unreadable: the error.
pub(crate) async fn text_call_raw(
    st: &AppState,
    addr: Option<String>,
    method: u16,
    body: Value,
) -> Result<Value, Box<Response>> {
    let (c, addr) = client_and_addr(st, addr)?;
    let timeout = call_timeout(method, &body);
    let body = serde_json::to_vec(&body).unwrap_or_default();
    let reply = match c.call(&addr, method, &body, timeout).await {
        Ok(r) => r,
        Err(e) => return Err(Box::new(ava1_err(&e))),
    };
    serde_json::from_slice::<Value>(&reply).map_err(|_| {
        Box::new(api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            "the helper's answer was not readable",
        ))
    })
}

/// How long the helper may take to answer: removing a game or an add-on (`pkg.install` `uninstall`,
/// `uninstall_addon`) waits for the PS4's call and then up to 15 s for its files to go.
pub(crate) fn call_timeout(method: u16, body: &Value) -> std::time::Duration {
    if method == gen::METHOD_PKG_INSTALL
        && (body["op"] == "uninstall_addon" || body["op"] == "uninstall")
    {
        std::time::Duration::from_secs(45)
    } else {
        ps4upload_ava1::CALL_TIMEOUT
    }
}

/// [`text_call`], with the helper's `{ok:true, ...}` answer as a value for the caller to use.
fn part_err(v: &Value, reason: &'static str, what: &str) -> Response {
    let part = v.get("part").and_then(Value::as_str).unwrap_or("?");
    api_err(StatusCode::CONFLICT, reason, format!("{what}: {part}"))
}

pub(crate) async fn text_call_value(
    st: &AppState,
    addr: Option<String>,
    method: u16,
    body: Value,
) -> Result<Value, Box<Response>> {
    let body_op = body["op"].as_str().unwrap_or("").to_string();
    let v = text_call_raw(st, addr, method, body).await?;
    if v.get("ok") == Some(&Value::Bool(true)) {
        return Ok(v);
    }
    // The helper's `{ok:false, err, code}` as an HTTP error. Kept inline: the API description
    // generator follows calls two deep from a handler, and these are the routes' error answers.
    let err = v.get("err").and_then(Value::as_str).unwrap_or("");
    let code = v.get("code").and_then(Value::as_str).unwrap_or("");
    let refusal = match err {
        "bad_request" => api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the helper did not take that request",
        ),
        "game_running" => api_err(
            StatusCode::CONFLICT,
            "game_running",
            "that game is running on the PS4: close it first",
        ),
        "not_installed" if body_op == "uninstall_addon" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that add-on is not installed",
        ),
        "not_installed" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that title is not installed",
        ),
        "not_found" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "the PS4 has no such thing (any more)",
        ),
        "not_a_package" if v["errno"] == 2 => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that package is not on the PS4",
        ),
        "not_a_package" => api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            "this is not a PS4 package, or the copy is not complete",
        ),
        "unsupported_type" => api_err(
            StatusCode::BAD_REQUEST,
            "unsupported",
            "this kind of package cannot be installed",
        ),
        "later_part" => crate::pkg_host::later_part(),
        // A package in parts (payload/src/pkg_parts.h): the part's name is what follows ": ".
        "part_missing" => part_err(&v, "part_missing", "a part of this package is missing"),
        "part_size" => part_err(
            &v,
            "part_size",
            "a part of this package is not as long as it should be",
        ),
        "part_foreign" => part_err(
            &v,
            "part_foreign",
            "a package of its own is where the next part should be",
        ),
        "parts_busy" => api_err(
            StatusCode::CONFLICT,
            "busy",
            "other packages in parts are installing: try again when one is done",
        ),
        "parts_failed" | "parts_unavailable" => api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            "the PS4 cannot install a package in parts right now: restart the helper and try again, \
             or join the parts into one file",
        ),
        "protected" => api_err(
            StatusCode::FORBIDDEN,
            "protected",
            "the helper never does that to this one: the PS4 needs it",
        ),
        "no_task" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "the helper does not know that install (it started after it, or the helper restarted)",
        ),
        "not_mounted" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that drive is not connected",
        ),
        "busy" => api_err(
            StatusCode::CONFLICT,
            "busy",
            "something on the PS4 still uses it",
        ),
        "unavailable" => api_err(
            StatusCode::NOT_IMPLEMENTED,
            "unsupported",
            "the PS4 does not offer that here",
        ),
        "no_user" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no user in that slot on the PS4",
        ),
        "not_foreground" => api_err(
            StatusCode::CONFLICT,
            "not_foreground",
            "that user is not the one using the PS4 now: switch to them on the PS4 first",
        ),
        "not_activated" => api_err(
            StatusCode::CONFLICT,
            "not_activated",
            "that user has no account id yet: activate them first",
        ),
        "no_backup" => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "the PS4 has no backup of that user's sign-in to put back",
        ),
        "io" => api_err(
            StatusCode::CONFLICT,
            "io",
            "the PS4 could not read or write part of it; its backup is kept as it was",
        ),
        "not_available" => api_err(
            StatusCode::NOT_IMPLEMENTED,
            "not_available",
            "this PS4 does not have that (its system does not offer the call): nothing was changed",
        ),
        "user_signed_in" => api_err(
            StatusCode::CONFLICT,
            "user_signed_in",
            "that user is signed in on the PS4: sign them out or switch user first",
        ),
        "user_state_unknown" => api_err(
            StatusCode::CONFLICT,
            "user_state_unknown",
            "the PS4 could not say who is signed in, so nothing was deleted",
        ),
        "no_stage" => api_err(
            StatusCode::CONFLICT,
            "io",
            "the picture's files did not reach the PS4: nothing was changed",
        ),
        "readback_mismatch" => api_err(
            StatusCode::CONFLICT,
            "refused",
            "the PS4 did not keep the change: what was there before was put back",
        ),
        "still_there" => api_err(
            StatusCode::CONFLICT,
            "still_there",
            "the PS4 took the request, but the files were still there after 15 s: look again later",
        ),
        "changed" => api_err(
            StatusCode::CONFLICT,
            "changed",
            "it changed on the PS4 since it was listed: look again",
        ),
        "refused" => {
            // The PS4's code, and for an install the package's ids, so the app can offer
            // "uninstall and install again" without guessing from the file name.
            let mut body = json!({
                "error": format!("the PS4 refused it (code {code})"),
                "reason": "refused",
                "code": code,
            });
            if let Some(cid) = v.get("content_id").and_then(Value::as_str) {
                body["content_id"] = json!(cid);
                if let Some(tid) = cid.get(7..16).filter(|_| cid.len() == 36) {
                    body["title_id"] = json!(tid);
                }
            }
            if let Some(a) = v.get("already_installed") {
                body["already_installed"] = a.clone();
            }
            let mut r = (StatusCode::CONFLICT, Json(body)).into_response();
            r.headers_mut().insert(
                "x-ps4-code",
                axum::http::HeaderValue::from_str(code)
                    .unwrap_or(axum::http::HeaderValue::from_static("")),
            );
            r
        }
        _ => api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            format!("the helper said: {err}"),
        ),
    };
    Err(Box::new(refusal))
}

#[derive(Deserialize)]
pub struct LaunchBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
}

/// Launching and closing games is experimental and off until the owner turns it on in the app
/// (`experimental.rs`): 403 `experimental_off`.
fn launch_off() -> Response {
    api_err(
        StatusCode::FORBIDDEN,
        "experimental_off",
        crate::experimental::LAUNCH_OFF,
    )
}

/// `POST /api/ps4/apps/launch {addr, title_id}` → `{ok:true, app_id}`; 403 `experimental_off`
/// unless Settings › Experimental turned it on.
pub async fn app_launch(State(st): State<AppState>, Json(b): Json<LaunchBody>) -> Response {
    if !st.experimental.launch_games() {
        return launch_off();
    }
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    ps4upload_core::clog!(Info, "games", "launch {tid}");
    text_call(
        &st,
        b.addr,
        gen::METHOD_APP_LAUNCH,
        json!({ "title_id": tid }),
    )
    .await
}

#[derive(Deserialize)]
pub struct AddrBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/apps/stop {addr}` → `{ok:true, stopped}` (false: nothing was running); 403
/// `experimental_off` unless Settings › Experimental turned it on.
pub async fn app_stop(State(st): State<AppState>, Json(b): Json<AddrBody>) -> Response {
    if !st.experimental.launch_games() {
        return launch_off();
    }
    ps4upload_core::clog!(Info, "games", "stop the running game");
    text_call(
        &st,
        b.addr,
        gen::METHOD_APP_LIFECYCLE,
        json!({ "op": "stop" }),
    )
    .await
}

/// `GET /api/ps4/apps/running?addr=` → `{ok:true, running, app_id, title_id}` (`title_id` null
/// when nothing runs, or the PS4 does not say).
pub async fn app_running(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    let addr = q.addr.clone();
    let mut v = match text_call_value(
        &st,
        q.addr,
        gen::METHOD_APP_LIFECYCLE,
        json!({ "op": "running" }),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    v["title_id"] = Value::Null;
    if let (true, Some(c), Some(a)) = (v["running"] == true, &st.client, &addr) {
        let titles = crate::console_tools::running_titles(&st, c, a).await;
        v["title_id"] = json!(titles.ok().and_then(|t| t.into_iter().next()));
    }
    Json(v).into_response()
}

/// `GET /api/ps4/rp/readiness?addr=` → `{ok, foreground, slot, account_id, slots:[{slot, user_id}]}`:
/// the PSN account id (base64) Remote Play registration needs, read from the PS4's registry.
pub async fn rp_readiness(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    text_call(&st, q.addr, gen::METHOD_RP_READINESS, json!({})).await
}

/// `GET /api/ps4/temps?addr=` → `{ok:true, cpu, soc, cpu_usage_pct}`: Celsius, and how busy the
/// processor was since the look before in percent (null when the PS4 does not say, and for the
/// usage at the first look; a helper from before it leaves it out). Cheap: fine to poll.
pub async fn temps(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    text_call(&st, q.addr, gen::METHOD_HW_TEMPS, json!({})).await
}

/// `GET /api/ps4/hw/info?addr=` → `{ok:true, model, cpus, memory, sdk_version, uptime_s}` (each
/// null when the PS4 does not say). A helper from before it: 502 `unsupported`. Not tried on a
/// PS4 yet.
pub async fn hw_info(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    text_call(&st, q.addr, gen::METHOD_HW_INFO, json!({})).await
}

/// `GET /api/ps4/volumes?addr=` → `{ok:true, volumes:[{path, fs, total, free, writable, device,
/// drive, drive_id, drive_id_why, drive_name?}]}`: every mounted partition. `drive` is the disk it is
/// on (`da1`: the same for the partitions of one drive), `drive_id` the drive's own id (empty when
/// it can't be told apart), `drive_id_why` what the helper tried to find it (USB and extended
/// storage), `drive_name` the name the user gave it (`PUT /api/ps4/drive-name`). A helper from
/// before them leaves the new fields out.
pub async fn volumes(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    let addr = need_addr(q.addr.clone()).unwrap_or_default();
    match text_call_value(&st, q.addr, gen::METHOD_FS_VOLUMES, json!({})).await {
        Ok(mut v) => {
            // A USB drive appearing goes into the connection's record (link_drops.rs).
            crate::link_drops::note_volumes(&addr, &v);
            crate::drive_names::apply(&st, &addr, &mut v);
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct PowerBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    op: Option<String>,
}

/// Nothing starts by itself on a PS4 that falls asleep (falls_asleep.rs).
fn left_for_rest(op: &str, addr: &str) {
    if matches!(op, "rest" | "off" | "reboot") {
        crate::falls_asleep::sent_to_rest(addr);
    }
}

/// `POST /api/ps4/power {addr, op: "reboot"|"rest"|"off"}` → `{ok:true}`. The PS4 does not do it:
/// 409 `refused` with its code.
pub async fn power(State(st): State<AppState>, Json(b): Json<PowerBody>) -> Response {
    let op = b.op.unwrap_or_default();
    if !matches!(op.as_str(), "reboot" | "rest" | "off") {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "op is reboot, rest or off",
        );
    }
    ps4upload_core::clog!(Info, "power", "{op}");
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(x) => x,
        Err(r) => return *r,
    };
    // Not reached at all: it was not told. Only a connection that ends after that says it was.
    if let Err(e) = c.session(&addr).await {
        return ava1_err(&e);
    }
    let body = serde_json::to_vec(&json!({ "op": op })).unwrap_or_default();
    match c
        .call(
            &addr,
            gen::METHOD_POWER_CONTROL,
            &body,
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
    {
        Ok(reply) => match serde_json::from_slice::<Value>(&reply) {
            Ok(v) if v["ok"] == false => {
                let code = v["code"].as_str().unwrap_or("");
                api_err(
                    StatusCode::CONFLICT,
                    "refused",
                    format!("the PS4 refused it (code {code})"),
                )
            }
            Ok(v) => {
                left_for_rest(&op, &addr);
                Json(v).into_response()
            }
            Err(_) => {
                left_for_rest(&op, &addr);
                Json(json!({ "ok": true })).into_response()
            }
        },
        // The PS4 going to rest, restarting or turning off cuts the link before the answer comes
        // back (seen on a PS4 Pro 9.00 with rest): that is the command working.
        Err(e) if went_away(&e) => {
            ps4upload_core::clog!(
                Info,
                "power",
                "{op}: the PS4 closed the connection, as it does"
            );
            left_for_rest(&op, &addr);
            Json(json!({ "ok": true, "went_away": true })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

/// `POST /api/ps4/power/tick {addr}`: the PS4's idle time starts again, so it does not go into
/// rest mode by itself while the app works with it. The app asks every two minutes during a job;
/// the helper does it at most once in 45 seconds. `{ok, ticked}`, or `{ok:false, err}`:
/// `not_available` from a PS4 without the call, `bad_request` from an older helper.
pub async fn power_tick(State(st): State<AppState>, Json(b): Json<AddrBody>) -> Response {
    match text_call_raw(
        &st,
        b.addr,
        gen::METHOD_POWER_CONTROL,
        json!({ "op": "tick" }),
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(r) => *r,
    }
}

/// The connection ended rather than an answer saying no.
fn went_away(e: &ava1::Ava1Error) -> bool {
    matches!(
        e,
        ava1::Ava1Error::Closed | ava1::Ava1Error::Lost(_) | ava1::Ava1Error::Timeout
    )
}

#[derive(Deserialize)]
pub struct InstallBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// A .pkg already on the PS4 (/data, USB).
    path: Option<String>,
    /// Install though another device is installing on this PS4.
    #[serde(default)]
    force: bool,
    /// Install over a game the PS4 refuses as already installed (a backport).
    #[serde(default)]
    over: bool,
}

/// `GET /api/ps4/install/probe?addr=` → `{ok:true, available, why}`: whether the PS4's
/// background installer can be used from the helper.
pub async fn install_probe(State(st): State<AppState>, Query(q): Query<PathQuery>) -> Response {
    text_call(
        &st,
        q.addr,
        gen::METHOD_PKG_INSTALL,
        json!({ "op": "probe" }),
    )
    .await
}

/// `POST /api/ps4/install {addr, path, over?}` → `{ok:true, task, content_id, title_id, type, size,
/// patch}`; the PS4 says no: 409 `refused` (code 0x80990088: already installed). A PS4 whose own
/// installer cannot be used installs it through nexHEN's when that runs: the same answer, with
/// `via: "nexhen"`.
pub async fn install_start(State(st): State<AppState>, Json(b): Json<InstallBody>) -> Response {
    let Some(path) = absolute(b.path) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is the .pkg on the PS4",
        );
    };
    ps4upload_core::clog!(Info, "install", "install {path}");
    let Some(addr) = need_addr(b.addr.clone()) else {
        return missing_addr();
    };
    if let Some(c) = &st.client {
        crate::just_there::wait(c, &addr).await;
        if crate::pkg_host::is_later_on_console(c, &addr, &path).await {
            return crate::pkg_host::later_part();
        }
    }
    // One device installs at a time (mesh_api.rs).
    let turn = match crate::mesh_api::install_turn(&st, &addr, &path, b.force).await {
        Ok(t) => t,
        Err(r) => return *r,
    };
    // Its steps and end are kept (install_runs.rs): the package is already on the PS4.
    let run = crate::install_runs::RunHandle::begin(&st, &addr, "console", &path).holding(turn);
    run.skip("deliver", "the package is already on the PS4");
    run.phase("install");
    match text_call_value(
        &st,
        b.addr,
        gen::METHOD_PKG_INSTALL,
        json!({ "op": "start", "path": path, "over": if b.over { "1" } else { "0" } }),
    )
    .await
    {
        Ok(mut v) => {
            crate::install_runs::started(&st, &run, &v);
            if let Some(o) = v.as_object_mut() {
                o.insert("install_id".into(), json!(run.id()));
            }
            Json(v).into_response()
        }
        Err(r) => {
            let r = install_through_nexhen(&addr, &run, &path, *r).await;
            if r.status() != StatusCode::OK {
                return run.fail_from(r).await;
            }
            // What the package is, from its header (the PS4's installer would have said).
            let info = match &st.client {
                Some(c) => crate::pkg_host::info_on_console(c, &addr, &path).await,
                None => None,
            };
            let bytes = axum::body::to_bytes(r.into_body(), 64 << 10)
                .await
                .unwrap_or_default();
            let mut v: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                if let Some(i) = info {
                    o.insert("content_id".into(), json!(i.content_id));
                    o.insert("title_id".into(), json!(i.title_id));
                    o.insert("type".into(), json!(i.bgft_type));
                    o.insert("size".into(), json!(i.size));
                    o.insert("patch".into(), json!(i.patch));
                }
                o.insert("install_id".into(), json!(run.id()));
            }
            crate::install_runs::started(&st, &run, &v);
            Json(v).into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct InstallCheckBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The .pkg on the PS4.
    path: Option<String>,
}

/// `POST /api/ps4/install/check {addr, path}` → `{ok:true, checked}`, or what `POST /api/ps4/install`
/// would refuse the file with (`not_found`, `not_a_package`, `unsupported`, `later_part`, `part_missing`,
/// `part_size`, `part_foreign`). Nothing is started. `checked` is false when the helper on the PS4
/// is too old to say. The queue asks before it uninstalls a game to install it again.
pub async fn install_check(
    State(st): State<AppState>,
    Json(b): Json<InstallCheckBody>,
) -> Response {
    let Some(path) = absolute(b.path) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is the .pkg on the PS4",
        );
    };
    let (c, addr) = match client_and_addr(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if crate::pkg_host::is_later_on_console(&c, &addr, &path).await {
        return crate::pkg_host::later_part();
    }
    let ask = json!({ "op": "check", "path": path });
    let said = match text_call_raw(
        &st,
        Some(addr.clone()),
        gen::METHOD_PKG_INSTALL,
        ask.clone(),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    // A helper from before this op does not take the request.
    if said["ok"] == json!(true) || said["err"] == "bad_request" {
        return Json(json!({ "ok": true, "checked": said["ok"] == json!(true) })).into_response();
    }
    match text_call_value(&st, Some(addr), gen::METHOD_PKG_INSTALL, ask).await {
        Ok(_) => Json(json!({ "ok": true, "checked": true })).into_response(),
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
pub struct UninstallBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
    /// "game" (default: the game with its patch and add-ons) or "patch" (only the patch).
    what: Option<String>,
}

/// `POST /api/ps4/uninstall {addr, title_id, what?}` → `{ok:true, title_id}`; 409 `refused`
/// with the PS4's code; not installed: 404 `not_found`; while that game runs: 409
/// `game_running` (close it first).
pub async fn uninstall(State(st): State<AppState>, Json(b): Json<UninstallBody>) -> Response {
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let what = if b.what.as_deref() == Some("patch") {
        "patch"
    } else {
        "game"
    };
    ps4upload_core::clog!(Info, "install", "uninstall {what} {tid}");
    let done = text_call(
        &st,
        b.addr.clone(),
        gen::METHOD_PKG_INSTALL,
        json!({ "op": "uninstall", "title_id": tid, "what": what }),
    )
    .await;
    if what == "game" && done.status().is_success() {
        if let Ok((c, addr)) = client_and_addr(&st, b.addr) {
            let listed = || async {
                let games = crate::games::installed(&st, &c, &addr).await.ok()?;
                Some(games.iter().any(|g| g.title_id == tid))
            };
            if !leaves_the_list(listed, UNLISTED_WAIT, UNLISTED_LOOK).await {
                ps4upload_core::clog!(Info, "install", "{tid} is gone, its entry not yet");
            }
        }
    }
    done
}

/// How long a game's entry is waited for after its files are gone, and how often it is looked at.
const UNLISTED_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const UNLISTED_LOOK: std::time::Duration = std::time::Duration::from_millis(250);

/// The PS4 takes a game's files first and its entry in the list after them, and does not say when it
/// is through. An install of the same game that comes in between could lose its new entry to that
/// (seen on the pretend PS4 only). `listed` is None when the list can't be read: not waited then.
/// False when the entry stayed, which is no failed uninstall.
async fn leaves_the_list<F: std::future::Future<Output = Option<bool>>>(
    mut listed: impl FnMut() -> F,
    wait: std::time::Duration,
    look: std::time::Duration,
) -> bool {
    let started = std::time::Instant::now();
    while listed().await == Some(true) {
        if started.elapsed() >= wait {
            return false;
        }
        tokio::time::sleep(look).await;
    }
    true
}

#[cfg(test)]
mod unlisted_tests {
    use super::leaves_the_list;
    use std::time::Duration;

    #[tokio::test]
    async fn an_uninstalled_game_is_waited_for_until_it_left_the_list() {
        let run = |answers: Vec<Option<bool>>| async move {
            let mut n = 0;
            let left = leaves_the_list(
                || {
                    n += 1;
                    std::future::ready(answers[(n - 1).min(answers.len() - 1)])
                },
                Duration::from_millis(60),
                Duration::from_millis(5),
            )
            .await;
            (left, n)
        };
        assert_eq!(run(vec![Some(false)]).await, (true, 1));
        assert_eq!(
            run(vec![Some(true), Some(true), Some(false)]).await,
            (true, 3)
        );
        assert_eq!(run(vec![None]).await, (true, 1));
        assert!(!run(vec![Some(true)]).await.0);
    }
}

#[derive(Deserialize)]
pub struct InstallStatusQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    task: Option<i64>,
}

/// `GET /api/ps4/install/status?addr=&task=` → `{ok:true, task, transferred, length, error,
/// rest_sec, preparing, local_copy, lately?}`. An install nexHEN's installer took also says
/// `via: "nexhen"`, and `message` when it failed. `lately` (`{bytes_per_sec, reading}`): how the PS4
/// fetched the package from this computer in the last half minute, after an even flow only.
pub async fn install_status(
    State(st): State<AppState>,
    Query(q): Query<InstallStatusQuery>,
) -> Response {
    let Some(task) = q.task else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "task is the install's number",
        );
    };
    let addr = need_addr(q.addr.clone()).unwrap_or_default();
    match install_state(&st, q.addr, task).await {
        Ok(v) => {
            // The PS4 shows "install finished" or "failed" once, the first time it reads so.
            crate::messages::install_status_seen(&st, &addr, task, &v);
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

/// How the install `task` stands: the PS4's own installer says, or nexHEN's for one it took.
pub(crate) async fn install_state(
    st: &AppState,
    addr: Option<String>,
    task: i64,
) -> Result<Value, Box<Response>> {
    let host = need_addr(addr.clone()).unwrap_or_default();
    let mut now = if crate::nexhen::is_task(task) {
        if host.is_empty() {
            return Err(Box::new(crate::missing_addr()));
        }
        crate::nexhen::install_status(&host, task).await
    } else {
        let now = text_call_value(
            st,
            addr,
            gen::METHOD_PKG_INSTALL,
            json!({ "op": "status", "task": task.to_string() }),
        )
        .await;
        // A failed one was taken off the PS4's list: it is told as it ended, not as unknown.
        now.or_else(|e| st.queue.install_failure(&host, task).ok_or(e))
    };
    if let Ok(v) = &mut now {
        say_lately(st, &host, task, v);
    }
    now
}

/// While the PS4 fetches the package from this computer: how fast that went lately, where a cause
/// can be named (serve_pace.rs).
fn say_lately(st: &AppState, host: &str, task: i64, v: &mut Value) {
    use crate::install_runs::{num, token_of, url_of};
    if num(v, "transferred") >= num(v, "length") {
        return;
    }
    let url = url_of(host, task);
    let lately = url
        .as_deref()
        .and_then(token_of)
        .and_then(|t| st.pkg_host.lately(t));
    if let (Some(o), Some(l)) = (v.as_object_mut(), lately) {
        o.insert("lately".into(), json!(l));
    }
}

/// The PS4's own installer could not be used for this one (`failed`, its answer): nexHEN's, when it
/// runs there, as the last resort. Its start answer, or `failed` when there is no nexHEN.
pub(crate) async fn install_through_nexhen(
    addr: &str,
    run: &crate::install_runs::RunHandle,
    target: &str,
    failed: Response,
) -> Response {
    if failed.status() != StatusCode::NOT_IMPLEMENTED {
        return failed;
    }
    match crate::nexhen::install_instead(addr, target).await {
        None => failed,
        Some(Ok(task)) => {
            run.update(|r| r.via = Some("nexhen".into()));
            Json(json!({ "ok": true, "task": task, "via": "nexhen" })).into_response()
        }
        Some(Err(e)) => api_err(
            StatusCode::CONFLICT,
            "refused",
            format!("the PS4's installer is not available, and nexHEN's did not take it: {e}"),
        ),
    }
}

/// The helper's logs `GET /api/ps4/logs` can show, by the name the app asks for.
pub const HELPER_LOGS: &[(&str, &str)] = &[
    ("startup", "/data/ps4upload/startup.log"),
    ("stderr", "/data/ps4upload/stderr.log"),
    ("events", "/data/ps4upload/ava1_events.log"),
];
/// How much of a helper log is read by default, and at most.
pub const HELPER_LOG_TAIL: u64 = 64 << 10;
pub const HELPER_LOG_TAIL_MAX: u64 = 1 << 20;

#[derive(Deserialize)]
pub struct HelperLogQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    file: Option<String>,
    tail: Option<u64>,
}

/// `GET /api/ps4/logs?addr=&file=startup|stderr|events&tail=65536`: the end of one of the
/// helper's logs, read over AVA1. A cut start begins at the next whole line.
pub async fn helper_log(State(st): State<AppState>, Query(q): Query<HelperLogQuery>) -> Response {
    let (c, addr) = match client_and_addr(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let name = q.file.as_deref().unwrap_or("startup").trim();
    let Some((file, path)) = HELPER_LOGS.iter().find(|(n, _)| *n == name) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "file is startup, stderr or events",
        );
    };
    let tail = q
        .tail
        .unwrap_or(HELPER_LOG_TAIL)
        .clamp(1, HELPER_LOG_TAIL_MAX);
    let (size, mut bytes) = match crate::bugreport::console_tail(&c, &addr, path, tail).await {
        Ok(v) => v,
        Err(e) => return ava1_err(&e),
    };
    let truncated = size > bytes.len() as u64;
    if truncated {
        if let Some(nl) = bytes.iter().position(|b| *b == b'\n') {
            bytes.drain(..=nl);
        }
    }
    Json(json!({
        "file": file,
        "path": path,
        "size": size,
        "text": String::from_utf8_lossy(&bytes),
        "truncated": truncated,
    }))
    .into_response()
}

/// `POST /api/bugreport {addr?, what_happened?, app_log?, screenshots?: [{name?, data_base64}]}`
#[derive(Deserialize)]
pub struct ReportFileQuery {
    name: Option<String>,
}

/// `GET /api/bugreport/file?name=ps4upload-report-YYYYMMDD-HHMMSS.zip` → that report, made before
/// with `POST /api/bugreport`, as a download. For a page in a browser and for the phone app: their
/// reports lie where the person cannot reach them. Only a report's own name is taken, never a
/// path: 400 `bad_request`. None of that name: 404 `not_found`.
pub async fn bugreport_file(
    State(st): State<AppState>,
    Query(q): Query<ReportFileQuery>,
) -> Response {
    let name = q.name.unwrap_or_default();
    if !crate::bugreport::is_report_name(&name) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "name: a report's name, as POST /api/bugreport answered it",
        );
    }
    let none = || {
        api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("no report {name}"),
        )
    };
    let Some(dir) = crate::bugreport::report_dir(st.report_dir.as_deref(), st.data_dir.as_deref())
    else {
        return none();
    };
    let path = dir.join(&name);
    // A file of its own, no link to another: the folder may be Downloads, where anything can lie.
    match tokio::fs::symlink_metadata(&path).await {
        Ok(m) if m.is_file() && m.len() <= crate::bugreport::REPORT_FILE_MAX => {}
        _ => return none(),
    }
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/zip".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    disposition_as("attachment", &name),
                ),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => none(),
    }
}

pub async fn bugreport(
    State(st): State<AppState>,
    body: Option<Json<crate::bugreport::Request>>,
) -> Response {
    let mut req = body.map(|Json(b)| b).unwrap_or_default();
    req.addr = crate::given_addr(req.addr.take());
    let status = match (&st.client, &req.addr) {
        (Some(c), Some(a)) => c.node_status(a).await.ok().map(|s| crate::status_json(&s)),
        _ => None,
    };
    let Some(dir) = crate::bugreport::report_dir(st.report_dir.as_deref(), st.data_dir.as_deref())
    else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "no folder to write the report to",
        );
    };
    match crate::bugreport::build(
        st.client.as_deref(),
        req,
        &dir,
        status,
        st.data_dir.as_deref(),
    )
    .await
    {
        Ok(w) => {
            ps4upload_core::clog!(
                Info,
                "report",
                "bug report written: {} ({} bytes)",
                w.name,
                w.bytes
            );
            Json(json!(w)).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_names() {
        assert_eq!(typed_code(&Some(json!("012345"))), Some(12345));
        assert_eq!(typed_code(&Some(json!(12345))), Some(12345));
        assert_eq!(typed_code(&Some(json!("12345"))), None);
        assert_eq!(typed_code(&Some(json!("12a456"))), None);
        assert_eq!(typed_code(&None), None);
        assert_eq!(
            disposition_as("attachment", "/data/Ä b\".txt"),
            "attachment; filename=\"_ b_.txt\"; filename*=UTF-8''%C3%84%20b%22.txt"
        );
    }
}
