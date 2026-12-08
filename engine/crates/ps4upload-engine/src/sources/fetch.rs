//! Copies from a saved source to this computer: `POST /api/sources/fetch`. What the app uses
//! to send a file or folder from a server to the PS4 (fetched here first, then the usual upload),
//! and what an assistant asks for with `sources_fetch`.
//!
//! A fetch is a background job kept in memory; `GET /api/sources/fetch/{id}` follows it. Files go
//! to `dest_dir` when given, else to a folder of the engine's own (`<data>/staging/sources/<id>`).
//! A file is written as `<name>.part` and renamed once whole, so a cut-off copy is never taken
//! for a finished one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::Path as UrlPath;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::{api, path, RemoteError};

/// The bytes one read from the source asks for.
const CHUNK: u64 = 4 << 20;
/// Files one fetch copies at most.
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// One fetch as `GET /api/sources/fetch/{id}` shows it.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: String,
    /// What is copied (`remote://...`).
    pub src: String,
    /// The folder it goes into.
    pub dest: String,
    /// The copy itself once there: the file, or the folder named like the source's.
    pub local_path: String,
    pub state: State,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub error: Option<String>,
}

struct Job {
    view: Mutex<View>,
    done: AtomicU64,
    cancel: AtomicBool,
}

fn jobs() -> &'static Mutex<HashMap<String, Arc<Job>>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Arc<Job>>>> = OnceLock::new();
    JOBS.get_or_init(Default::default)
}

fn job(id: &str) -> Option<Arc<Job>> {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
}

fn view_of(j: &Job) -> View {
    let mut v = j.view.lock().unwrap_or_else(|e| e.into_inner()).clone();
    v.bytes_done = j.done.load(Ordering::Relaxed);
    v
}

/// Where a fetch with no `dest_dir` goes.
fn staging(id: &str) -> Result<PathBuf, String> {
    #[cfg(test)]
    let base = Some(super::test_dir("staging"));
    #[cfg(not(test))]
    let base = ps4upload_core::state_dir::state_dir().map(|d| d.join("staging").join("sources"));
    base.map(|b| b.join(id))
        .ok_or_else(|| "no data folder to copy into; give dest_dir".to_string())
}

#[derive(Deserialize)]
pub struct FetchBody {
    /// The file or folder on a saved source (`remote://<id>/<path>`).
    pub path: String,
    /// A folder on this computer; left out, one of the engine's own.
    #[serde(default)]
    pub dest_dir: Option<String>,
}

/// `POST /api/sources/fetch {path, dest_dir?}` → `{id, dest, local_path}`: starts copying a file
/// or folder from a saved source to this computer.
pub async fn start(Json(b): Json<FetchBody>) -> Response {
    let src = b.path.trim().to_string();
    let parsed = match path::parse(&src) {
        Ok(p) => p,
        Err(e) => return api::remote_err(&e),
    };
    let entry = match api::stat(&src).await {
        Ok(e) => e,
        Err(e) => return api::remote_err(&e),
    };
    let files = if entry.is_dir {
        match api::walk(&src, MAX_FILES + 1).await {
            Ok(v) if v.len() > MAX_FILES => {
                return crate::api_err(
                    StatusCode::BAD_REQUEST,
                    "too_many",
                    format!("this folder holds more than {MAX_FILES} files"),
                )
            }
            Ok(v) => v,
            Err(e) => return api::remote_err(&e),
        }
    } else {
        vec![(src.clone(), entry.clone())]
    };
    let mut r = [0u8; 6];
    let _ = getrandom::fill(&mut r);
    let id = format!(
        "f{}",
        r.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let dest = match b
        .dest_dir
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(d) if Path::new(d).is_absolute() => PathBuf::from(d),
        Some(_) => {
            return crate::api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "dest_dir must be a full path on this computer",
            )
        }
        None => match staging(&id) {
            Ok(d) => d,
            Err(e) => return crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
        },
    };
    let name = parsed
        .path
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("source")
        .to_string();
    let local_path = dest.join(&name);
    if local_path.exists() {
        return crate::api_err(
            StatusCode::CONFLICT,
            "exists",
            format!("{} is already there", local_path.display()),
        );
    }
    let total: u64 = files.iter().map(|(_, e)| e.size).sum();
    let j = Arc::new(Job {
        view: Mutex::new(View {
            id: id.clone(),
            src: src.clone(),
            dest: dest.display().to_string(),
            local_path: local_path.display().to_string(),
            state: State::Running,
            bytes_done: 0,
            bytes_total: total,
            files_done: 0,
            files_total: files.len() as u64,
            error: None,
        }),
        done: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
    });
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), Arc::clone(&j));
    ps4upload_core::clog!(
        Info,
        "sources",
        "fetch {id}: {} file(s), {total} bytes, to {}",
        files.len(),
        dest.display()
    );
    let base = src.trim_end_matches('/').to_string();
    let is_dir = entry.is_dir;
    let job = Arc::clone(&j);
    tokio::spawn(async move {
        let r = copy_all(&job, &files, &base, is_dir, &local_path).await;
        let mut v = job.view.lock().unwrap_or_else(|e| e.into_inner());
        match r {
            Ok(()) => v.state = State::Done,
            Err(e) if job.cancel.load(Ordering::Relaxed) => {
                v.state = State::Cancelled;
                v.error = Some(e);
            }
            Err(e) => {
                ps4upload_core::clog!(Warn, "sources", "fetch {}: {e}", v.id);
                v.state = State::Failed;
                v.error = Some(e);
            }
        }
    });
    let v = view_of(&j);
    Json(json!({ "id": v.id, "dest": v.dest, "local_path": v.local_path })).into_response()
}

async fn copy_all(
    job: &Job,
    files: &[(String, super::Entry)],
    base: &str,
    is_dir: bool,
    local: &Path,
) -> Result<(), String> {
    for (remote, _) in files {
        let to = if is_dir {
            let rel = remote
                .strip_prefix(base)
                .unwrap_or(remote)
                .trim_start_matches('/');
            let mut p = local.to_path_buf();
            for seg in path::decode_rel(rel).split('/').filter(|s| !s.is_empty()) {
                if seg == ".." || seg == "." {
                    return Err(format!("{rel} leaves its folder"));
                }
                p.push(seg);
            }
            p
        } else {
            local.to_path_buf()
        };
        copy_one(job, remote, &to).await?;
        job.view
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .files_done += 1;
    }
    if files.is_empty() && is_dir {
        tokio::fs::create_dir_all(local)
            .await
            .map_err(|e| format!("{}: {e}", local.display()))?;
    }
    Ok(())
}

async fn copy_one(job: &Job, remote: &str, to: &Path) -> Result<(), String> {
    let (file, _) = api::open_file(remote)
        .await
        .map_err(|e| api::error_with_hint(&e))?;
    if let Some(dir) = to.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut out = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("{}: {e}", part.display()))?;
    let size = file.size();
    let mut at = 0u64;
    while at < size {
        if job.cancel.load(Ordering::Relaxed) {
            drop(out);
            let _ = tokio::fs::remove_file(&part).await;
            return Err("cancelled".into());
        }
        let b = match file.read_at(at, CHUNK.min(size - at)).await {
            Ok(b) if b.is_empty() => Err(RemoteError::Io(format!(
                "{remote} ended at {at} of {size} bytes"
            ))),
            other => other,
        };
        let b = match b {
            Ok(b) => b,
            Err(e) => {
                drop(out);
                let _ = tokio::fs::remove_file(&part).await;
                return Err(api::error_with_hint(&e));
            }
        };
        out.write_all(&b)
            .await
            .map_err(|e| format!("{}: {e}", part.display()))?;
        at += b.len() as u64;
        job.done.fetch_add(b.len() as u64, Ordering::Relaxed);
    }
    out.flush()
        .await
        .map_err(|e| format!("{}: {e}", part.display()))?;
    drop(out);
    tokio::fs::rename(&part, to)
        .await
        .map_err(|e| format!("{}: {e}", to.display()))
}

/// `GET /api/sources/fetch/{id}` → the fetch ([`View`]).
pub async fn status(UrlPath(id): UrlPath<String>) -> Response {
    match job(&id) {
        Some(j) => Json(view_of(&j)).into_response(),
        None => crate::api_err(StatusCode::NOT_FOUND, "not_found", "no such fetch"),
    }
}

/// `POST /api/sources/fetch/{id}/cancel`: stops a running fetch; a cut-off file is removed.
pub async fn cancel(UrlPath(id): UrlPath<String>) -> Response {
    match job(&id) {
        Some(j) => {
            j.cancel.store(true, Ordering::Relaxed);
            Json(json!({ "ok": true })).into_response()
        }
        None => crate::api_err(StatusCode::NOT_FOUND, "not_found", "no such fetch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::pool::testing::install_global;
    use crate::sources::store::{conn, Protocol, Secret};

    async fn body(r: Response) -> (StatusCode, serde_json::Value) {
        let code = r.status();
        let b = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        (code, serde_json::from_slice(&b).unwrap_or_default())
    }

    async fn wait(id: &str) -> serde_json::Value {
        for _ in 0..200 {
            let (_, v) = body(status(UrlPath(id.to_string())).await).await;
            if v["state"] != "running" {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("the fetch did not end");
    }

    #[tokio::test]
    async fn a_file_and_a_folder_come_over_whole() {
        let big: Vec<u8> = (0..(9u32 << 20)).map(|i| (i % 253) as u8).collect();
        let r = install_global(&[
            ("/fetch/one/game.pkg", big.as_slice()),
            ("/fetch/one/sub/b.bin", b"bee"),
        ]);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let dest = crate::sources::test_dir("fetch");
        let (code, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some(dest.display().to_string()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{v}");
        let done = wait(v["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["bytes_done"], big.len() as u64);
        assert_eq!(std::fs::read(dest.join("game.pkg")).unwrap(), big);

        let (_, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one"),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        let done = wait(v["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["files_total"], 2);
        let local = PathBuf::from(done["local_path"].as_str().unwrap());
        assert!(local.ends_with("one"));
        assert_eq!(std::fs::read(local.join("sub/b.bin")).unwrap(), b"bee");
        assert_eq!(std::fs::read(local.join("game.pkg")).unwrap(), big);

        // Already there: refused, nothing written over.
        let (code, v) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some(dest.display().to_string()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::CONFLICT, "{v}");
        // Not there, not a source, a relative folder.
        let (code, _) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/none.pkg"),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        let (code, _) = body(
            start(Json(FetchBody {
                path: "remote://gone-0000/a".into(),
                dest_dir: None,
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        let (code, _) = body(
            start(Json(FetchBody {
                path: format!("remote://{id}/fetch/one/game.pkg"),
                dest_dir: Some("relative/x".into()),
            }))
            .await,
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(&dest);
    }
}
