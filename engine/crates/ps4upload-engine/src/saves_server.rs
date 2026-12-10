//! Save backups sent to a network server: each automatic save backup (saves_auto.rs, also when a
//! schedule runs one) is copied, after it is made on this computer, to a folder on one of the
//! user's saved servers (SMB, FTP/FTPS, SFTP or WebDAV; sources/).
//!
//! On the server a backup goes to `<folder>/<PS4>/<title id>/<date-time>-auto/`, the same files
//! as the local copy. Each file is written under a `.part` name and renamed into place, then
//! its size is read back and compared, so a half-written file never looks like a backup. A
//! server that can't be reached, or refuses a write, never fails the local backup: the pass says
//! so for that game, and the game counts as changed until a copy reaches the server, so the next
//! pass backs it up and sends it again. Versions on the server are kept as they are (nothing is
//! removed there). Not tried on a PS4 yet.

use std::path::Path;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api_err;
use crate::sources::{self, pool, RemoteError, RemoteFs};

/// Where backups go on a server: a saved source and a folder on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTarget {
    /// The saved server's id (`GET /api/sources`).
    pub source: String,
    /// A folder on it; empty: the server's top folder.
    #[serde(default)]
    pub folder: String,
}

impl ServerTarget {
    /// The setting as given, or None when it names no server.
    pub fn checked(self) -> Option<ServerTarget> {
        let source = self.source.trim().to_string();
        if source.is_empty() {
            return None;
        }
        Some(ServerTarget {
            source,
            folder: clean_folder(&self.folder),
        })
    }
}

/// `a\b//c/` → `/a/b/c`; `..` and `.` dropped (a backup never climbs out of its folder).
pub fn clean_folder(f: &str) -> String {
    let parts: Vec<&str> = f
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("/{}", parts.join("/"))
    }
}

/// A name safe as one folder on any server (a PS4's address: `192.168.1.5`, `ps4.local`).
fn segment(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.chars().all(|c| c == '.') {
        "ps4".into()
    } else {
        out
    }
}

/// Where one backup folder goes on the server.
pub fn server_dir(target: &ServerTarget, console: &str, title_id: &str, version: &str) -> String {
    format!(
        "{}/{}/{}/{}",
        target.folder,
        segment(console),
        segment(title_id),
        segment(version)
    )
}

/// Copies every file of the local backup folder `local` to `dir` on `fs`. Returns the files and
/// bytes sent.
pub async fn send_to(fs: &dyn RemoteFs, local: &Path, dir: &str) -> Result<(u32, u64), String> {
    let mut files = Vec::new();
    let rd = std::fs::read_dir(local).map_err(|e| format!("{}: {e}", local.display()))?;
    for e in rd.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            files.push(e.path());
        }
    }
    files.sort();
    sources::create_dir_all(fs, dir)
        .await
        .map_err(|e| e.to_string())?;
    let (mut n, mut bytes) = (0u32, 0u64);
    for f in files {
        let Some(name) = f.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let data = tokio::fs::read(&f)
            .await
            .map_err(|e| format!("{}: {e}", f.display()))?;
        let to = format!("{dir}/{name}");
        let part = format!("{to}.part");
        // A `.part` left by an earlier try that broke off is in the way of some servers' writes.
        let _ = fs.remove_file(&part).await;
        fs.put_bytes(&part, &data)
            .await
            .map_err(|e| e.to_string())?;
        // Renaming never replaces: a version folder is new, so a name there is from a broken
        // earlier try of this same backup.
        if fs.stat(&to).await.is_ok() {
            let _ = fs.remove_file(&to).await;
        }
        fs.rename(&part, &to).await.map_err(|e| e.to_string())?;
        match fs.stat(&to).await {
            Ok(st) if st.size == data.len() as u64 => {}
            Ok(st) => {
                return Err(format!(
                    "{to} is {} bytes on the server, {} were sent",
                    st.size,
                    data.len()
                ))
            }
            Err(e) => return Err(format!("{to} is not on the server after writing: {e}")),
        }
        n += 1;
        bytes += data.len() as u64;
    }
    Ok((n, bytes))
}

/// Sends one backup folder to the server the settings name. The error is in plain words.
pub async fn send(
    target: &ServerTarget,
    console: &str,
    title_id: &str,
    local: &Path,
) -> Result<(u32, u64), String> {
    let version = local
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("backup")
        .to_string();
    let dir = server_dir(target, console, title_id, &version);
    let r = pool::global().map_err(|e| e.to_string())?;
    let local = local.to_path_buf();
    let result = r
        .pool
        .with_fs(&r.store, &target.source, |fs| {
            let (dir, local) = (dir.clone(), local.clone());
            async move { send_to(&*fs, &local, &dir).await.map_err(RemoteError::Io) }
        })
        .await;
    match result {
        Ok(x) => Ok(x),
        Err(e) => {
            ps4upload_core::clog!(
                Warn,
                "saves",
                "save backup to the server ({}): {e}",
                target.source
            );
            Err(e.to_string())
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TestBody {
    #[serde(default)]
    source: String,
    #[serde(default)]
    folder: String,
}

/// `POST /api/ps4/saves/auto/server-test {source, folder}` → `{ok, folder}`: whether backups can
/// be written there (the folder made, a small file written, read back and removed).
pub async fn test(Json(b): Json<TestBody>) -> Response {
    let Some(target) = (ServerTarget {
        source: b.source,
        folder: b.folder,
    })
    .checked() else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "choose a server");
    };
    let r = match pool::global() {
        Ok(r) => r,
        Err(e) => return api_err(StatusCode::SERVICE_UNAVAILABLE, "internal", e.to_string()),
    };
    let folder = target.folder.clone();
    let done = r
        .pool
        .with_fs(&r.store, &target.source, |fs| {
            let folder = folder.clone();
            async move {
                sources::create_dir_all(&*fs, &folder).await?;
                let probe = format!("{folder}/.ps4upload-write-test");
                fs.put_bytes(&probe, b"ps4upload").await?;
                let size = fs.stat(&probe).await.map(|e| e.size);
                let _ = fs.remove_file(&probe).await;
                match size {
                    Ok(9) => Ok(()),
                    Ok(n) => Err(RemoteError::Io(format!(
                        "a test file came back as {n} bytes, not 9"
                    ))),
                    Err(e) => Err(e),
                }
            }
        })
        .await;
    match done {
        Ok(()) => Json(json!({ "ok": true, "folder": target.folder })).into_response(),
        Err(RemoteError::UnknownConnection(id)) => api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("no saved server {id}"),
        ),
        Err(RemoteError::Unsupported(m)) => api_err(StatusCode::CONFLICT, "unsupported", m),
        Err(RemoteError::Auth(m)) => api_err(StatusCode::BAD_GATEWAY, "source_auth", m),
        Err(RemoteError::Unreachable(m)) => api_err(
            StatusCode::BAD_GATEWAY,
            "source_unreachable",
            format!("Can't reach {m}"),
        ),
        Err(e) => api_err(StatusCode::BAD_GATEWAY, "io", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_tidied_and_never_climb_out() {
        assert_eq!(clean_folder(""), "");
        assert_eq!(clean_folder("/"), "");
        assert_eq!(clean_folder("backups\\ps4//saves/"), "/backups/ps4/saves");
        assert_eq!(clean_folder("../../etc"), "/etc");
        let t = ServerTarget {
            source: "nas".into(),
            folder: "PS4 saves".into(),
        };
        assert_eq!(
            server_dir(&t, "192.168.1.5:9130", "CUSA00001", "20261208-093000-auto"),
            "PS4 saves/192.168.1.5_9130/CUSA00001/20261208-093000-auto"
        );
        assert!(ServerTarget::default().checked().is_none());
        assert_eq!(t.checked().unwrap().folder, "/PS4 saves");
        assert_eq!(segment(".."), "ps4");
    }

    #[tokio::test]
    async fn a_backup_folder_goes_up_whole_and_checked() {
        let local = std::env::temp_dir().join(format!(
            "ps4u-saves-server-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("sdimg_SAVEDATA00"), vec![7u8; 4096]).unwrap();
        std::fs::write(local.join("SAVEDATA00.bin"), b"key").unwrap();
        std::fs::write(local.join("backup.json"), b"{}").unwrap();
        let fs = sources::MemFs::new(&[]);
        let (n, bytes) = send_to(&fs, &local, "/b/ps4/CUSA00001/v1-auto")
            .await
            .unwrap();
        assert_eq!((n, bytes), (3, 4096 + 3 + 2));
        let got = fs
            .stat("/b/ps4/CUSA00001/v1-auto/sdimg_SAVEDATA00")
            .await
            .unwrap();
        assert_eq!(got.size, 4096);
        // No `.part` left behind.
        let listed = fs.list("/b/ps4/CUSA00001/v1-auto", None).await.unwrap();
        assert!(listed.entries.iter().all(|e| !e.name.ends_with(".part")));
        // Again (an earlier try broke off after one file): the same files, replaced.
        let (n, _) = send_to(&fs, &local, "/b/ps4/CUSA00001/v1-auto")
            .await
            .unwrap();
        assert_eq!(n, 3);
        let _ = std::fs::remove_dir_all(&local);
    }
}
