//! Folders on the computer the engine runs on, for Files' "This computer" pane (as the sibling
//! engine's `/api/local/list-dir` and `/api/local/storage-roots`).
//!
//! - `GET /api/local/roots` → `{"roots":[{"path","name","kind":"home"|"folder"|"drive"}]}`: the
//!   home folder, Downloads and Desktop when they exist, and mounted drives (macOS `/Volumes/*`,
//!   Linux `/media/<user>/*`, `/run/media/<user>/*` and `/mnt/*`, Windows drive letters).
//! - `GET /api/local/list?path=<absolute folder>&hidden=1` → `{"path","parent","entries":[{"name",
//!   "kind":"dir"|"file"|"link","size","mtime"}],"truncated"}`: one folder, folders first then by
//!   name. Names that start with "." are left out unless `hidden=1`.
//!
//! Only names, sizes and times are read: never a file's contents. The engine answers only this
//! computer unless its owner opened it to others (PS4UPLOAD_ALLOW_IP), as for every route.

use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

/// The most entries one listing returns (`truncated` says when there were more).
pub const LIST_MAX: usize = 5000;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Root {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    /// Unix seconds (0 when unknown).
    pub mtime: u64,
}

fn push_dir(out: &mut Vec<Root>, path: PathBuf, name: String, kind: &'static str) {
    if path.is_dir() && !out.iter().any(|r| Path::new(&r.path) == path) {
        out.push(Root {
            path: path.display().to_string(),
            name,
            kind,
        });
    }
}

/// A folder's visible subfolders (hidden system mounts such as `.timemachine` left out).
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

fn base_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// The places Files offers first on this computer.
pub fn roots() -> Vec<Root> {
    let mut out = Vec::new();
    if let Some(home) = dirs::home_dir() {
        push_dir(&mut out, home.clone(), base_name(&home), "home");
    }
    for d in [dirs::download_dir(), dirs::desktop_dir()]
        .into_iter()
        .flatten()
    {
        let name = base_name(&d);
        push_dir(&mut out, d, name, "folder");
    }
    if cfg!(target_os = "macos") {
        for p in subdirs(Path::new("/Volumes")) {
            let name = base_name(&p);
            push_dir(&mut out, p, name, "drive");
        }
    } else if cfg!(target_os = "windows") {
        for letter in b'A'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", letter as char));
            push_dir(&mut out, p, format!("{}:", letter as char), "drive");
        }
    } else {
        let user = std::env::var("USER").unwrap_or_default();
        let mut places = vec![PathBuf::from("/mnt")];
        if !user.is_empty() {
            places.push(Path::new("/media").join(&user));
            places.push(Path::new("/run/media").join(&user));
        }
        for place in places {
            for p in subdirs(&place) {
                let name = base_name(&p);
                push_dir(&mut out, p, name, "drive");
            }
        }
    }
    out
}

/// One folder's entries: folders first, then by name (case ignored). Hidden names only when
/// asked. `(entries, truncated)`.
/// `own` is the engine's data folder, left out when it is a dot folder in `dir` (Docker's
/// `/data/.ps4upload`, beside the files to upload): settings and keys, nothing to send. One set to
/// a plain folder holds the user's own files too and stays listed.
pub fn list(dir: &Path, hidden: bool, own: Option<&Path>) -> std::io::Result<(Vec<Entry>, bool)> {
    let own = own.and_then(|p| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        // By its real path, so a link or a `..` in either spelling still matches.
        (name.starts_with('.')).then_some((name, p.canonicalize().ok()?))
    });
    let mut out = Vec::new();
    let mut truncated = false;
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().to_string();
        if own.as_ref().is_some_and(|(n, real)| {
            *n == name && e.path().canonicalize().is_ok_and(|p| p == *real)
        }) {
            continue;
        }
        if !hidden && name.starts_with('.') {
            continue;
        }
        if out.len() >= LIST_MAX {
            truncated = true;
            break;
        }
        let Ok(ft) = e.file_type() else { continue };
        // A link is followed for its size and kind; one that leads nowhere stays a link.
        let meta = std::fs::metadata(e.path()).ok();
        let kind = match &meta {
            Some(m) if m.is_dir() => "dir",
            Some(_) if !ft.is_symlink() => "file",
            Some(m) if m.is_file() => "file",
            _ => "link",
        };
        let size = meta.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len());
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push(Entry {
            name,
            kind,
            size,
            mtime,
        });
    }
    out.sort_by(|a, b| {
        (a.kind != "dir")
            .cmp(&(b.kind != "dir"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok((out, truncated))
}

/// `GET /api/local/roots`
pub async fn roots_handler() -> Response {
    match tokio::task::spawn_blocking(roots).await {
        Ok(r) => Json(json!({ "roots": r })).into_response(),
        Err(_) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the drives could not be read",
        ),
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    path: Option<String>,
    hidden: Option<String>,
}

/// A shared folder on another computer, as Windows writes one (`\\nas\games`): looking at it
/// signs in there with this computer's account.
fn is_shared_folder(path: &str) -> bool {
    let mut c = path.trim_start().chars();
    let mut sep = || c.next().is_some_and(|c| matches!(c, '\\' | '/'));
    cfg!(any(windows, test)) && sep() && sep()
}

/// `path` is one of `folders`, or in one.
fn in_one_of(folders: &[String], path: &str) -> bool {
    let plain = |p: &str| p.trim().replace('\\', "/").to_lowercase();
    let path = plain(path);
    !path.split('/').any(|s| s == "..")
        && folders.iter().any(|f| {
            let f = plain(f);
            let f = f.trim_end_matches('/');
            !f.is_empty()
                && path
                    .strip_prefix(f)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Why a request that names a [shared folder](is_shared_folder) is refused: only a browser that
/// does not say which page asks, for a folder the user never saved. A page on any website can
/// make a browser ask for a path of its choosing.
pub(crate) fn shared_folder_refusal(
    st: &AppState,
    headers: &HeaderMap,
    path: &str,
) -> Option<Response> {
    if !is_shared_folder(path) {
        return None;
    }
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    // `Origin` is checked by the guard: here it is the app's or the engine's own page.
    let known = text("origin").is_some()
        || text("sec-fetch-site").is_some_and(|s| matches!(s, "same-origin" | "none"));
    let browser = text(header::USER_AGENT.as_str()).is_some_and(|u| u.contains("Mozilla/"))
        || text("sec-fetch-site").is_some();
    if known || !browser {
        return None;
    }
    let mut saved = crate::collection::load_settings(st.data_dir.as_deref()).folders;
    saved.extend(st.minion.settings().library);
    if in_one_of(&saved, path) {
        return None;
    }
    Some(api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "this is a shared folder on another computer: add it to the Collection's folders first",
    ))
}

/// `GET /api/local/list?path=&hidden=`
pub async fn list_handler(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    let Some(path) = q
        .path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is a folder on this computer",
        );
    };
    if let Some(r) = shared_folder_refusal(&st, &headers, &path) {
        return r;
    }
    let dir = PathBuf::from(&path);
    if !dir.is_absolute() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path must be absolute",
        );
    }
    let hidden = matches!(q.hidden.as_deref(), Some("1" | "true"));
    let d = dir.clone();
    let own = st.data_dir.clone();
    let done = tokio::task::spawn_blocking(move || list(&d, hidden, own.as_deref())).await;
    match done {
        Ok(Ok((entries, truncated))) => Json(json!({
            "path": dir.display().to_string(),
            "parent": dir.parent().map(|p| p.display().to_string()),
            "entries": entries,
            "truncated": truncated,
        }))
        .into_response(),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no such folder on this computer",
        ),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "this computer does not let the app read that folder",
        ),
        Ok(Err(e)) => api_err(StatusCode::BAD_REQUEST, "bad_request", e.to_string()),
        Err(_) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the folder could not be read",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_own_settings_folder_is_left_out_and_nothing_else() {
        let base = std::env::temp_dir().join(format!("ps4u-own-{}", std::process::id()));
        let root = base.join("root");
        for d in [
            "root/.ps4upload",
            "root/.other",
            "root/games",
            "else/.ps4upload",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let names = |own: &Path| -> Vec<String> {
            let (l, _) = list(&root, true, Some(own)).unwrap();
            l.into_iter().map(|e| e.name).collect()
        };
        let all = [".other", ".ps4upload", "games"];
        assert_eq!(names(&root.join(".ps4upload")), [".other", "games"]);
        assert_eq!(
            names(&root.join("games/../.ps4upload")),
            [".other", "games"]
        );
        // The same name elsewhere, or a plain folder: listed.
        assert_eq!(names(&base.join("else/.ps4upload")), all);
        assert_eq!(names(&root.join("games")), all);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_shared_folder_is_for_the_app_a_script_or_one_the_user_saved() {
        let mut st = crate::tests::state(None);
        let m = crate::minion::Minion::load(None);
        m.set(crate::minion::MinionSettings {
            library: vec!["\\\\NAS\\games\\".into()],
            ..Default::default()
        })
        .unwrap();
        st.minion = std::sync::Arc::new(m);
        let refused = |path: &str, pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            for (k, v) in pairs {
                h.insert(*k, axum::http::HeaderValue::from_static(v));
            }
            shared_folder_refusal(&st, &h, path).is_some()
        };
        let page = [
            ("user-agent", "Mozilla/5.0"),
            ("sec-fetch-site", "cross-site"),
        ];
        for path in [
            "\\\\evil.example\\s",
            "//evil.example/s",
            "\\\\nas\\other",
            "\\\\nas\\games2",
            "\\\\nas\\games\\..\\other",
        ] {
            assert!(refused(path, &page), "{path}");
            assert!(refused(path, &[("user-agent", "Mozilla/5.0")]), "{path}");
            // The app's window, the web UI and a script may.
            assert!(!refused(path, &[("origin", "tauri://localhost"), page[0]]));
            assert!(!refused(
                path,
                &[("sec-fetch-site", "same-origin"), page[0]]
            ));
            assert!(!refused(path, &[]));
        }
        // A folder the user saved, and folders that are this computer's own.
        for path in [
            "\\\\nas\\games",
            "//nas/Games/ps4/a.pkg",
            "C:\\games",
            "/games",
        ] {
            assert!(!refused(path, &page), "{path}");
        }
    }

    #[test]
    fn a_folder_lists_folders_first_and_hides_dot_names() {
        let dir = std::env::temp_dir().join(format!("ps4u-localfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Zeta")).unwrap();
        std::fs::write(dir.join("alpha.pkg"), b"12345").unwrap();
        std::fs::write(dir.join(".hidden"), b"x").unwrap();
        let (entries, truncated) = list(&dir, false, None).unwrap();
        assert!(!truncated);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.kind))
                .collect::<Vec<_>>(),
            vec![("Zeta", "dir"), ("alpha.pkg", "file")]
        );
        assert_eq!(entries[1].size, 5);
        let (all, _) = list(&dir, true, None).unwrap();
        assert_eq!(all.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_roots_start_with_home() {
        let r = roots();
        if dirs::home_dir().is_some() {
            assert_eq!(r[0].kind, "home");
        }
    }
}
