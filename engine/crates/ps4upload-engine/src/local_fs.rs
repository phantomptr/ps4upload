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

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api_err;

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
pub fn list(dir: &Path, hidden: bool) -> std::io::Result<(Vec<Entry>, bool)> {
    let mut out = Vec::new();
    let mut truncated = false;
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().to_string();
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

/// `GET /api/local/list?path=&hidden=`
pub async fn list_handler(Query(q): Query<ListQuery>) -> Response {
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
    let done = tokio::task::spawn_blocking(move || list(&d, hidden)).await;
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
    fn a_folder_lists_folders_first_and_hides_dot_names() {
        let dir = std::env::temp_dir().join(format!("ps4u-localfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Zeta")).unwrap();
        std::fs::write(dir.join("alpha.pkg"), b"12345").unwrap();
        std::fs::write(dir.join(".hidden"), b"x").unwrap();
        let (entries, truncated) = list(&dir, false).unwrap();
        assert!(!truncated);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.kind))
                .collect::<Vec<_>>(),
            vec![("Zeta", "dir"), ("alpha.pkg", "file")]
        );
        assert_eq!(entries[1].size, 5);
        let (all, _) = list(&dir, true).unwrap();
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
