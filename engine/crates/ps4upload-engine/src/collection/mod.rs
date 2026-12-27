//! The Collection: every PS4 game you have, in one list. The package files in the folders it
//! watches on this computer and the games on the PS4, grouped by title (the game, its updates and
//! add-ons), with what the PS4 has of each, what to install next, covers, the copies that are
//! extra (and moving them to the trash), and the list as CSV or JSON.
//!
//! Routes: `GET`/`PUT /api/collection/settings`, `GET /api/collection/library`,
//! `GET /api/collection/games/{id}`, `GET /api/collection/games/{id}/cover`,
//! `GET /api/collection/extras`, `POST /api/collection/extras/remove`,
//! `GET /api/collection/export`, `POST /api/collection/copies/remove`; checking copies:
//! [`check`]; renaming one copy: [`rename`].
//!
//! Package files are read with the library's reader and cache (two small reads per file, kept
//! while the file's size and time are unchanged), so a scan again is quick.

pub mod check;
pub mod group;
pub mod online;
pub mod rename;
pub(crate) mod server_copy;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::library::{self, LibraryCache, Package};
use crate::{api_err, AppState};
use group::{Found, Origin, Title};

pub const SETTINGS_FILE: &str = "collection.json";
/// Folders the Collection watches, at most.
pub const MAX_FOLDERS: usize = 50;

/// What the Collection keeps between runs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// Folders on this computer to look for packages in (and their subfolders).
    #[serde(default)]
    pub folders: Vec<String>,
    /// Look up a cover online for a title that has none here.
    #[serde(default = "yes")]
    pub online_covers: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folders: Vec::new(),
            online_covers: true,
        }
    }
}

/// Settings of an engine without a data folder: in memory only.
fn memory_settings() -> &'static Mutex<Settings> {
    static S: OnceLock<Mutex<Settings>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

pub fn load_settings(data_dir: Option<&Path>) -> Settings {
    match data_dir {
        Some(d) => crate::settings_store::read_or_aside(
            &d.join(SETTINGS_FILE),
            &crate::settings_store::COLLECTION,
        )
        .unwrap_or_default(),
        None => memory_settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
    }
}

fn save_settings(data_dir: Option<&Path>, s: &Settings) -> Result<(), String> {
    match data_dir {
        Some(d) => {
            let body = serde_json::to_vec(s).map_err(|e| e.to_string())?;
            crate::settings_store::write(
                &d.join(SETTINGS_FILE),
                &crate::settings_store::COLLECTION,
                &body,
            )
            .map_err(|e| e.to_string())
        }
        None => {
            *memory_settings().lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
            Ok(())
        }
    }
}

/// The folders as given: trimmed, each once, every one a full path.
pub fn clean_folders(list: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let f = raw.trim();
        if f.is_empty() {
            continue;
        }
        if !Path::new(f).is_absolute() && !crate::sources::path::is_remote(f) {
            return Err(format!(
                "{f} is not a full path of a folder on this computer, nor a remote:// folder of a \
                 saved network source"
            ));
        }
        if !out.iter().any(|o| o == f) {
            out.push(f.to_string());
        }
    }
    if out.len() > MAX_FOLDERS {
        return Err(format!("at most {MAX_FOLDERS} folders"));
    }
    Ok(out)
}

/// Whether removed copies can go to a trash here: not on a phone, not in a container (a trash
/// in it frees nothing and is gone with it), and on Linux only with a desktop session.
pub fn trash_available() -> bool {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return false;
    }
    if Path::new("/.dockerenv").exists() || std::env::var_os("container").is_some() {
        return false;
    }
    if cfg!(target_os = "linux") {
        return ["XDG_CURRENT_DESKTOP", "DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    }
    true
}

/// What the watched places hold.
#[derive(Default)]
pub struct Gathered {
    pub found: Vec<Found>,
    pub unreadable: Vec<Value>,
    pub truncated: Vec<String>,
    /// Folders on this computer that are not there now.
    pub missing: Vec<String>,
    /// Folders on network sources that could not be read now: `{folder, why}`.
    pub source_errors: Vec<Value>,
}

/// Game folders listed at most, and how deep they are looked for.
const MAX_GAME_FOLDERS: usize = 1000;
const FOLDER_DEPTH: usize = 6;

/// The game folders under `dir` (an `sce_sys/param.sfo` in each), hidden names skipped. A game
/// folder is not looked into.
fn find_game_folders(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, bad: &mut library::BadDirs) {
    if depth > FOLDER_DEPTH || out.len() >= MAX_GAME_FOLDERS {
        return;
    }
    if dir.join("sce_sys/param.sfo").is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    let dirs = library::list_dir(dir, bad)
        .into_iter()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'));
    for d in dirs {
        find_game_folders(&d.path(), depth + 1, out, bad);
    }
}

/// A game folder as a copy: what its param.sfo says, and the size of its files. Kept while the
/// param.sfo is unchanged, since adding the files up can take a while.
fn game_folder(dir: &Path) -> Option<Package> {
    type Kept = Mutex<HashMap<PathBuf, (std::time::SystemTime, Package)>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let kept = KEPT.get_or_init(Mutex::default);
    let sfo = dir.join("sce_sys/param.sfo");
    let meta = std::fs::metadata(&sfo).ok()?;
    let stamp = meta.modified().ok()?;
    if let Some((at, p)) = kept.lock().unwrap_or_else(|e| e.into_inner()).get(dir) {
        if *at == stamp {
            return Some(p.clone());
        }
    }
    if meta.len() > ps4upload_fpkg::source::MAX_PARAM_BYTES {
        return None;
    }
    let fields = library::parse_sfo(&std::fs::read(&sfo).ok()?)?;
    let get = |k: &str| fields.get(k).cloned().unwrap_or_default();
    let category = get("CATEGORY");
    let kind = match category.as_str() {
        c if c.starts_with("gd") => "game",
        "gp" => "update",
        // An add-on's folder, or not a game's: nothing can be made of it.
        _ => return None,
    };
    let (app_ver, pkg_ver) = (get("APP_VER"), get("VERSION"));
    let p = Package {
        path: dir.display().to_string(),
        file: dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        size: ps4upload_fpkg::source::scan(dir)
            .map(|f| f.iter().map(|f| f.size).sum())
            .unwrap_or(0),
        content_id: get("CONTENT_ID"),
        title_id: get("TITLE_ID"),
        title: get("TITLE"),
        kind: kind.into(),
        version: if app_ver.is_empty() {
            pkg_ver.clone()
        } else {
            app_ver.clone()
        },
        category,
        app_ver,
        pkg_ver,
        system_ver: library::firmware_from_sfo(get("SYSTEM_VER").parse().unwrap_or(0)),
        folder: true,
        incomplete: false,
        modified: stamp
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        ..Package::default()
    };
    kept.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(dir.to_path_buf(), (stamp, p.clone()));
    Some(p)
}

/// The packages in the watched folders on this computer (`remote://` folders are left to
/// [`gather_sources`]). Blocking: call it off the async threads.
pub fn gather(folders: &[String], cache: &LibraryCache) -> Gathered {
    let mut g = Gathered::default();
    let mut seen = HashSet::new();
    for (rank, folder) in folders.iter().enumerate() {
        if crate::sources::path::is_remote(folder) {
            continue;
        }
        let dir = PathBuf::from(folder);
        if !dir.is_dir() {
            g.missing.push(folder.clone());
            continue;
        }
        let mut paths = Vec::new();
        let mut bad = library::BadDirs::default();
        library::find_pkgs(&dir, 0, &mut paths, &mut bad);
        if paths.len() >= library::MAX_FILES {
            g.truncated.push(folder.clone());
        }
        for p in paths {
            // A folder inside another watched one: each file once, in the first folder.
            if !seen.insert(p.clone()) {
                continue;
            }
            match library::cached_package(cache, &p) {
                Ok(pkg) => g.found.push(Found {
                    pkg,
                    origin: Origin::Folder,
                    place: folder.clone(),
                    place_rank: rank,
                }),
                Err(why) => g
                    .unreadable
                    .push(json!({ "path": p.display().to_string(), "why": why })),
            }
        }
        let mut games = Vec::new();
        find_game_folders(&dir, 0, &mut games, &mut bad);
        for row in bad.rows() {
            // Once, when a folder inside another watched one is watched too.
            if !g.unreadable.contains(&row) {
                g.unreadable.push(row);
            }
        }
        for p in games {
            if !seen.insert(p.clone()) {
                continue;
            }
            if let Some(pkg) = game_folder(&p) {
                g.found.push(Found {
                    pkg,
                    origin: Origin::Folder,
                    place: folder.clone(),
                    place_rank: rank,
                });
            }
        }
    }
    g
}

/// Adds the packages in the watched folders on saved network sources (`remote://<id>/<path>`),
/// read as the library reads them there. A source that does not answer is named, not fatal.
pub async fn gather_sources(folders: &[String], cache: &Arc<LibraryCache>, g: &mut Gathered) {
    let mut seen = HashSet::new();
    for (rank, folder) in folders.iter().enumerate() {
        if !crate::sources::path::is_remote(folder) {
            continue;
        }
        let found = match crate::sources::api::walk(folder, library::MAX_WALK).await {
            Ok(v) => v,
            Err(e) => {
                g.source_errors
                    .push(json!({ "folder": folder, "why": e.to_string() }));
                continue;
            }
        };
        if found.len() >= library::MAX_WALK {
            g.truncated.push(folder.clone());
        }
        let mut pkgs = 0;
        for (path, e) in found {
            if e.is_dir || e.name.starts_with('.') || !e.name.to_ascii_lowercase().ends_with(".pkg")
            {
                continue;
            }
            pkgs += 1;
            if pkgs > library::MAX_FILES {
                g.truncated.push(folder.clone());
                break;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let stamp = (e.size, e.mtime.unwrap_or(0).max(0) as u64);
            match library::remote_package(cache, &path, Some(stamp)).await {
                Ok(pkg) => g.found.push(Found {
                    pkg,
                    origin: Origin::Source,
                    place: folder.clone(),
                    place_rank: rank,
                }),
                Err(why) => g.unreadable.push(json!({ "path": path, "why": why })),
            }
        }
    }
    g.truncated.dedup();
}

/// The last packages found, per engine data folder: the covers read from them without walking
/// the folders again.
fn last_found() -> &'static Mutex<HashMap<Option<PathBuf>, Vec<Package>>> {
    static L: OnceLock<Mutex<HashMap<Option<PathBuf>, Vec<Package>>>> = OnceLock::new();
    L.get_or_init(Mutex::default)
}

/// The Collection as built for one request.
pub struct Built {
    pub settings: Settings,
    pub titles: Vec<Title>,
    pub gathered: Gathered,
    /// The PS4's games were read.
    pub ps4: bool,
    /// Why they could not be (a PS4 was named).
    pub ps4_error: Option<String>,
}

async fn walk(st: &AppState) -> Result<(Settings, Gathered), Box<Response>> {
    let settings = load_settings(st.data_dir.as_deref());
    let cache = st.library.clone();
    let folders = settings.folders.clone();
    let local = folders.clone();
    let local_cache = cache.clone();
    let mut gathered = tokio::task::spawn_blocking(move || gather(&local, &local_cache))
        .await
        .map_err(|_| {
            Box::new(api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the scan stopped",
            ))
        })?;
    gather_sources(&folders, &cache, &mut gathered).await;
    last_found()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            st.data_dir.clone(),
            gathered.found.iter().map(|f| f.pkg.clone()).collect(),
        );
    Ok((settings, gathered))
}

/// The packages the last scan found (a scan now, when there was none).
pub async fn known_packages(st: &AppState) -> Result<Vec<Package>, Box<Response>> {
    let known = last_found()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&st.data_dir)
        .cloned();
    match known {
        Some(p) => Ok(p),
        None => Ok(walk(st).await?.1.found.into_iter().map(|f| f.pkg).collect()),
    }
}

/// Walks the watched folders and, with `addr`, reads the PS4's games list.
pub async fn build(st: &AppState, addr: Option<String>) -> Result<Built, Box<Response>> {
    let (settings, gathered) = walk(st).await?;
    let (games, ps4_error) = match (crate::given_addr(addr), st.client.clone()) {
        (Some(addr), Some(c)) => match crate::games::installed(st, &c, &addr).await {
            Ok(g) => (Some(g), None),
            Err(r) => (None, Some(error_words(*r).await)),
        },
        (Some(_), None) => (None, Some("the engine has no data folder".to_string())),
        _ => (None, None),
    };
    let titles = group::titles(gathered.found.clone(), games.as_deref());
    Ok(Built {
        settings,
        titles,
        gathered,
        ps4: games.is_some(),
        ps4_error,
    })
}

/// An error response's message, for a field of a successful answer.
async fn error_words(r: Response) -> String {
    let body = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| "the PS4 did not answer".into())
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/collection/settings` → `{folders, online_covers, trash}`; `trash`: extra copies go
/// to this computer's trash (false: only removing them for good is possible here).
pub async fn get_settings(State(st): State<AppState>) -> Response {
    let s = load_settings(st.data_dir.as_deref());
    let mut v = serde_json::to_value(&s).unwrap_or_default();
    v["trash"] = json!(trash_available());
    Json(v).into_response()
}

#[derive(Deserialize)]
pub struct SettingsReq {
    folders: Option<Vec<String>>,
    online_covers: Option<bool>,
}

/// `PUT /api/collection/settings` `{folders?, online_covers?}` → the settings as kept. A folder
/// that is not there now is kept (a drive or share may be away); the scan says so.
pub async fn put_settings(State(st): State<AppState>, Json(req): Json<SettingsReq>) -> Response {
    let mut s = load_settings(st.data_dir.as_deref());
    if let Some(f) = req.folders {
        match clean_folders(&f) {
            Ok(f) => s.folders = f,
            Err(e) => return api_err(StatusCode::BAD_REQUEST, "bad_request", e),
        }
    }
    if let Some(o) = req.online_covers {
        s.online_covers = o;
    }
    if let Err(e) = save_settings(st.data_dir.as_deref(), &s) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the settings could not be kept: {e}"),
        );
    }
    let mut v = serde_json::to_value(&s).unwrap_or_default();
    v["trash"] = json!(trash_available());
    Json(v).into_response()
}

/// `GET /api/collection/library[?addr=<PS4>]` → `{folders, titles, unreadable, truncated,
/// missing_folders, ps4, ps4_error, totals}`.
pub async fn get_library(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let b = match build(&st, q.addr).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let count = |state: &str| b.titles.iter().filter(|t| t.state == state).count();
    let totals = json!({
        "titles": b.titles.len(),
        "packages": b.titles.iter().map(|t| t.copies.len()).sum::<usize>(),
        "size": b.titles.iter().map(|t| t.size).sum::<u64>(),
        "reclaimable": b.titles.iter().map(|t| t.reclaimable).sum::<u64>(),
        "update_available": count("update_available"),
        "not_installed": count("not_installed"),
        "on_ps4_only": count("on_ps4_only"),
    });
    Json(json!({
        "folders": b.settings.folders,
        "titles": b.titles,
        "unreadable": b.gathered.unreadable,
        "truncated": b.gathered.truncated,
        "missing_folders": b.gathered.missing,
        "source_errors": b.gathered.source_errors,
        "ps4": b.ps4,
        "ps4_error": b.ps4_error,
        "totals": totals,
    }))
    .into_response()
}

fn no_title(id: &str) -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        format!("{id} is not in the collection"),
    )
}

/// `GET /api/collection/games/{id}[?addr=<PS4>]` → one title, as in the library.
pub async fn get_game(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<AddrQuery>,
) -> Response {
    let b = match build(&st, q.addr).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match b
        .titles
        .into_iter()
        .find(|t| !t.title_id.is_empty() && t.title_id.eq_ignore_ascii_case(&id))
    {
        Some(t) => {
            let mut v = serde_json::to_value(&t).unwrap_or_default();
            v["ps4"] = json!(b.ps4);
            v["ps4_error"] = json!(b.ps4_error);
            Json(v).into_response()
        }
        None => no_title(&id),
    }
}

fn image(bytes: Vec<u8>) -> Response {
    let ctype = online::image_type(&bytes).unwrap_or("image/png");
    (
        [
            (header::CONTENT_TYPE, ctype),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        bytes,
    )
        .into_response()
}

/// The package to take a title's cover from: a game's first, then an update's, then any.
fn cover_package(pkgs: &[Package], id: &str) -> Option<Package> {
    let mine: Vec<&Package> = pkgs
        .iter()
        .filter(|p| p.has_icon && p.title_id.eq_ignore_ascii_case(id))
        .collect();
    ["game", "update", "addon", "other"]
        .iter()
        .find_map(|k| mine.iter().find(|p| p.kind == *k))
        .map(|p| (*p).clone())
}

/// `GET /api/collection/games/{id}/cover[?addr=<PS4>]` → the title's picture: a package's icon,
/// else the PS4's icon for it (with `addr`), else one looked up online (when that setting is on),
/// else 404.
pub async fn get_cover(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<AddrQuery>,
) -> Response {
    if !crate::games::title_id_ok(&id) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the title ID is like CUSA12345",
        );
    }
    let id = id.to_ascii_uppercase();
    let pkgs = match known_packages(&st).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    if let Some(p) = cover_package(&pkgs, &id) {
        let png = if crate::sources::path::is_remote(&p.path) {
            library::read_remote_icon(&p).await.ok()
        } else {
            tokio::task::spawn_blocking(move || library::read_icon(&p))
                .await
                .ok()
                .and_then(Result::ok)
        };
        if let Some(png) = png {
            return image(png);
        }
    }
    if let (Some(addr), Some(c)) = (crate::given_addr(q.addr), st.client.clone()) {
        if let Ok(png) = crate::games::icon_png(&st, &c, &addr, &id).await {
            return image(png);
        }
    }
    if let Some(dir) = st.data_dir.clone() {
        let ask = load_settings(Some(&dir)).online_covers;
        let id2 = id.clone();
        if let Ok(Some(b)) =
            tokio::task::spawn_blocking(move || online::cover(&dir, &id2, ask)).await
        {
            return image(b);
        }
    }
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        format!("no cover for {id}"),
    )
}

/// `GET /api/collection/extras` → `{sets, same_bytes, older_bytes, trash}`: the copies that are
/// the same package as another (`same`) or an older version of one kept (`older`), per copy kept.
pub async fn get_extras(State(st): State<AppState>) -> Response {
    let b = match build(&st, None).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let sets = group::extra_sets(&b.titles);
    let bytes =
        |r: group::Extra| -> u64 { sets.iter().filter(|s| s.reason == r).map(|s| s.bytes).sum() };
    Json(json!({
        "same_bytes": bytes(group::Extra::Same),
        "older_bytes": bytes(group::Extra::Older),
        "sets": sets,
        "trash": trash_available(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct RemoveReq {
    #[serde(default)]
    paths: Vec<String>,
    /// Delete them for good instead of moving them to the trash.
    #[serde(default)]
    for_good: bool,
}

/// The first bytes of a package: its header, which carries the package's digests.
fn head(p: &Path) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut b = vec![0u8; 0x1000];
    f.read_exact(&mut b).ok()?;
    Some(b)
}

/// Why `path` may not be removed now (`None`: it may). It must be an extra copy of the latest
/// scan, its kept copy still there, and for a same-package copy, the kept one the same file.
fn removal_refused(path: &str, sets: &[group::ExtraSet]) -> Option<String> {
    let Some((set, item)) = sets
        .iter()
        .find_map(|s| s.extra.iter().find(|e| e.path == path).map(|e| (s, e)))
    else {
        return Some("not an extra copy in the collection (scan again)".into());
    };
    let keep = Path::new(&set.keep);
    if !keep.is_file() {
        return Some(format!("the copy kept ({}) is not there", set.keep));
    }
    if set.reason == group::Extra::Same {
        let same_size = std::fs::metadata(keep).map(|m| m.len()).ok() == Some(item.size);
        let same_head = head(keep).is_some() && head(keep) == head(Path::new(path));
        if !same_size || !same_head {
            return Some(format!("it is not the same file as {}", set.keep));
        }
    }
    None
}

/// The file `listed` (a path from the extras list) resolved, when it may be removed: a package
/// file on this computer (`.pkg`, a plain file, not a link) whose real place is inside one of the
/// watched folders, as the scan lists them. `Err`: why not.
fn removable_file(listed: &str, folders: &[String]) -> Result<PathBuf, String> {
    if crate::sources::path::is_remote(listed) {
        return Err("a copy on a network source is not removed from here".into());
    }
    let p = Path::new(listed);
    let meta = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err("it is a link, not the package file".into());
    }
    if !meta.is_file() {
        return Err("it is not a file".into());
    }
    if !p
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(crate::split_pkg::is_package_name)
    {
        return Err("it is not a package file".into());
    }
    let real = std::fs::canonicalize(p).map_err(|e| e.to_string())?;
    let inside = folders
        .iter()
        .filter(|f| !crate::sources::path::is_remote(f))
        .filter_map(|f| std::fs::canonicalize(f).ok())
        .any(|root| real.starts_with(&root));
    if !inside {
        return Err("it is not inside a watched folder".into());
    }
    Ok(real)
}

/// The game folder `listed` resolved, when the whole of it may be removed: a real folder (not a
/// link) with its param.sfo, inside one of the watched folders and not one itself, with no other
/// copy of the collection (`copies`) in it. `Err`: the code the app words, and why not.
fn removable_folder(
    listed: &str,
    folders: &[String],
    copies: &[PathBuf],
) -> Result<PathBuf, (&'static str, String)> {
    let other = |why: &str| ("other", why.to_string());
    let p = Path::new(listed);
    let meta = std::fs::symlink_metadata(p).map_err(|e| other(&e.to_string()))?;
    if meta.file_type().is_symlink() {
        return Err(other("it is a link, not the game's folder"));
    }
    if !meta.is_dir() || !p.join("sce_sys/param.sfo").is_file() {
        return Err(other("it is not a game's folder any more (scan again)"));
    }
    let real = std::fs::canonicalize(p).map_err(|e| other(&e.to_string()))?;
    let roots: Vec<PathBuf> = folders
        .iter()
        .filter(|f| !crate::sources::path::is_remote(f))
        .filter_map(|f| std::fs::canonicalize(f).ok())
        .collect();
    if !roots.iter().any(|r| real != *r && real.starts_with(r)) {
        return Err(other("it is not inside a watched folder"));
    }
    let holds = |o: &Path| o != p && std::fs::canonicalize(o).is_ok_and(|o| o.starts_with(&real));
    if roots.iter().any(|r| r.starts_with(&real)) || copies.iter().any(|c| holds(c)) {
        return Err((
            "holds_others",
            "another copy or watched folder is inside it".into(),
        ));
    }
    Ok(real)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn move_to_trash(p: &Path) -> Result<(), String> {
    trash::delete(p).map_err(|e| e.to_string())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn move_to_trash(_p: &Path) -> Result<(), String> {
    Err("this device has no trash".into())
}

/// `POST /api/collection/extras/remove` `{paths, for_good?}` → `{mode, removed, failed, freed}`:
/// moves extra copies to this computer's trash (or deletes them, with `for_good`). Only copies the
/// extras list names now: never the copy kept, one a job uses or waits to, and a same-package copy
/// only while it is the same file as the one kept.
pub async fn post_remove(State(st): State<AppState>, Json(req): Json<RemoveReq>) -> Response {
    if req.paths.is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "paths is empty");
    }
    if !req.for_good && !trash_available() {
        return api_err(
            StatusCode::CONFLICT,
            "no_trash",
            "this computer has no trash the engine can use; delete for good instead",
        );
    }
    let b = match build(&st, None).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let sets = group::extra_sets(&b.titles);
    let used = server_copy::InUse::now(&st);
    remove_copies(req, b.settings.folders, Gone::default(), move |path| {
        if used.has(path) {
            return Some("a job uses it, or waits to".into());
        }
        removal_refused(path, &sets)
    })
    .await
}

/// `POST /api/collection/copies/remove` `{paths, for_good?}` → as `extras/remove`: moves copies
/// to this computer's trash (or deletes them, with `for_good`), the last copy of a game too. Only
/// package files and game folders (the whole folder) in the watched folders; a folder that holds
/// another copy stays (`holds_others`). One on a saved server goes only with `for_good` (a
/// server has no trash); a failure there has a `code`: `in_use`, `read_only`, `offline`, `gone`,
/// `needs_for_good` or `other`.
pub async fn post_remove_copies(
    State(st): State<AppState>,
    Json(req): Json<RemoveReq>,
) -> Response {
    if req.paths.is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "paths is empty");
    }
    if !req.for_good && !trash_available() {
        return api_err(
            StatusCode::CONFLICT,
            "no_trash",
            "this computer has no trash the engine can use; delete for good instead",
        );
    }
    let (on_servers, here): (Vec<String>, Vec<String>) = req
        .paths
        .iter()
        .cloned()
        .partition(|p| crate::sources::path::is_remote(p));
    if !on_servers.is_empty() && here.is_empty() {
        return Json(remove_server_copies(&st, on_servers, req.for_good).await).into_response();
    }
    if !on_servers.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "copies on a server and on this computer are removed in separate requests",
        );
    }
    let (settings, gathered) = match walk(&st).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (mut files, mut games) = (HashSet::new(), HashMap::new());
    let mut copies = Vec::new();
    for f in gathered.found.iter().filter(|f| f.origin == Origin::Folder) {
        copies.push(PathBuf::from(&f.pkg.path));
        if f.pkg.folder {
            games.insert(f.pkg.path.clone(), f.pkg.size);
        } else {
            files.insert(f.pkg.path.clone());
        }
    }
    let (whole, mut req) = (req.paths.clone(), req);
    let (whole, rest): (Vec<String>, Vec<String>) =
        whole.into_iter().partition(|p| games.contains_key(p));
    req.paths = rest;
    let busy: HashSet<String> = req
        .paths
        .iter()
        .chain(&whole)
        .filter(|p| server_copy::in_use(&st, p))
        .cloned()
        .collect();
    let for_good = req.for_good;
    let folders = settings.folders.clone();
    let used = busy.clone();
    let gone = tokio::task::spawn_blocking(move || {
        remove_game_folders(&whole, for_good, &folders, &copies, &games, &used)
    })
    .await
    .unwrap_or_default();
    remove_copies(req, settings.folders, gone, move |path| {
        if busy.contains(path) {
            return Some("a job uses it, or waits to".into());
        }
        (!files.contains(path)).then(|| "not a copy in the collection (scan again)".into())
    })
    .await
}

/// What was removed, what stayed (`{path, code?, why}`) and the bytes freed.
type Gone = (Vec<String>, Vec<Value>, u64);

/// Removes whole game folders of this computer ([`removable_folder`]), to the trash or for good.
fn remove_game_folders(
    paths: &[String],
    for_good: bool,
    folders: &[String],
    copies: &[PathBuf],
    sizes: &HashMap<String, u64>,
    busy: &HashSet<String>,
) -> Gone {
    let (mut removed, mut failed, mut freed) = Gone::default();
    let mut seen = HashSet::new();
    for path in paths.iter().filter(|p| seen.insert(p.as_str())) {
        let done = if busy.contains(path) {
            Err(("in_use", "a job uses it, or waits to".to_string()))
        } else {
            removable_folder(path, folders, copies).and_then(|real| {
                if for_good {
                    // (Never follows a link in it: the link itself goes.)
                    std::fs::remove_dir_all(&real).map_err(|e| ("other", e.to_string()))
                } else {
                    move_to_trash(&real).map_err(|e| ("other", e))
                }
            })
        };
        match done {
            Ok(()) => {
                ps4upload_core::clog!(
                    Info,
                    "collection",
                    "{} the game folder {path}",
                    if for_good {
                        "deleted"
                    } else {
                        "moved to the trash"
                    }
                );
                freed += sizes.get(path).copied().unwrap_or(0);
                removed.push(path.clone());
            }
            Err((code, why)) => failed.push(json!({ "path": path, "code": code, "why": why })),
        }
    }
    (removed, failed, freed)
}

/// Deletes copies on saved servers, one by one ([`server_copy::remove`]).
async fn remove_server_copies(st: &AppState, paths: Vec<String>, for_good: bool) -> Value {
    let folders = load_settings(st.data_dir.as_deref()).folders;
    let (mut removed, mut failed, mut freed) = (Vec::new(), Vec::new(), 0u64);
    let mut seen = HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        let r = if for_good {
            server_copy::remove(st, &path, &folders).await
        } else {
            Err(server_copy::Stayed {
                code: "needs_for_good",
                why: "a server has no trash".into(),
            })
        };
        match r {
            Ok(size) => {
                ps4upload_core::clog!(Info, "collection", "deleted {path} on its server");
                freed += size;
                removed.push(path);
            }
            Err(e) => {
                ps4upload_core::clog!(Warn, "collection", "{path} stays: {}", e.why);
                failed.push(json!({ "path": path, "code": e.code, "why": e.why }));
            }
        }
    }
    json!({ "mode": "delete", "removed": removed, "failed": failed, "freed": freed })
}

/// Removes the copies `refused` has nothing against; each must also be a [`removable_file`].
async fn remove_copies(
    req: RemoveReq,
    folders: Vec<String>,
    (mut removed, mut failed, mut freed): Gone,
    refused: impl Fn(&str) -> Option<String> + Send + 'static,
) -> Response {
    let for_good = req.for_good;
    let paths = req.paths;
    let done = tokio::task::spawn_blocking(move || {
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            if let Some(why) = refused(&path) {
                failed.push(json!({ "path": path, "why": why }));
                continue;
            }
            let real = match removable_file(&path, &folders) {
                Ok(p) => p,
                Err(why) => {
                    failed.push(json!({ "path": path, "why": why }));
                    continue;
                }
            };
            // A package in several files goes whole, its first file last: when one cannot be
            // removed, the package is still listed.
            let files = crate::split_pkg::parts_of(&real).unwrap_or_else(|| {
                let size = std::fs::metadata(&real).map(|m| m.len()).unwrap_or(0);
                vec![(real.clone(), size)]
            });
            let size: u64 = files.iter().map(|(_, n)| n).sum();
            let r = files.iter().rev().try_for_each(|(file, _)| {
                if for_good {
                    std::fs::remove_file(file).map_err(|e| e.to_string())
                } else {
                    move_to_trash(file)
                }
            });
            match r {
                Ok(()) => {
                    ps4upload_core::clog!(
                        Info,
                        "collection",
                        "{} {path}",
                        if for_good {
                            "deleted"
                        } else {
                            "moved to the trash"
                        }
                    );
                    freed += size;
                    removed.push(path);
                }
                Err(why) => failed.push(json!({ "path": path, "why": why })),
            }
        }
        (removed, failed, freed)
    })
    .await;
    let Ok((removed, failed, freed)) = done else {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "removing stopped",
        );
    };
    Json(json!({
        "mode": if for_good { "delete" } else { "trash" },
        "removed": removed,
        "failed": failed,
        "freed": freed,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// One CSV field: quoted when it must be, and a leading `=`, `+`, `-` or `@` made plain text so
/// a spreadsheet does not run it as a formula.
fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// The list as CSV: one line per title.
pub fn to_csv(titles: &[Title]) -> String {
    let mut out = String::from(
        "title_id,name,state,installed_version,newest_version,location,copies,size_bytes,\
         add_ons_here,add_ons_on_ps4,reclaimable_bytes,files\n",
    );
    for t in titles {
        let row = [
            t.title_id.clone(),
            t.name.clone(),
            t.state.to_string(),
            t.installed
                .as_ref()
                .map(|i| i.version.clone())
                .unwrap_or_default(),
            t.newest_version.clone(),
            t.installed
                .as_ref()
                .map(|i| i.location.clone())
                .unwrap_or_default(),
            t.copies.len().to_string(),
            t.size.to_string(),
            t.add_ons.iter().filter(|a| a.owned).count().to_string(),
            t.add_ons
                .iter()
                .filter(|a| a.installed == Some(true))
                .count()
                .to_string(),
            t.reclaimable.to_string(),
            t.copies
                .iter()
                .map(|c| c.pkg.path.as_str())
                .collect::<Vec<_>>()
                .join(" | "),
        ];
        let line: Vec<String> = row.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

/// One Markdown table cell.
fn md_cell(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace(['\n', '\r'], " ")
}

/// The list as a Markdown table: one row per title.
pub fn to_md(titles: &[Title]) -> String {
    let mut out = String::from(
        "| Title | Title ID | On the PS4 | Newest here | Copies | Add-ons | Size (GB) |\n\
         |---|---|---|---|---:|---:|---:|\n",
    );
    for t in titles {
        let on_ps4 = t.installed.as_ref().map_or("", |i| i.version.as_str());
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {:.1} |\n",
            md_cell(&t.name),
            md_cell(&t.title_id),
            md_cell(on_ps4),
            md_cell(&t.newest_version),
            t.copies.len(),
            t.add_ons.len(),
            t.size as f64 / 1e9,
        ));
    }
    out
}

/// `GET /api/collection/export?format=csv|md|json[&addr=<PS4>]` → the list as a file to save
/// (`ps4-games.csv`, `.md` or `.json`).
pub async fn get_export(State(st): State<AppState>, Query(q): Query<ExportQuery>) -> Response {
    let format = q.format.as_deref().unwrap_or("csv").to_ascii_lowercase();
    if !["csv", "md", "json"].contains(&format.as_str()) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "format is csv, md or json",
        );
    }
    let b = match build(&st, q.addr).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let (body, ctype) = if format == "csv" {
        (to_csv(&b.titles), "text/csv; charset=utf-8")
    } else if format == "md" {
        (to_md(&b.titles), "text/markdown; charset=utf-8")
    } else {
        let v = json!({ "ps4": b.ps4, "titles": b.titles });
        (
            serde_json::to_string_pretty(&v).unwrap_or_default(),
            "application/json",
        )
    };
    (
        [
            (header::CONTENT_TYPE, ctype.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"ps4-games.{format}\""),
            ),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_cleaned() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let abs = if cfg!(windows) { r"C:\games" } else { "/games" };
        assert_eq!(
            clean_folders(&l(&[abs, " ", &format!(" {abs} ")])).unwrap(),
            [abs]
        );
        assert!(clean_folders(&l(&["games"])).is_err());
        let many: Vec<String> = (0..=MAX_FOLDERS).map(|i| format!("{abs}{i}")).collect();
        assert!(clean_folders(&many).is_err());
    }

    #[test]
    fn only_package_files_inside_a_watched_folder_are_removed() {
        let dir = library::fixture::temp_dir("collection-remove");
        let watched = dir.join("watched");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let pkg = watched.join("a.PKG");
        std::fs::write(&pkg, b"x").unwrap();
        let txt = watched.join("a.txt");
        std::fs::write(&txt, b"x").unwrap();
        let far = outside.join("b.pkg");
        std::fs::write(&far, b"x").unwrap();
        let folders = vec![watched.display().to_string()];
        let s = |p: &Path| p.display().to_string();

        let real = removable_file(&s(&pkg), &folders).unwrap();
        assert_eq!(real, std::fs::canonicalize(&pkg).unwrap());
        assert!(removable_file(&s(&txt), &folders).is_err());
        assert!(removable_file(&s(&far), &folders).is_err());
        assert!(removable_file(&s(&watched), &folders).is_err());
        assert!(removable_file(&s(&watched.join("gone.pkg")), &folders).is_err());
        // Going up and out of the watched folder by name.
        let up = watched.join("..").join("outside").join("b.pkg");
        assert!(removable_file(&s(&up), &folders).is_err());
        assert!(removable_file("remote://src/x.pkg", &folders).is_err());
        assert!(removable_file(&s(&pkg), &[]).is_err());
        #[cfg(unix)]
        {
            // A link inside the folder, to a package outside it or inside it: never removed.
            let link = watched.join("link.pkg");
            std::os::unix::fs::symlink(&far, &link).unwrap();
            assert!(removable_file(&s(&link), &folders).is_err());
            let link2 = watched.join("link2.pkg");
            std::os::unix::fs::symlink(&pkg, &link2).unwrap();
            assert!(removable_file(&s(&link2), &folders).is_err());
            // A watched folder reached through a linked parent still counts by its real place.
            let alias = dir.join("alias");
            std::os::unix::fs::symlink(&watched, &alias).unwrap();
            assert!(removable_file(&s(&alias.join("a.PKG")), &folders).is_ok());
        }
        assert!(far.exists() && pkg.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_is_safe_for_a_spreadsheet() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("=1+1"), "'=1+1");
        assert_eq!(csv_field("-x,y"), "\"'-x,y\"");
    }

    #[test]
    fn markdown_cells_stay_cells() {
        assert_eq!(md_cell("a|b\nc"), "a\\|b c");
        assert!(to_md(&[]).starts_with("| Title |"));
    }

    #[test]
    fn settings_keep_and_default() {
        let dir = library::fixture::temp_dir("collection-settings");
        assert_eq!(load_settings(Some(&dir)), Settings::default());
        assert!(Settings::default().online_covers);
        let s = Settings {
            folders: vec!["/a".into()],
            online_covers: false,
        };
        save_settings(Some(&dir), &s).unwrap();
        assert_eq!(load_settings(Some(&dir)), s);
        // An old file without the cover switch: on.
        std::fs::write(dir.join(SETTINGS_FILE), br#"{"folders":["/b"]}"#).unwrap();
        let s = load_settings(Some(&dir));
        assert_eq!(s.folders, ["/b"]);
        assert!(s.online_covers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gather_reads_each_file_once_and_names_missing_folders() {
        use library::fixture;
        let dir = fixture::temp_dir("collection-gather");
        let a = dir.join("a");
        fixture::write(&a, "re2.pkg", &fixture::Pkg::default());
        fixture::write(&a.join("sub"), "re2 again.pkg", &fixture::Pkg::default());
        std::fs::write(a.join("broken.pkg"), b"nope").unwrap();
        let folders = vec![
            a.display().to_string(),
            a.join("sub").display().to_string(),
            dir.join("gone").display().to_string(),
        ];
        let g = gather(&folders, &LibraryCache::default());
        assert_eq!(
            g.found.len(),
            2,
            "the subfolder's file once, in the first folder"
        );
        assert!(g.found.iter().all(|f| f.place_rank == 0));
        assert_eq!(g.unreadable.len(), 1);
        assert_eq!(g.missing, [dir.join("gone").display().to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder that can't be read (a network drive that went away, no permission) is named: its
    /// games would just be missing from the list otherwise.
    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_read_is_named() {
        use library::fixture;
        use std::os::unix::fs::PermissionsExt;
        let dir = fixture::temp_dir("collection-locked");
        fixture::write(&dir, "re2.pkg", &fixture::Pkg::default());
        let (locked, system) = (dir.join("locked"), dir.join("lost+found"));
        for d in [&locked, &system] {
            fixture::write(d, "game.pkg", &fixture::Pkg::default());
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        let folders = vec![dir.display().to_string(), locked.display().to_string()];
        let g = gather(&folders, &LibraryCache::default());
        for d in [&locked, &system] {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(g.found.len(), 1);
        assert_eq!(g.unreadable.len(), 1, "{:?}", g.unreadable);
        assert_eq!(g.unreadable[0]["path"], locked.display().to_string());
        assert_ne!(g.unreadable[0]["why"], "");
    }

    #[test]
    fn game_folders_are_found_and_read() {
        use library::fixture;
        let dir = fixture::temp_dir("collection-folders");
        let make = |name: &str, category: &str| {
            let sys = dir.join(name).join("sce_sys");
            std::fs::create_dir_all(&sys).unwrap();
            let sfo = fixture::sfo_with(
                &[
                    ("TITLE", "Folder Game"),
                    ("TITLE_ID", "CUSA00042"),
                    ("APP_VER", "01.02"),
                    ("CATEGORY", category),
                ],
                &[("SYSTEM_VER", 0x0505_0000)],
            );
            std::fs::write(sys.join("param.sfo"), sfo).unwrap();
        };
        make("dumps/CUSA00042-app", "gd");
        make("dumps/dlc", "ac");
        std::fs::write(dir.join("dumps/CUSA00042-app/eboot.bin"), [0u8; 1000]).unwrap();
        let g = gather(&[dir.display().to_string()], &LibraryCache::default());
        assert_eq!(g.found.len(), 1, "the add-on's folder is left out");
        let p = &g.found[0].pkg;
        assert!(p.folder && p.kind == "game");
        assert_eq!(
            (
                p.title_id.as_str(),
                p.version.as_str(),
                p.system_ver.as_str()
            ),
            ("CUSA00042", "01.02", "5.05")
        );
        assert!(p.size >= 1000, "{}", p.size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_lines() {
        use library::fixture;
        let dir = fixture::temp_dir("collection-csv");
        fixture::write(&dir, "re2.pkg", &fixture::Pkg::default());
        let g = gather(&[dir.display().to_string()], &LibraryCache::default());
        let t = group::titles(g.found, None);
        let csv = to_csv(&t);
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("title_id,name,state"));
        assert!(
            lines[1].starts_with("CUSA33878,Resident Evil 2,unknown,,01.00,,1,"),
            "{}",
            lines[1]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
