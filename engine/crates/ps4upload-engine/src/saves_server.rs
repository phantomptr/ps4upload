//! Save backups sent to a network server: each automatic save backup (saves_auto.rs, also when a
//! schedule runs one) is copied, after it is made on this computer, to a folder on one of the
//! user's saved servers (SMB, FTP/FTPS, SFTP or WebDAV; sources/).
//!
//! On the server a backup goes to `<folder>/<PS4>/<title id>/<date-time>-auto/`, the same files
//! as the local copy. Each file is written under a `.part` name and renamed into place, then
//! its size is read back and compared, so a half-written file never looks like a backup;
//! `backup.json` goes last. A server that can't be reached, or refuses a write, never fails the
//! local backup: the pass says so for that game, and the next pass sends the versions the server
//! does not have yet again. Versions on the server are kept as they are (nothing is
//! removed there). Not tried on a PS4 yet.

use std::path::{Path, PathBuf};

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

/// The regular files directly in `dir`, by name.
fn files_in(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let err = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).map_err(err)? {
        let e = e.map_err(err)?;
        if e.file_type().map_err(err)?.is_file() {
            out.push((e.file_name().to_string_lossy().into_owned(), e.path()));
        }
    }
    out.sort();
    Ok(out)
}

/// The first two names in one folder that differ only in capital letters: one file on many servers
/// (a Windows or macOS share), where the second would replace the first.
fn case_clash(names: &[(String, PathBuf)]) -> Option<(&str, &str)> {
    let mut seen = std::collections::HashMap::new();
    for (n, _) in names {
        if let Some(other) = seen.insert(n.to_lowercase(), n.as_str()) {
            return Some((other, n));
        }
    }
    None
}

/// Copies the local backup folder `local` to `dir` on `fs`: each user's saves
/// (`<user>/sdimg_*`, `<user>/*.bin`), then `backup.json`, so a copy that has it is whole.
/// Returns the files and bytes sent.
pub async fn send_to(fs: &dyn RemoteFs, local: &Path, dir: &str) -> Result<(u32, u64), String> {
    let mut folders = Vec::new();
    let err = |e: std::io::Error| format!("{}: {e}", local.display());
    for e in std::fs::read_dir(local).map_err(err)? {
        let e = e.map_err(err)?;
        let name = e.file_name().to_string_lossy().into_owned();
        if crate::saves::is_user_dir(&name) && e.file_type().map_err(err)?.is_dir() {
            folders.push((format!("{dir}/{name}"), e.path()));
        }
    }
    folders.sort();
    folders.push((dir.to_string(), local.to_path_buf()));
    for (_, from) in &folders {
        if let Some((a, b)) = case_clash(&files_in(from)?) {
            return Err(format!(
                "{a} and {b} differ only in capital letters, and the server may keep just one of \
                 them: nothing was copied"
            ));
        }
    }
    let (mut n, mut bytes) = (0u32, 0u64);
    for (to, from) in folders {
        sources::create_dir_all(fs, &to)
            .await
            .map_err(|e| e.to_string())?;
        for (name, path) in files_in(&from)? {
            bytes += send_file(fs, &path, &format!("{to}/{name}")).await?;
            n += 1;
        }
    }
    Ok((n, bytes))
}

/// Copies one file to `to`, checked by its size there. Returns its bytes.
async fn send_file(fs: &dyn RemoteFs, from: &Path, to: &str) -> Result<u64, String> {
    let data = tokio::fs::read(from)
        .await
        .map_err(|e| format!("{}: {e}", from.display()))?;
    let part = format!("{to}.part");
    // A `.part` left by an earlier try that broke off is in the way of some servers' writes.
    let _ = fs.remove_file(&part).await;
    fs.put_bytes(&part, &data)
        .await
        .map_err(|e| e.to_string())?;
    // Renaming never replaces: a name there is from an earlier try of this same backup.
    if fs.stat(to).await.is_ok() {
        let _ = fs.remove_file(to).await;
    }
    fs.rename(&part, to).await.map_err(|e| e.to_string())?;
    match fs.stat(to).await {
        Ok(st) if st.size == data.len() as u64 => Ok(st.size),
        Ok(st) => Err(format!(
            "{to} is {} bytes on the server, {} were sent",
            st.size,
            data.len()
        )),
        Err(e) => Err(format!("{to} is not on the server after writing: {e}")),
    }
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
    fn names_that_differ_only_in_case_are_found() {
        let l = |v: &[&str]| -> Vec<(String, PathBuf)> {
            v.iter().map(|n| (n.to_string(), PathBuf::new())).collect()
        };
        assert_eq!(
            case_clash(&l(&["sdimg_Data", "x.bin", "sdimg_data"])),
            Some(("sdimg_Data", "sdimg_data"))
        );
        assert_eq!(case_clash(&l(&["sdimg_A", "A.bin"])), None);
    }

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

    #[tokio::test(flavor = "multi_thread")]
    async fn a_backup_folder_goes_up_whole_and_checked() {
        use ps4upload_ava1::test_node::TestNode;
        // A backup as the engine makes it, of two users' saves.
        let node = TestNode::start().await;
        for user in ["10c8cf6e", "10c8cf6f"] {
            let save = format!("/user/home/{user}/savedata/CUSA00001");
            node.put(&format!("{save}/sdimg_SAVEDATA00"), vec![7u8; 4096]);
            node.put(&format!("{save}/SAVEDATA00.bin"), b"key".to_vec());
        }
        let saves = crate::saves::collect_all(&node.client, "127.0.0.1")
            .await
            .unwrap();
        let local = node.scratch().join("CUSA00001/v1-auto");
        crate::saves::backup_titles(
            &node.client,
            "127.0.0.1",
            "CUSA00001",
            &saves,
            &local,
            "20261209-000000",
        )
        .await
        .unwrap();
        let manifest = std::fs::metadata(local.join("backup.json")).unwrap().len();
        let fs = sources::MemFs::new(&[]);
        let dir = "/b/ps4/CUSA00001/v1-auto";
        // Twice: an earlier try that broke off is sent again over what it left.
        for _ in 0..2 {
            let (n, bytes) = send_to(&fs, &local, dir).await.unwrap();
            assert_eq!((n, bytes), (5, 2 * (4096 + 3) + manifest));
        }
        for user in ["10c8cf6e", "10c8cf6f"] {
            for (name, size) in [("sdimg_SAVEDATA00", 4096), ("SAVEDATA00.bin", 3)] {
                let got = fs.stat(&format!("{dir}/{user}/{name}")).await.unwrap();
                assert_eq!(got.size, size, "{user}/{name}");
            }
            // No `.part` left behind.
            let listed = fs.list(&format!("{dir}/{user}"), None).await.unwrap();
            assert_eq!(listed.entries.len(), 2);
        }
        assert!(fs.stat(&format!("{dir}/backup.json")).await.is_ok());
    }
}
