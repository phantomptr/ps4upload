//! Renaming one copy of the Collection where it is: `GET`/`POST /api/collection/rename`.
//!
//! A package file keeps its extension; a game folder on this computer gets a new folder name.
//! Only the name changes, in the same folder, on this computer or on a saved server (one whose
//! owner turned on "Allow renaming"). Nothing is ever replaced: a name already in the folder is
//! refused, ignoring letter case and Unicode normalization, as many drives and shares do. The
//! checks removing a copy runs apply too: the copy must be one the Collection finds now, inside a
//! watched folder, and not in use.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};

use super::group::Origin;
use super::{removable_file, removable_folder, server_copy, walk};
use crate::sources::{path as remote_path, pool, RemoteError};
use crate::{api_err, AppState};

/// Most characters in a new name, before the extension.
pub const MAX_CHARS: usize = 120;
/// Longest file name common file systems take, in UTF-8 bytes.
const MAX_BYTES: usize = 255;

#[derive(Debug, Deserialize)]
pub struct RenameQuery {
    pub path: String,
}

/// A copy's name now, as `GET /api/collection/rename` gives it.
#[derive(Debug, Serialize)]
pub struct RenameInfo {
    pub path: String,
    /// Its file's (or folder's) name now.
    pub name: String,
    /// The name without its extension.
    pub stem: String,
    /// Kept on a rename: `.pkg`; empty for a game folder.
    pub extension: String,
    pub folder: bool,
    /// Its file names (one: a PS4 package is one file).
    pub files: Vec<String>,
    /// The name Organize gives it (`Title [CUSA00000] [v01.00] [Game]`, a folder
    /// `CUSA00000 - Title`), when the copy says what it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
    /// The saved server it is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub max_chars: usize,
}

#[derive(Debug, Deserialize)]
pub struct RenameReq {
    pub path: String,
    /// The new name, without the extension.
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Renamed {
    /// Its path now.
    pub path: String,
    pub name: String,
    pub files: Vec<String>,
    /// False when it already had this name.
    pub changed: bool,
}

/// Why a rename is refused: status, code (the app words it) and the reason in English.
type Refused = (StatusCode, &'static str, String);

fn refused(r: Refused) -> Response {
    api_err(r.0, r.1, r.2)
}

/// A copy to rename, as the Collection finds it now.
struct Target {
    path: String,
    name: String,
    extension: String,
    folder: bool,
    pkg: crate::library::Package,
    /// The saved server it is on: its id and name.
    server: Option<(String, String)>,
}

impl Target {
    fn stem(&self) -> String {
        self.name
            .get(..self.name.len() - self.extension.len())
            .unwrap_or(&self.name)
            .to_string()
    }

    /// The name Organize gives it, without the extension, cut to [`MAX_CHARS`].
    fn canonical(&self) -> Option<String> {
        if self.pkg.title_id.trim().is_empty() {
            return None;
        }
        let full = if self.folder {
            crate::pkg_rename::game_folder(&self.pkg)
        } else {
            let f = crate::pkg_rename::file_name(crate::pkg_rename::DEFAULT_PATTERN, &self.pkg);
            f.strip_suffix(".pkg").unwrap_or(&f).to_string()
        };
        let cut: String = full.chars().take(MAX_CHARS).collect();
        let name = cut.trim_end_matches([' ', '.', '-', '_']).to_string();
        Some(name).filter(|n| bad_name(n).is_none())
    }
}

/// The last segment of a copy's path, decoded for a `remote://` one.
fn name_of(path: &str) -> String {
    if remote_path::is_remote(path) {
        let last = path.rsplit('/').next().unwrap_or(path);
        return remote_path::decode_rel(last);
    }
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `path` with its last segment replaced by `name`.
fn beside(path: &str, name: &str) -> String {
    if remote_path::is_remote(path) {
        let dir = path.rsplit_once('/').map_or(path, |(d, _)| d);
        return format!("{dir}/{}", remote_path::encode_segment(name));
    }
    Path::new(path).with_file_name(name).display().to_string()
}

/// Why `stem` can't be a name (`None`: it can).
pub fn bad_name(stem: &str) -> Option<String> {
    if stem.is_empty() {
        return Some("the new name is empty".into());
    }
    if stem.starts_with('.') {
        return Some("a name that starts with a dot is hidden, and the Collection skips it".into());
    }
    if stem.chars().count() > MAX_CHARS {
        return Some(format!("the name is longer than {MAX_CHARS} characters"));
    }
    // Names Windows keeps for devices, with or without an extension.
    let device = stem.split('.').next().unwrap_or("").trim_end();
    let upper = device.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && matches!(upper.as_bytes()[3], b'1'..=b'9'));
    if reserved {
        return Some(format!("{device} is a name Windows keeps for a device"));
    }
    let odd = stem.chars().any(|c| {
        c.is_control()
            || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || (c.is_whitespace() && c != ' ')
    });
    if odd || stem.contains("  ") || stem.ends_with([' ', '.']) {
        return Some(
            "a name can't hold < > : \" / \\ | ? * or a control character, two spaces in a row, \
             or end in a space or a dot"
                .into(),
        );
    }
    None
}

/// Whether two names are the same, ignoring case and Unicode normalization.
fn same_name(a: &str, b: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let fold = |s: &str| s.nfc().collect::<String>().to_lowercase();
    fold(a) == fold(b)
}

/// The copy at `path`, when the Collection finds it now in a watched folder and it may be
/// renamed.
async fn target(st: &AppState, path: &str) -> Result<Target, Refused> {
    let (settings, gathered) = walk(st).await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the scan stopped".to_string(),
        )
    })?;
    let folders = settings.folders;
    let Some(found) = gathered.found.iter().find(|f| f.pkg.path == path) else {
        return Err((
            StatusCode::CONFLICT,
            "changed",
            format!("{path} is not in the collection now (it moved or changed): scan again"),
        ));
    };
    // From here on the path the scan found, not the request's (the same text): only a copy the
    // collection lists reaches the file system.
    let pkg = found.pkg.clone();
    let path = pkg.path.as_str();
    let name = name_of(path);
    let folder = pkg.folder;
    let mut server = None;
    match found.origin {
        Origin::Source => {
            let at = remote_path::parse(path)
                .map_err(|e| (StatusCode::BAD_REQUEST, "bad_request", e.to_string()))?;
            if !server_copy::watched(&at, &folders) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "it is not inside a watched folder".into(),
                ));
            }
            let saved = pool::global()
                .ok()
                .and_then(|r| r.store.get(&at.connection_id))
                .map(|(c, _)| c);
            let Some(c) = saved else {
                return Err((
                    StatusCode::CONFLICT,
                    "offline",
                    format!("{name} is on a server that is no longer saved"),
                ));
            };
            if let Some(service) = c.protocol.cloud() {
                let why = crate::sources::cloud::read_only(service).to_string();
                return Err((StatusCode::CONFLICT, "read_only", why));
            }
            if !c.allow_rename {
                return Err((
                    StatusCode::CONFLICT,
                    "not_allowed",
                    format!(
                        "renaming is off for {}: turn on Allow renaming for it",
                        c.name
                    ),
                ));
            }
            server = Some((at.connection_id, c.name));
        }
        _ if folder => {
            let copies: Vec<PathBuf> = gathered
                .found
                .iter()
                .filter(|f| f.origin == Origin::Folder)
                .map(|f| PathBuf::from(&f.pkg.path))
                .collect();
            removable_folder(path, &folders, &copies)
                .map_err(|(code, why)| (StatusCode::CONFLICT, code, why))?;
        }
        _ => {
            removable_file(path, &folders).map_err(|why| (StatusCode::CONFLICT, "changed", why))?;
        }
    }
    let extension = if folder {
        String::new()
    } else {
        // `.pkg` as the file has it (`.PKG` stays so).
        name.len()
            .checked_sub(4)
            .and_then(|i| name.get(i..))
            .filter(|e| e.eq_ignore_ascii_case(".pkg"))
            .unwrap_or("")
            .to_string()
    };
    Ok(Target {
        path: path.to_string(),
        name,
        extension,
        folder,
        pkg,
        server,
    })
}

/// The names in the folder that holds `t`.
async fn names_beside(t: &Target) -> Result<Vec<String>, Refused> {
    if t.server.is_some() {
        let at = remote_path::parse(&t.path)
            .map_err(|e| (StatusCode::BAD_REQUEST, "bad_request", e.to_string()))?;
        let dir = at
            .path
            .rsplit_once('/')
            .map(|(d, _)| if d.is_empty() { "/" } else { d })
            .unwrap_or("/");
        return crate::sources::rename::names_in(&at.connection_id, dir)
            .await
            .map_err(|why| (StatusCode::CONFLICT, "offline", why));
    }
    let dir = Path::new(&t.path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let rd =
        std::fs::read_dir(&dir).map_err(|e| (StatusCode::CONFLICT, "changed", e.to_string()))?;
    Ok(rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect())
}

/// What a server's or this computer's refusal comes to, as a code the app words.
fn remote_failure(e: &RemoteError) -> Refused {
    if matches!(e, RemoteError::Exists(_)) {
        return (StatusCode::CONFLICT, "exists", e.to_string());
    }
    let s = server_copy::refusal(e);
    (StatusCode::CONFLICT, s.code, s.why)
}

fn local_failure(e: &std::io::Error) -> Refused {
    use std::io::ErrorKind;
    let code = match e.kind() {
        ErrorKind::AlreadyExists => "exists",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "read_only",
        ErrorKind::NotFound => "changed",
        _ => "other",
    };
    (StatusCode::CONFLICT, code, e.to_string())
}

/// Renames on the server, through a passing name when only letter case or normalization
/// changes (a server that ignores case finds the new name taken by the file itself).
async fn rename_remote(from: &str, to: &str) -> Result<(), RemoteError> {
    if same_name(&name_of(from), &name_of(to)) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let between = beside(from, &format!(".ps4upload-rename-{n}"));
        crate::sources::rename::rename_one(from, &between).await?;
        if let Err(e) = crate::sources::rename::rename_one(&between, to).await {
            let _ = crate::sources::rename::rename_one(&between, from).await;
            return Err(e);
        }
        return Ok(());
    }
    crate::sources::rename::rename_one(from, to).await
}

/// Only one rename at a time: two at once could both find a name free.
static RENAMING: AtomicBool = AtomicBool::new(false);

struct Turn;

impl Turn {
    fn take() -> Option<Turn> {
        RENAMING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Turn)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        RENAMING.store(false, Ordering::Release);
    }
}

/// `GET /api/collection/rename?path=<copy>` → `{path, name, stem, extension, folder, files,
/// canonical?, server?, max_chars}`: a copy's name now and the name Organize gives it. Refused
/// (409, with `code`): `changed` (not in the collection now: scan again), `holds_others`,
/// `not_allowed` (renaming is off for its server), `read_only` (a cloud drive), `offline`.
pub async fn get_rename(State(st): State<AppState>, Query(q): Query<RenameQuery>) -> Response {
    let t = match target(&st, &q.path).await {
        Ok(t) => t,
        Err(r) => return refused(r),
    };
    Json(RenameInfo {
        path: t.path.clone(),
        name: t.name.clone(),
        stem: t.stem(),
        extension: t.extension.clone(),
        folder: t.folder,
        files: vec![t.name.clone()],
        canonical: t.canonical(),
        server: t.server.as_ref().map(|(_, n)| n.clone()),
        max_chars: MAX_CHARS,
    })
    .into_response()
}

/// `POST /api/collection/rename` `{path, name}` → `{path, name, files, changed}`: renames a copy
/// where it is, keeping its extension; `name` is the new name without it. Nothing is ever
/// replaced. Refused with a `code`: `bad_name` (400), `exists` (that name is in the folder, in
/// any letter case), `in_use`, `changed`, `holds_others`, `not_allowed`, `read_only`, `offline`,
/// `busy` (another rename runs) or `other`.
pub async fn post_rename(State(st): State<AppState>, Json(req): Json<RenameReq>) -> Response {
    match rename(&st, &req).await {
        Ok(r) => Json(r).into_response(),
        Err(r) => refused(r),
    }
}

async fn rename(st: &AppState, req: &RenameReq) -> Result<Renamed, Refused> {
    let Some(_turn) = Turn::take() else {
        return Err((
            StatusCode::CONFLICT,
            "busy",
            "another rename is running: try again in a moment".into(),
        ));
    };
    let stem = req.name.trim();
    if let Some(why) = bad_name(stem) {
        return Err((StatusCode::BAD_REQUEST, "bad_name", why));
    }
    let t = target(st, &req.path).await?;
    if t.server.is_none()
        && (crate::split_pkg::parts_of(Path::new(&t.path)).is_some()
            || crate::split_pkg::counted_first(&t.name).is_some())
    {
        return Err((
            StatusCode::CONFLICT,
            "other",
            "this package is in several files that are found by their names: it keeps them".into(),
        ));
    }
    let new = format!("{stem}{}", t.extension);
    if new.len() > MAX_BYTES {
        return Err((
            StatusCode::BAD_REQUEST,
            "bad_name",
            format!("the name is too long for a file name (at most {MAX_BYTES} bytes)"),
        ));
    }
    if new == t.name {
        return Ok(Renamed {
            path: t.path.clone(),
            name: new.clone(),
            files: vec![new],
            changed: false,
        });
    }
    if server_copy::in_use(st, &t.path) {
        return Err((
            StatusCode::CONFLICT,
            "in_use",
            format!("{} is in use: a job uses it, or waits to", t.name),
        ));
    }
    let taken = names_beside(&t)
        .await?
        .into_iter()
        .any(|n| n != t.name && same_name(&n, &new));
    if taken {
        return Err((
            StatusCode::CONFLICT,
            "exists",
            format!("{new} is already in that folder"),
        ));
    }
    let new_path = beside(&t.path, &new);
    if t.server.is_some() {
        rename_remote(&t.path, &new_path)
            .await
            .map_err(|e| remote_failure(&e))?;
    } else {
        let (from, to) = (PathBuf::from(&t.path), PathBuf::from(&new_path));
        tokio::task::spawn_blocking(move || crate::pkg_rename::rename_no_overwrite(&from, &to))
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?
            .map_err(|e| local_failure(&e))?;
    }
    // Its package stays read: the next scan does not read it again.
    st.library.moved(Path::new(&t.path), Path::new(&new_path));
    ps4upload_core::clog!(Info, "collection", "renamed {} to {new_path}", t.path);
    Ok(Renamed {
        path: new_path,
        name: new.clone(),
        files: vec![new],
        changed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_refuses_names_a_drive_would_not_take() {
        for bad in [
            "", ".hidden", "a/b", "a\\b", "a:b", "a\"b", "a?b", "a*b", "a<b", "a|b", "a  b",
            "a\tb", "x.", "x ", "CON", "nul.x", "Com1", "lpt9",
        ] {
            assert!(bad_name(bad).is_some(), "{bad:?}");
        }
        assert!(bad_name(&"x".repeat(MAX_CHARS + 1)).is_some());
        assert!(bad_name(&"x".repeat(MAX_CHARS)).is_none());
        for fine in [
            "Com10",
            "CONSOLE",
            "Nullpo",
            "a€",
            "Resident Evil 2 [CUSA33878] [v01.00] [Game]",
            "Game 50%",
        ] {
            assert!(bad_name(fine).is_none(), "{fine}");
        }
    }

    #[test]
    fn a_rename_ignores_case_and_normalization_when_it_looks_for_a_taken_name() {
        assert!(same_name("Game.pkg", "GAME.PKG"));
        // "é" as one character and as "e" + a combining accent.
        assert!(same_name("Caf\u{e9}.pkg", "Cafe\u{301}.pkg"));
        assert!(!same_name("Game.pkg", "Game 2.pkg"));
    }

    #[test]
    fn a_rename_keeps_the_folder_and_encodes_a_server_name() {
        assert_eq!(beside("/games/a/x.pkg", "New.pkg"), "/games/a/New.pkg");
        assert_eq!(
            beside("remote://nas/games/a%20b/x.pkg", "Game 50%.pkg"),
            format!(
                "remote://nas/games/a%20b/{}",
                remote_path::encode_segment("Game 50%.pkg")
            )
        );
        assert_eq!(name_of("remote://nas/games/a%20b/x%25.pkg"), "x%.pkg");
    }

    #[test]
    fn a_rename_suggests_the_name_organize_gives() {
        let mut t = Target {
            path: "/g/dl_1.pkg".into(),
            name: "dl_1.pkg".into(),
            extension: ".pkg".into(),
            folder: false,
            pkg: crate::library::Package {
                title: "Resident Evil 2".into(),
                title_id: "CUSA33878".into(),
                version: "01.00".into(),
                kind: "game".into(),
                ..Default::default()
            },
            server: None,
        };
        assert_eq!(t.stem(), "dl_1");
        assert_eq!(
            t.canonical().as_deref(),
            Some("Resident Evil 2 [CUSA33878] [v01.00] [Game]")
        );
        t.folder = true;
        t.extension.clear();
        assert_eq!(
            t.canonical().as_deref(),
            Some("CUSA33878 - Resident Evil 2")
        );
        t.pkg.title_id.clear();
        assert_eq!(t.canonical(), None);
    }
}
