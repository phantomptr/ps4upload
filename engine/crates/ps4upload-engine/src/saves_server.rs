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
//!
//! A backup there comes back to this computer with `POST /api/ps4/saves/server/fetch` (the list:
//! `GET /api/ps4/saves/server`), and is then a backup folder like any other, which the usual
//! restore puts back: a new computer, or one whose backup folder is gone, gets its saves back.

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
    let part = format!("{to}.part");
    // A `.part` left by an earlier try that broke off is in the way of some servers' writes.
    let _ = fs.remove_file(&part).await;
    // A piece at a time from the disk: a save image can be a gigabyte.
    let sent = fs.put_file(&part, from).await.map_err(|e| e.to_string())?;
    // Renaming never replaces: a name there is from an earlier try of this same backup.
    if fs.stat(to).await.is_ok() {
        let _ = fs.remove_file(to).await;
    }
    fs.rename(&part, to).await.map_err(|e| e.to_string())?;
    match fs.stat(to).await {
        Ok(st) if st.size == sent => Ok(st.size),
        Ok(st) => Err(format!(
            "{to} is {} bytes on the server, {sent} were sent",
            st.size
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
        Err(e) => test_failed(&e),
    }
}

/// The server's own failure: `io` is the PS4's, and said so.
fn test_failed(e: &RemoteError) -> Response {
    let (code, reason) = sources::api::status_of(e);
    let said = sources::api::error_with_hint(e);
    // Spelled out, so that the API's description lists them.
    match code {
        StatusCode::NOT_FOUND => api_err(StatusCode::NOT_FOUND, reason, said),
        StatusCode::BAD_REQUEST => api_err(StatusCode::BAD_REQUEST, reason, said),
        StatusCode::CONFLICT => api_err(StatusCode::CONFLICT, reason, said),
        _ => api_err(StatusCode::BAD_GATEWAY, reason, said),
    }
}

/// A backup on the server.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ServerVersion {
    /// Its PS4's folder (the PS4's address when it was made).
    pub console: String,
    pub title_id: String,
    /// Its own folder, `20261208-093000-auto`.
    pub version: String,
    /// `20261208-093000` (UTC).
    pub created: String,
    /// Which PS4 that was, whatever its address, when the backup says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_id: Option<String>,
}

/// Folders looked into for PS4s at most: the backup folder can be a server's top folder.
const MAX_PS4S: usize = 64;

/// Every entry of one folder.
async fn all_in(fs: &dyn RemoteFs, dir: &str) -> Result<Vec<sources::Entry>, RemoteError> {
    let dir = if dir.is_empty() { "/" } else { dir };
    let (mut out, mut cursor) = (Vec::new(), None);
    loop {
        let page = fs.list(dir, cursor.clone()).await?;
        out.extend(page.entries);
        match page.next_cursor {
            Some(next) if cursor.as_ref() != Some(&next) => cursor = Some(next),
            _ => return Ok(out),
        }
    }
}

/// The whole backups of one game under `folder`, newest first. One that has no `backup.json`
/// (sent last) is not whole.
pub async fn list_on(
    fs: &dyn RemoteFs,
    folder: &str,
    title_id: &str,
) -> Result<Vec<ServerVersion>, RemoteError> {
    let mut out = Vec::new();
    let ps4s = all_in(fs, folder).await?.into_iter();
    for ps4 in ps4s.filter(|e| e.is_dir).take(MAX_PS4S) {
        // A folder with no such game in it, or none of ours at all.
        let game = format!("{folder}/{}/{title_id}", ps4.name);
        let Ok(versions) = all_in(fs, &game).await else {
            continue;
        };
        for v in versions {
            if !v.is_dir || segment(&v.name) != v.name {
                continue;
            }
            let Some(created) = v.name.get(..15).filter(|c| c.as_bytes()[8] == b'-') else {
                continue;
            };
            let whole = format!("{game}/{}/backup.json", v.name);
            if fs.stat(&whole).await.is_ok() {
                let says = read_all(fs, &whole, 4 << 20).await.ok();
                let says = says.and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
                out.push(ServerVersion {
                    console_id: says.and_then(|m| m["console_id"].as_str().map(str::to_string)),
                    console: ps4.name.clone(),
                    title_id: title_id.to_string(),
                    created: created.to_string(),
                    version: v.name,
                });
            }
        }
    }
    out.sort_by(|a, b| b.version.cmp(&a.version).then(a.console.cmp(&b.console)));
    Ok(out)
}

/// Copies the backup folder `dir` on `fs` into `local` (there already, and empty): only what a
/// backup holds, each file whole, `backup.json` last. Returns the files and bytes.
pub async fn fetch_from(
    fs: &dyn RemoteFs,
    dir: &str,
    title_id: &str,
    local: &Path,
) -> Result<(u32, u64), RemoteError> {
    let wrong = |m: &str| RemoteError::Io(m.to_string());
    let here = |e: std::io::Error| RemoteError::Io(format!("{}: {e}", local.display()));
    let manifest = format!("{dir}/backup.json");
    if fs.stat(&manifest).await?.size > 4 << 20 {
        return Err(wrong("backup.json is too large to be one"));
    }
    let described = read_all(fs, &manifest, 4 << 20).await?;
    let says = serde_json::from_slice::<serde_json::Value>(&described).ok();
    if says.as_ref().and_then(|m| m["title_id"].as_str()) != Some(title_id) {
        return Err(wrong("this folder is not a backup of that game"));
    }
    let (mut n, mut bytes) = (0u32, 0u64);
    for user in all_in(fs, dir).await? {
        if !user.is_dir || !crate::saves::is_user_dir(&user.name) {
            continue;
        }
        let to = local.join(&user.name);
        std::fs::create_dir(&to).map_err(here)?;
        for f in all_in(fs, &format!("{dir}/{}", user.name)).await? {
            let save = f.name.strip_prefix("sdimg_");
            let save = save.or_else(|| f.name.strip_suffix(".bin"));
            if f.is_dir || !save.is_some_and(crate::saves::save_name_ok) {
                continue;
            }
            let from = format!("{dir}/{}/{}", user.name, f.name);
            bytes += fetch_file(fs, &from, &to.join(&f.name)).await?;
            n += 1;
        }
    }
    if n == 0 {
        return Err(wrong("there are no saves in this backup"));
    }
    crate::settings_store::write_atomic(&local.join("backup.json"), &described).map_err(here)?;
    Ok((n, bytes))
}

async fn read_all(fs: &dyn RemoteFs, from: &str, most: u64) -> Result<Vec<u8>, RemoteError> {
    let file = fs.open(from).await?;
    let size = file.size().min(most);
    let mut out = Vec::new();
    while (out.len() as u64) < size {
        let at = out.len() as u64;
        let b = file.read_at(at, size - at).await?;
        if b.is_empty() {
            return Err(RemoteError::Io(format!(
                "{from} ended at {at} of {size} bytes"
            )));
        }
        out.extend(b);
    }
    Ok(out)
}

/// Copies one file here. Returns its bytes.
async fn fetch_file(fs: &dyn RemoteFs, from: &str, to: &Path) -> Result<u64, RemoteError> {
    use tokio::io::AsyncWriteExt;
    let here = |e: std::io::Error| RemoteError::Io(format!("{}: {e}", to.display()));
    let file = fs.open(from).await?;
    let mut out = tokio::fs::File::create_new(to).await.map_err(here)?;
    let (size, mut at) = (file.size(), 0u64);
    while at < size {
        let b = file.read_at(at, (4 << 20).min(size - at)).await?;
        if b.is_empty() {
            return Err(RemoteError::Io(format!(
                "{from} ended at {at} of {size} bytes"
            )));
        }
        out.write_all(&b).await.map_err(here)?;
        at += b.len() as u64;
    }
    crate::saves::finish(&mut out).await.map_err(here)?;
    Ok(size)
}

fn chosen(st: &crate::AppState) -> Option<ServerTarget> {
    st.saves_auto.settings().server
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    title_id: Option<String>,
}

/// `GET /api/ps4/saves/server?title_id=` → `{configured, backups:[{console, title_id, version,
/// created, console_id?, console_now?, console_name?}]}`: one game's save backups on the server automatic backups also go to, newest
/// first. `configured` is false when no server is chosen.
pub async fn list(
    axum::extract::State(st): axum::extract::State<crate::AppState>,
    axum::extract::Query(q): axum::extract::Query<ListQuery>,
) -> Response {
    let Some(tid) = q.title_id.filter(|t| crate::games::title_id_ok(t)) else {
        return bad_title();
    };
    let Some(target) = chosen(&st) else {
        return Json(json!({ "configured": false, "backups": [] })).into_response();
    };
    let r = match pool::global() {
        Ok(r) => r,
        Err(e) => return sources::api::remote_err(&e),
    };
    let found = r
        .pool
        .with_fs(&r.store, &target.source, |fs| {
            let (folder, tid) = (target.folder.clone(), tid.clone());
            async move { list_on(&*fs, &folder, &tid).await }
        })
        .await;
    match found {
        Ok(list) => {
            let list: Vec<serde_json::Value> = list
                .iter()
                .map(|v| crate::saves_auto::with_whose(&st, v, &v.console, v.console_id.as_deref()))
                .collect();
            Json(json!({ "configured": true, "backups": list })).into_response()
        }
        Err(e) => sources::api::remote_err(&e),
    }
}

fn bad_title() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "title_id is like CUSA12345",
    )
}

#[derive(Debug, Deserialize)]
pub struct FetchBody {
    title_id: Option<String>,
    /// The PS4's folder and the backup's own, as the list gives them.
    console: Option<String>,
    version: Option<String>,
}

/// `POST /api/ps4/saves/server/fetch {title_id, console, version}` → `{ok, folder, files, bytes}`:
/// copies one backup from the server into the backup folder here, for `saves/restore`.
pub async fn fetch(
    axum::extract::State(st): axum::extract::State<crate::AppState>,
    Json(b): Json<FetchBody>,
) -> Response {
    let Some(tid) = b.title_id.filter(|t| crate::games::title_id_ok(t)) else {
        return bad_title();
    };
    // One folder name each, as `server_dir` makes them.
    let name = |s: Option<String>| s.filter(|s| !s.is_empty() && segment(s) == *s);
    let (Some(console), Some(version)) = (name(b.console), name(b.version)) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "console and version are folder names from the list",
        );
    };
    let Some(target) = chosen(&st) else {
        return api_err(
            StatusCode::CONFLICT,
            "not_found",
            "no server is chosen for save backups",
        );
    };
    let r = match pool::global() {
        Ok(r) => r,
        Err(e) => return sources::api::remote_err(&e),
    };
    let title_dir = st.saves_auto.dir(st.data_dir.as_deref()).join(&tid);
    let folder = match crate::saves::claim_folder(&title_dir, &format!("{version}-from-server")) {
        Ok(f) => f,
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{}: {e}", title_dir.display()),
            )
        }
    };
    let dir = server_dir(&target, &console, &tid, &version);
    let got = match r.pool.fs(&r.store, &target.source).await {
        Ok(fs) => fetch_from(&*fs, &dir, &tid, &folder).await,
        Err(e) => Err(e),
    };
    match got {
        Ok((files, bytes)) => {
            ps4upload_core::clog!(Info, "saves", "{dir} on the server: {files} files fetched");
            Json(json!({
                "ok": true,
                "folder": folder.display().to_string(),
                "files": files,
                "bytes": bytes,
            }))
            .into_response()
        }
        Err(e) => {
            // Never a half-fetched folder that looks like a backup. A session that broke is not
            // kept for the next try.
            let _ = std::fs::remove_dir_all(&folder);
            if pool::is_transient(&e) {
                r.pool.invalidate(&target.source);
            }
            sources::api::remote_err(&e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_server_test_is_the_servers_and_not_the_ps4s() {
        for (e, reason) in [
            (RemoteError::Io("HTTP 507".into()), "source_error"),
            (RemoteError::Unsupported("NFS".into()), "source_refused"),
            (RemoteError::Unreachable("nas".into()), "source_unreachable"),
            (RemoteError::UnknownConnection("x".into()), "not_found"),
        ] {
            let body = axum::body::to_bytes(test_failed(&e).into_body(), 1 << 16)
                .await
                .unwrap();
            let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(v["reason"], reason, "{e}");
        }
    }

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

    #[tokio::test(flavor = "multi_thread")]
    async fn a_backup_on_the_server_is_listed_and_comes_back_whole() {
        let v = "20261209-000000-auto";
        let at = |rest: &str| format!("/b/192.168.1.5/CUSA00001/{rest}");
        let image = vec![7u8; 5 << 20];
        let fs = sources::MemFs::new(&[
            (&at(&format!("{v}/10c8cf6e/sdimg_SAVE")), image.as_slice()),
            (&at(&format!("{v}/10c8cf6e/SAVE.bin")), b"key"),
            (&at(&format!("{v}/10c8cf6e/notes.txt")), b"not a save"),
            (&at(&format!("{v}/other/x")), b"nor this"),
            (
                &at(&format!("{v}/backup.json")),
                br#"{"title_id":"CUSA00001","console":"192.168.1.5"}"#,
            ),
            // Newer, but its copy broke off: no backup.json.
            (&at("20261210-000000-auto/10c8cf6e/sdimg_SAVE"), b"x"),
            ("/b/photos/holiday.jpg", b"x"),
            (
                "/b/192.168.1.5/CUSA00002/20261209-000000-auto/backup.json",
                b"{}",
            ),
        ]);
        let list = list_on(&fs, "/b", "CUSA00001").await.unwrap();
        let names: Vec<_> = list.iter().map(|b| (&*b.console, &*b.version)).collect();
        assert_eq!(names, [("192.168.1.5", v)]);
        assert_eq!(list[0].created, "20261209-000000");

        let base = crate::sources::test_dir("from-server");
        let to = crate::saves::claim_folder(&base.join("CUSA00001"), "got").unwrap();
        let got = fetch_from(&fs, &at(v), "CUSA00001", &to).await.unwrap();
        assert_eq!(got, (2, image.len() as u64 + 3));
        let user = to.join("10c8cf6e");
        assert_eq!(std::fs::read(user.join("sdimg_SAVE")).unwrap(), image);
        assert!(!user.join("notes.txt").exists() && !to.join("other").exists());
        // The restore takes it for what it is.
        assert_eq!(
            crate::saves::backup_title(&to).as_deref(),
            Some("CUSA00001")
        );
        assert_eq!(crate::saves::restorable_files(&user).len(), 2);

        // Another game's backup is refused, and leaves no `backup.json` here.
        let to = crate::saves::claim_folder(&base.join("CUSA00001"), "got").unwrap();
        assert!(fetch_from(&fs, &at(v), "CUSA00009", &to).await.is_err());
        assert!(!to.join("backup.json").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
