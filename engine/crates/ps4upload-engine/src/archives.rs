//! Archives extracted on the way: `POST /api/transfers/archive` queues an upload of a `.zip`,
//! `.7z`, `.rar` or tar (`.tar`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2`) on this computer whose files land unpacked in a PS4 folder, and
//! `POST /api/transfers/archive/check` says what it holds and whether it fits, changing nothing.
//!
//! The extraction happens on this computer while the files stream to the PS4
//! (`ps4upload_ava1::archive`); the helper on the PS4 only receives ordinary files. A `.rar` is
//! read by the separate `ps4upload-unrar` program: phones have none, so a `.rar` there answers
//! `archive_rar_missing`. A `.rar`'s password is never logged.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::archive::{self, Format, OpenOptions};
use ps4upload_ava1::upload::{
    archive_root, name_clash, name_clash_message, open_archive, NAME_CLASH,
};
use ps4upload_ava1::{Client, UploadError};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, missing_addr, need_addr, no_client, AppState};

#[derive(Deserialize)]
pub struct ArchiveBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The archive on this computer (absolute); for a multi-part `.rar`, its first part.
    archive: Option<String>,
    /// The PS4 folder its files land in (absolute).
    dest: Option<String>,
    /// A `.rar`'s password, when it has one. Never logged.
    password: Option<String>,
    /// Files to leave out: patterns over the archive's paths (`.DS_Store`, `*.esbak`, `.git/**`),
    /// or an allow-list (`!*.pkg`: only what matches).
    #[serde(default)]
    excludes: Vec<String>,
    /// An earlier transfer's `job_id` (32 hex digits): this one resumes it.
    job_id: Option<String>,
    /// Added paused: it waits until it is resumed (Start queue).
    #[serde(default)]
    paused: bool,
}

/// What `POST /api/transfers/archive/check` answers.
#[derive(Serialize)]
pub struct ArchiveCheck {
    /// `zip`, `7z`, `rar` or `tar`.
    pub format: &'static str,
    /// Files it sends.
    pub files: u64,
    /// Files it leaves out: matched by `excludes`, and links or devices in a tar.
    pub left_out: u64,
    /// Their size once extracted, in bytes.
    pub bytes: u64,
    /// Free space in `dest` on the PS4, in bytes; `null` when the PS4 could not say.
    pub free_bytes: Option<u64>,
    /// Whether it fits in that space; `null` when the free space is not known.
    pub fits: Option<bool>,
}

/// An archive failure as an answer: an archive's own reasons are 400 (501 when this copy of the
/// app has no `.rar` support), a read error of this computer's file is `source`.
fn refusal(e: UploadError) -> Response {
    let code = match e.reason {
        archive::RAR_MISSING => StatusCode::NOT_IMPLEMENTED,
        _ => StatusCode::BAD_REQUEST,
    };
    api_err(code, e.reason, e.message)
}

struct Checked {
    client: std::sync::Arc<Client>,
    addr: String,
    archive: PathBuf,
    format: Format,
    dest: String,
    opts: OpenOptions,
    check: ArchiveCheck,
}

/// Free space in `dest`, or in its nearest folder that exists (an archive may make `dest`).
async fn free_in(client: &Client, addr: &str, dest: &str) -> Option<u64> {
    let mut at = dest.trim_end_matches('/').to_string();
    for _ in 0..16 {
        let path = if at.is_empty() { "/" } else { at.as_str() };
        match client.fs_freespace(addr, path).await {
            Ok(f) => return Some(f.usable),
            Err(e) => {
                let f = ps4upload_ava1::classify(&e);
                // Only a folder that is not there is worth a look one level up.
                if f.reason != ps4upload_ava1::client::REFUSED || path == "/" {
                    return None;
                }
            }
        }
        at = match at.rfind('/') {
            Some(i) => at[..i].to_string(),
            None => return None,
        };
    }
    None
}

/// Sets its flag when dropped: a listing started for a request ends with the request.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The checks both routes run: the request's fields, then the archive's listing and the free
/// space on the PS4.
async fn check(st: &AppState, b: ArchiveBody) -> Result<Checked, Box<Response>> {
    let Some(addr) = need_addr(b.addr) else {
        return Err(Box::new(missing_addr()));
    };
    let Some(client) = st.client.clone() else {
        return Err(Box::new(no_client()));
    };
    let Some(dest) = b
        .dest
        .map(|d| d.trim().to_string())
        .filter(|d| d.starts_with('/') && !d.contains('\0'))
    else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "dest must be an absolute PS4 folder",
        )));
    };
    let Some(path) = b.archive.map(PathBuf::from).filter(|p| p.is_absolute()) else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "archive must be an absolute path on this computer",
        )));
    };
    if !path.is_file() {
        return Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{} does not exist", path.display()),
        )));
    }
    let Some(format) = Format::of(&path) else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            archive::UNSUPPORTED,
            format!("{} is not a .zip, .7z, .rar or tar", path.display()),
        )));
    };
    let opts = OpenOptions {
        password: b.password.filter(|p| !p.is_empty()),
        excludes: b
            .excludes
            .into_iter()
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty())
            .collect(),
        cancel: None,
    };
    // The listing stops when this request is dropped (the app closed the dialog, an assistant
    // gave up): a compressed tar is decoded whole to be listed, and went on to its end for nobody.
    let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
    let listing = OpenOptions {
        cancel: Some(Arc::clone(&stop.0)),
        ..opts.clone()
    };
    let opened = open_archive(&path, Some(format), listing)
        .await
        .map_err(|e| Box::new(refusal(e)))?;
    drop(stop);
    // Before anything is written, as the upload itself checks ([`name_clash`]).
    if let Some((a, b)) = name_clash(&opened.manifest, &archive_root(&dest)) {
        return Err(Box::new(api_err(
            StatusCode::CONFLICT,
            NAME_CLASH,
            name_clash_message(&a, &b),
        )));
    }
    let (files, bytes) = (u64::from(opened.manifest.files()), opened.manifest.bytes());
    let free_bytes = free_in(&client, &addr, &archive_root(&dest)).await;
    Ok(Checked {
        client,
        addr,
        archive: path,
        format,
        dest,
        opts,
        check: ArchiveCheck {
            left_out: opened.left_out,
            format: format.as_str(),
            files,
            bytes,
            free_bytes,
            fits: free_bytes.map(|free| bytes <= free),
        },
    })
}

/// `POST /api/transfers/archive/check {addr, archive, dest, password?, excludes?}`: what the archive holds
/// (files, size once extracted) and whether it fits in `dest` on the PS4. Reads the archive's
/// headers only; changes nothing.
pub async fn check_route(State(st): State<AppState>, Json(b): Json<ArchiveBody>) -> Response {
    match check(&st, b).await {
        Ok(c) => Json(c.check).into_response(),
        Err(r) => *r,
    }
}

/// `POST /api/transfers/archive {addr, archive, dest, password?, excludes?, job_id?, paused?}`: queues an upload that
/// extracts `archive` on this computer on the way, so its files land unpacked in the PS4 folder
/// `dest` (keeping the archive's own folders, replacing files with the same names). Refused
/// with 507 `no_room` when it does not fit. Answers `{id}`: follow it in `GET /api/transfers`.
pub async fn add_route(State(st): State<AppState>, Json(b): Json<ArchiveBody>) -> Response {
    let held = b.paused;
    let job_id = match b.job_id.as_deref().filter(|j| !j.trim().is_empty()) {
        None => None,
        Some(j) => match crate::transfers::parse_job_id(j) {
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
    let c = match check(&st, b).await {
        Ok(c) => c,
        Err(r) => return *r,
    };
    if let (Some(false), Some(free)) = (c.check.fits, c.check.free_bytes) {
        return api_err(
            StatusCode::INSUFFICIENT_STORAGE,
            "no_room",
            format!(
                "not enough free space on the PS4: the files need {} bytes, {free} bytes are free",
                c.check.bytes
            ),
        );
    }
    // A copy fetched from a network source goes once its upload is over (sources/fetch.rs).
    let staged = crate::sources::fetch::staged_copy(&c.archive);
    match st.transfers.add_archive(
        c.client, c.addr, c.archive, c.format, c.opts, c.dest, job_id, held,
    ) {
        Ok(id) => {
            if let Some(dir) = staged {
                crate::sources::fetch::release_after_transfer(st.clone(), id.clone(), dir);
            }
            Json(json!({ "id": id })).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}
