//! Upload controls beyond cancel and retry: pause, resume, "send now" and the speed limit
//! (`transfers` module for how each behaves).

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::transfers::{ps4_key, Change, Settings};
use crate::{api_err, AppState};

/// The highest speed limit taken, in MB/s.
pub const MAX_CAP_MBPS: f64 = 100_000.0;

fn answer(c: Change, what: &str) -> Response {
    match c {
        Change::Ok => Json(json!({ "ok": true })).into_response(),
        Change::NotFound => api_err(StatusCode::NOT_FOUND, "not_found", "no such transfer"),
        Change::NotNow(state) => api_err(
            StatusCode::CONFLICT,
            "busy",
            format!(
                "this transfer is {}: it cannot {what} now",
                serde_json::to_value(state)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default()
            ),
        ),
    }
}

/// `POST /api/transfers/{id}/pause` — a waiting upload is skipped until resumed; a running one
/// stops, keeps what reached the PS4 and says `paused` a moment later. A finished one: 409
/// `busy`.
pub async fn pause(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.pause(&id), "pause")
}

/// `POST /api/transfers/{id}/resume` — a paused upload waits for its turn again and picks up
/// from what the PS4 already holds.
pub async fn resume(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.resume(&id), "resume")
}

/// `POST /api/transfers/{id}/send-now` — a waiting or paused upload runs next. The one running on
/// that PS4 pauses for it and goes on by itself once the uploads sent now have ended.
pub async fn send_now(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.send_now(&id), "go first")
}

#[derive(Deserialize)]
pub struct SettingsQuery {
    /// The PS4 whose `wake_for_uploads` is asked for.
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// The settings, as they are for the PS4 at `addr` when one is named.
fn settings_for(mut s: Settings, addr: Option<&str>) -> Response {
    if let Some(a) = addr.map(str::trim).filter(|a| !a.is_empty()) {
        s.wake_for_uploads = s.wakes(a);
    }
    Json(s).into_response()
}

/// `GET /api/transfers/settings?addr=` → `{bandwidth_cap_mbps, wake_for_uploads, wake_by_ps4?,
/// auto_resume, verify_writes, start_on_add}`: the speed limit for each upload, in MB/s (null:
/// none), and whether a PS4 in rest mode (one paired for Remote Play) is woken when an upload waits
/// for it: the PS4 at `addr`, or, without one, any PS4 with no choice of its own in `wake_by_ps4`.
/// `auto_resume`: an upload whose PS4 stopped answering goes on by itself once it is back;
/// `verify_writes`: the PS4 reads large files back to check them; `start_on_add`: what the app adds
/// starts in its turn (off: it is added paused, for Start queue).
pub async fn settings_get(State(st): State<AppState>, Query(q): Query<SettingsQuery>) -> Response {
    settings_for(st.transfers.settings(), q.addr.as_deref())
}

#[derive(Deserialize)]
pub struct SettingsBody {
    /// MB/s; null or 0 for no limit.
    #[serde(default, deserialize_with = "some_or_null")]
    bandwidth_cap_mbps: Option<Option<f64>>,
    wake_for_uploads: Option<bool>,
    auto_resume: Option<bool>,
    verify_writes: Option<bool>,
    start_on_add: Option<bool>,
    /// The PS4 `wake_for_uploads` is for; left out: every PS4 with no choice of its own.
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// A field given as `null` is `Some(None)`, one left out `None` (leave it as it is).
fn some_or_null<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// `POST /api/transfers/settings {bandwidth_cap_mbps?, wake_for_uploads?, auto_resume?,
/// verify_writes?, start_on_add?, addr?}` → the settings
/// now (those of the PS4 at `addr`, when one is named: `wake_for_uploads` is then its own). A field
/// left out stays as it is. Uploads that start or
/// resume from now on use the limit; one running now keeps its own until it is paused and
/// resumed.
pub async fn settings_set(State(st): State<AppState>, Json(b): Json<SettingsBody>) -> Response {
    let now = st.transfers.settings();
    let cap = match b.bandwidth_cap_mbps {
        None => now.bandwidth_cap_mbps,
        Some(None) | Some(Some(0.0)) => None,
        Some(Some(n)) if n.is_finite() && n > 0.0 && n <= MAX_CAP_MBPS => Some(n),
        Some(Some(_)) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "bandwidth_cap_mbps is a number of MB/s above 0, or 0 or null for no limit",
            )
        }
    };
    let mut s = Settings {
        bandwidth_cap_mbps: cap,
        auto_resume: b.auto_resume.unwrap_or(now.auto_resume),
        verify_writes: b.verify_writes.unwrap_or(now.verify_writes),
        start_on_add: b.start_on_add.unwrap_or(now.start_on_add),
        ..now
    };
    let addr = b.addr.as_deref().map(str::trim).filter(|a| !a.is_empty());
    match (b.wake_for_uploads, addr) {
        (Some(on), Some(a)) => {
            s.wake_by_ps4.insert(ps4_key(a), on);
        }
        (Some(on), None) => s.wake_for_uploads = on,
        (None, _) => {}
    }
    match st.transfers.set_settings(s.clone()) {
        Ok(()) => settings_for(s, addr),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the setting could not be saved: {e}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct FilesQuery {
    limit: Option<usize>,
}

/// The most files `GET /api/transfers/{id}/files` lists.
pub const MAX_FILES_LISTED: usize = 1000;
/// Entries looked at, at most, to list them (a folder of millions stops there).
const MAX_FILES_SEEN: usize = 200_000;

/// The files of `src` on this computer (a file: itself, by its name; a folder: its files by their
/// path in it), sorted, at most `limit`, and whether there were more. Links are not followed.
pub fn local_files(src: &std::path::Path, limit: usize) -> (Vec<(String, u64)>, bool) {
    let mut out = Vec::new();
    let Ok(meta) = std::fs::symlink_metadata(src) else {
        return (out, false);
    };
    if meta.is_file() {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push((name, meta.len()));
        return (out, false);
    }
    let mut todo = vec![(src.to_path_buf(), String::new())];
    let mut seen = 0usize;
    while let Some((dir, rel)) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_FILES_SEEN {
                break;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push((e.path(), path)),
                Ok(t) if t.is_file() => {
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push((path, size));
                }
                _ => {}
            }
        }
    }
    out.sort();
    let more = out.len() > limit || seen > MAX_FILES_SEEN;
    out.truncate(limit);
    (out, more)
}

/// `GET /api/transfers/{id}/files?limit=` → `{files: [{path, size}], more}`: what an upload of a
/// file or folder from this computer sends, sorted by path, at most `limit` (200 by default,
/// [`MAX_FILES_LISTED`] at most). An archive, a copy from another PS4 or a file on a network
/// share lists nothing. 404 for a transfer that is not there.
pub async fn files(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<FilesQuery>,
) -> Response {
    let Some(v) = st.transfers.get(&id) else {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no such transfer");
    };
    let limit = q.limit.unwrap_or(200).clamp(1, MAX_FILES_LISTED);
    let local =
        v.archive.is_none() && v.from_addr.is_none() && !crate::sources::path::is_remote(&v.src);
    let (list, more) = if local {
        let src = std::path::PathBuf::from(&v.src);
        tokio::task::spawn_blocking(move || local_files(&src, limit))
            .await
            .unwrap_or_default()
    } else {
        (Vec::new(), false)
    };
    let files: Vec<_> = list
        .into_iter()
        .map(|(path, size)| json!({ "path": path, "size": size }))
        .collect();
    Json(json!({ "files": files, "more": more })).into_response()
}

#[cfg(test)]
mod files_tests {
    use super::*;

    #[test]
    fn a_folders_files_are_listed_by_their_path_in_it() {
        let d = crate::test_tmp::temp_path(format!("ps4u-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Game/sce_sys")).unwrap();
        std::fs::write(d.join("Game/eboot.bin"), b"12345").unwrap();
        std::fs::write(d.join("Game/sce_sys/param.sfo"), b"1").unwrap();
        let (files, more) = local_files(&d.join("Game"), 10);
        assert_eq!(
            files,
            vec![
                ("eboot.bin".to_string(), 5),
                ("sce_sys/param.sfo".to_string(), 1)
            ]
        );
        assert!(!more);
        let (one, more) = local_files(&d.join("Game"), 1);
        assert_eq!(one.len(), 1);
        assert!(more);
        let (file, _) = local_files(&d.join("Game/eboot.bin"), 10);
        assert_eq!(file, vec![("eboot.bin".to_string(), 5)]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
