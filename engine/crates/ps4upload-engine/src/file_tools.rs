//! Copy, move, permissions and small text files on the PS4: `job.copy` (a job the helper runs,
//! followed and stopped through `/api/ps4/jobs`), `fs.rename` for a move on one drive,
//! `fs.chmod` and `fs.write`. The helper applies its own path rules (writable roots only, never the
//! trust store); the engine also keeps save data out, as delete does.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{client_and_addr_pub, started_jobs};
use crate::{api_err, ava1_err, path_policy, AppState};

/// The largest file `fs/write` takes (it is for small text files: a config, a note).
pub const WRITE_MAX: usize = 1 << 20;

#[derive(Deserialize)]
pub struct CopyBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub from: Option<String>,
    /// The new path (not the folder it goes into).
    pub to: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
}

fn not_allowed() -> Response {
    api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "the helper does not change that path (outside the PS4's writable folders, the helper's \
         own folder, or save data)",
    )
}

/// Clean absolute paths, trailing slashes dropped; None when either is not.
fn two_paths(from: Option<String>, to: Option<String>) -> Option<(String, String)> {
    let clean = |p: Option<String>| {
        let p = p?.trim().to_string();
        let p = if p.len() > 1 {
            p.trim_end_matches('/').to_string()
        } else {
            p
        };
        path_policy::is_clean(&p).then_some(p)
    };
    Some((clean(from)?, clean(to)?))
}

/// `from` inside `to` or the other way round (a folder copied into itself).
fn overlap(a: &str, b: &str) -> bool {
    path_policy::under(a, b, false) || path_policy::under(b, a, false)
}

/// How long a copy waits for its destination to be free.
const CLEARED_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Starts the copy. Right after one to the same place was stopped, the PS4 is still taking away
/// what that one left ("busy"): it is asked again for a while.
async fn start_copy(
    c: &ps4upload_ava1::Client,
    addr: &str,
    from: &str,
    to: &str,
    mv: bool,
    overwrite: bool,
) -> Result<[u8; 16], ava1::Ava1Error> {
    crate::just_there::wait(c, addr).await;
    let until = std::time::Instant::now() + CLEARED_WITHIN;
    loop {
        match c.job_copy(addr, from, to, mv, overwrite).await {
            Err(ava1::Ava1Error::Refused { code, message })
                if code == gen::ERR_BUSY
                    && message != "falling_asleep"
                    && !ps4upload_ava1::upload::is_unfinished_there(code, &message)
                    && std::time::Instant::now() < until =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            r => return r,
        }
    }
}

async fn copy_job(st: AppState, b: CopyBody, mv: bool) -> Response {
    let (c, addr) = match client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some((from, to)) = two_paths(b.from, b.to) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "from and to are absolute PS4 paths",
        );
    };
    if overlap(&from, &to) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a folder cannot go into itself",
        );
    }
    let source_ok = if mv {
        path_policy::may_delete(&from)
    } else {
        !path_policy::in_protected(&from)
    };
    if !source_ok || !path_policy::may_delete(&to) {
        return not_allowed();
    }
    if mv && !b.overwrite {
        // On one drive a move is a rename: done at once, no job.
        match c.fs_rename(&addr, &from, &to).await {
            Ok(()) => {
                ps4upload_core::clog!(Info, "files", "move {from} -> {to}");
                return Json(json!({ "ok": true, "moved": true })).into_response();
            }
            Err(ava1::Ava1Error::Refused { code, .. }) if code == gen::ERR_CROSS_DEVICE => {}
            Err(e) => return ava1_err(&e),
        }
    }
    match start_copy(&c, &addr, &from, &to, mv, b.overwrite).await {
        Ok(id) => {
            let id = ava1::hex::encode(&id);
            started_jobs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), if mv { "move" } else { "copy" });
            ps4upload_core::clog!(
                Info,
                "files",
                "{} {from} -> {to}: job {id}",
                if mv { "move" } else { "copy" }
            );
            Json(json!({ "job": id })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

/// `POST /api/ps4/fs/copy {addr, from, to, overwrite?}` → `{job}`: the helper copies on the PS4
/// itself, as a job (`/api/ps4/jobs` follows and stops it). `to` exists and no `overwrite`: the
/// job fails with `exists`.
pub async fn copy(State(st): State<AppState>, Json(b): Json<CopyBody>) -> Response {
    copy_job(st, b, false).await
}

/// `POST /api/ps4/fs/move {addr, from, to, overwrite?}` → `{ok:true, moved:true}` when it was a
/// rename on one drive, else `{job}`: copied to the other drive, each file deleted from the first
/// once its copy is safe.
pub async fn move_to(State(st): State<AppState>, Json(b): Json<CopyBody>) -> Response {
    copy_job(st, b, true).await
}

#[derive(Deserialize)]
pub struct ChmodBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub path: Option<String>,
    /// Octal digits as text ("755", "0644") or a number (the bits).
    pub mode: Option<Value>,
}

/// The permission bits from `"755"`, `"0644"` or a number; None past 0o7777.
pub fn parse_mode(v: &Value) -> Option<u32> {
    let m = match v {
        Value::String(s) => u32::from_str_radix(s.trim(), 8).ok()?,
        Value::Number(n) => u32::try_from(n.as_u64()?).ok()?,
        _ => return None,
    };
    (m <= 0o7777).then_some(m)
}

/// `POST /api/ps4/fs/chmod {addr, path, mode: "755"}` → `{ok:true, mode:"755"}`: one file or
/// folder (not what is inside it).
pub async fn chmod(State(st): State<AppState>, Json(b): Json<ChmodBody>) -> Response {
    let (c, addr) = match client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(mode) = b.mode.as_ref().and_then(parse_mode) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "mode is octal permission digits such as 755 or 644",
        );
    };
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| path_policy::is_clean(p))
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is an absolute PS4 path",
        );
    };
    if !path_policy::may_delete(&path) {
        return not_allowed();
    }
    match c.fs_chmod(&addr, &path, mode).await {
        Ok(()) => {
            ps4upload_core::clog!(Info, "files", "chmod {mode:o} {path}");
            Json(json!({ "ok": true, "mode": format!("{mode:o}") })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct WriteBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub path: Option<String>,
    /// The file's text (UTF-8).
    pub text: Option<String>,
    /// Replace a file that is there (else 409 `exists`).
    #[serde(default)]
    pub overwrite: bool,
}

/// `POST /api/ps4/fs/write {addr, path, text, overwrite?}` → `{ok:true, bytes}`: a small text
/// file (at most 1 MiB), written whole: the old file stays until the new one is complete.
pub async fn write(State(st): State<AppState>, Json(b): Json<WriteBody>) -> Response {
    let (c, addr) = match client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(path) = b
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| path_policy::is_clean(p) && !p.ends_with('/'))
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is an absolute PS4 file path",
        );
    };
    let text = b.text.unwrap_or_default();
    if text.len() > WRITE_MAX {
        return api_err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "a file written this way is at most 1 MiB: upload bigger ones",
        );
    }
    if !path_policy::may_delete(&path) {
        return not_allowed();
    }
    match c
        .fs_write(&addr, &path, text.as_bytes(), !b.overwrite)
        .await
    {
        Ok(()) => {
            ps4upload_core::clog!(Info, "files", "write {path} ({} bytes)", text.len());
            Json(json!({ "ok": true, "bytes": text.len() })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[derive(Deserialize)]
pub struct ExtractBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The .zip on the PS4.
    pub path: Option<String>,
    /// The folder it unpacks into (made when missing).
    pub dest: Option<String>,
    /// Replace files that are already there (else the job refuses before writing anything).
    #[serde(default)]
    pub overwrite: bool,
}

/// An extract job this engine started on a PS4.
struct Extract {
    /// The PS4's host, lower case.
    host: String,
    job: [u8; 16],
    /// The folder it unpacks into.
    dest: String,
}

fn extracts() -> &'static std::sync::Mutex<Vec<Extract>> {
    static E: std::sync::OnceLock<std::sync::Mutex<Vec<Extract>>> = std::sync::OnceLock::new();
    E.get_or_init(Default::default)
}

/// The folders the extracts this engine started on `addr` still unpack into. The helper writes
/// each file under a temporary `.zip-<16 hex>.ava-part` name beside it, so anything by such a
/// name under one of these folders is in use (Cleanup leaves it). A PS4 that does not say how
/// its jobs stand counts as still unpacking.
pub(crate) async fn extract_dests(c: &ps4upload_ava1::Client, addr: &str) -> Vec<String> {
    let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
    let known = |e: &Extract| e.host == host;
    if !extracts()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(known)
    {
        return Vec::new();
    }
    // The jobs the PS4 still runs: one that ended, or that it no longer lists, is over.
    let running: Option<Vec<[u8; 16]>> = c.job_list(addr).await.ok().map(|jobs| {
        jobs.into_iter()
            .filter(|j| j.state == 0)
            .map(|j| j.job_id)
            .collect()
    });
    let mut all = extracts().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(running) = &running {
        all.retain(|e| e.host != host || running.contains(&e.job));
    }
    all.iter()
        .filter(|e| known(e))
        .map(|e| e.dest.trim_end_matches('/').to_string())
        .filter(|d| !d.is_empty())
        .collect()
}

/// `POST /api/ps4/fs/extract {addr, path, dest, overwrite?}` → `{job}`: the helper unpacks a .zip
/// already on the PS4 into `dest` (stored and deflate entries), as a job (`/api/ps4/jobs`, kind
/// `extract`). It checks every name (no absolute path, no `..`), every method, the files already
/// there and the free space before it writes anything.
pub async fn extract(State(st): State<AppState>, Json(b): Json<ExtractBody>) -> Response {
    let (c, addr) = match client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some((path, dest)) = two_paths(b.path, b.dest) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path and dest are absolute PS4 paths",
        );
    };
    if !path.to_ascii_lowercase().ends_with(".zip") {
        return api_err(
            StatusCode::BAD_REQUEST,
            "archive_unsupported",
            "only a .zip is unpacked on the PS4",
        );
    }
    if path_policy::in_protected(&path) || !path_policy::may_delete(&dest) {
        return not_allowed();
    }
    let mut args = json!({ "path": path, "dest": dest });
    if b.overwrite {
        args["overwrite"] = json!("1");
    }
    crate::just_there::wait(&c, &addr).await;
    match c
        .job_run(
            &addr,
            gen::JOB_OP_ARCHIVE_EXTRACT,
            args.to_string().as_bytes(),
        )
        .await
    {
        Ok(job) => {
            let id = ava1::hex::encode(&job);
            started_jobs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), "extract");
            extracts()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Extract {
                    host: ps4upload_ava1::client::host_of(&addr).to_ascii_lowercase(),
                    job,
                    dest: dest.clone(),
                });
            ps4upload_core::clog!(Info, "files", "extract {path} -> {dest}: job {id}");
            Json(json!({ "job": id })).into_response()
        }
        Err(e) => ava1_err(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Right after a stopped copy the PS4 still clears its place: the next copy there waits for it
    /// instead of failing. Any other refusal is said at once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_copy_waits_while_its_place_is_being_cleared() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/data/a.bin", vec![1, 2, 3]);
        let addr = node.console();
        let copy =
            |to: &'static str| start_copy(&node.client, &addr, "/data/a.bin", to, false, false);
        node.refuse(gen::METHOD_JOB_COPY, 2, gen::ERR_BUSY);
        copy("/data/b.bin").await.unwrap();
        assert_eq!(node.file("/data/b.bin"), Some(vec![1, 2, 3]));
        node.refuse(gen::METHOD_JOB_COPY, 1, gen::ERR_PATH);
        let e = copy("/data/c.bin").await.unwrap_err();
        assert!(matches!(e, ava1::Ava1Error::Refused { code, .. } if code == gen::ERR_PATH));
        assert_eq!(node.file("/data/c.bin"), None);
    }

    /// A PS4 that does not answer still counts as unpacking: Cleanup must not take the files an
    /// extract writes because the PS4 could not be asked.
    #[tokio::test]
    async fn an_extract_counts_as_running_while_the_ps4_cannot_say() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-extracts-{}", std::process::id()));
        let c = ps4upload_ava1::Client::open(&dir).unwrap();
        // A port nothing listens on.
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let addr = format!("localhost:{port}");
        assert!(extract_dests(&c, &addr).await.is_empty());
        extracts().lock().unwrap().push(Extract {
            host: "localhost".into(),
            job: [7; 16],
            dest: "/data/unpack-test/".into(),
        });
        assert_eq!(extract_dests(&c, &addr).await, ["/data/unpack-test"]);
        extracts().lock().unwrap().retain(|e| e.job != [7; 16]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modes_and_paths() {
        assert_eq!(parse_mode(&json!("755")), Some(0o755));
        assert_eq!(parse_mode(&json!("0644")), Some(0o644));
        assert_eq!(parse_mode(&json!(493)), Some(0o755));
        assert_eq!(parse_mode(&json!("8")), None);
        assert_eq!(parse_mode(&json!("17777")), None);
        assert_eq!(parse_mode(&json!(true)), None);
        assert_eq!(
            two_paths(Some("/data/a/".into()), Some(" /data/b".into())),
            Some(("/data/a".into(), "/data/b".into()))
        );
        assert_eq!(
            two_paths(Some("data/a".into()), Some("/data/b".into())),
            None
        );
        assert!(overlap("/data/a", "/data/a/b"));
        assert!(!overlap("/data/a", "/data/ab"));
    }
}
