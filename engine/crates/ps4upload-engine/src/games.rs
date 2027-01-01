//! The PS4's installed games: `GET /api/ps4/games` and `GET /api/ps4/games/icon`.
//!
//! The PS4 keeps its home screen in `/system_data/priv/mms/app.db` (SQLite): one
//! `tbl_appbrowse_<user id>` table per user (title, size, install date, where its pictures are)
//! and `tbl_appinfo` (titleId, key, val) with the param.sfo fields (`APP_VER` is the installed
//! version, a patch's when one is installed; `VERSION` the package's). Add-ons are in
//! `addcont.db` (`addcont`: title_id, content_id, title). Checked on a PS4 Pro, FW 9.00.
//!
//! The engine copies both files over AVA1 (read-only, `fs.read` with `FSR_UNSAFE`: they are
//! outside the folders the helper writes to) and reads them here, so the helper needs no
//! database code and nothing on the PS4 is opened for writing. A copy is reused while the
//! file's size and time on the PS4 are unchanged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const APP_DB: &str = "/system_data/priv/mms/app.db";
pub const ADDCONT_DB: &str = "/system_data/priv/mms/addcont.db";
/// A database bigger than this is not a home screen's: refused rather than copied.
const DB_MAX: u64 = 64 << 20;
/// An icon bigger than this is refused.
const ICON_MAX: u64 = 8 << 20;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AddOn {
    pub content_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Game {
    pub title_id: String,
    pub name: String,
    pub content_id: String,
    /// The version that runs: a patch's when one is installed (`APP_VER`).
    pub version: String,
    /// "game" or "app" (the home screen's own grouping).
    pub kind: String,
    /// param.sfo CATEGORY: gd (game), gde/gda (apps), …
    pub category: String,
    pub size: u64,
    /// "YYYY-MM-DD HH:MM:SS" as the PS4 stored it (its clock, UTC).
    pub installed_at: String,
    /// "internal" or "extended" (extended storage).
    pub location: String,
    pub add_ons: Vec<AddOn>,
}

/// One console's parsed list, kept while app.db and addcont.db are unchanged on the PS4.
#[derive(Default)]
pub struct GamesCache {
    by_addr: Mutex<HashMap<String, (Stamp, Vec<Game>)>>,
}

#[derive(Clone, PartialEq, Debug)]
struct Stamp {
    app: (u64, u64),
    addcont: Option<(u64, u64)>,
}

impl GamesCache {
    /// The name of a title in the list last read from the PS4 at `addr`, and whether it is an app
    /// rather than a game. Asks nothing of the PS4.
    pub(crate) fn name_of(&self, addr: &str, id: &str) -> Option<(String, bool)> {
        let lists = self.by_addr.lock().unwrap_or_else(|e| e.into_inner());
        let g = lists.get(addr)?.1.iter().find(|g| g.title_id == id)?;
        let name = g.name.trim();
        (!name.is_empty()).then(|| (name.to_string(), g.kind == "app"))
    }
}

/// A title id the icon route accepts: four letters and five digits (CUSA12345, NPXS20001).
pub fn title_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 9
        && b[..4].iter().all(u8::is_ascii_uppercase)
        && b[4..].iter().all(u8::is_ascii_digit)
}

/// The whole of a console file, up to `max` bytes (refused when bigger).
async fn read_whole(c: &Client, addr: &str, path: &str, max: u64) -> Result<Vec<u8>, ReadErr> {
    let size = c.fs_stat(addr, path).await.map_err(ReadErr::Ava1)?.size;
    if size > max {
        return Err(ReadErr::TooBig(size));
    }
    let mut out = Vec::with_capacity(size as usize);
    loop {
        let r = c
            .fs_read_flags(
                addr,
                path,
                out.len() as u64,
                gen::FS_READ_MAX,
                gen::FSR_UNSAFE,
            )
            .await
            .map_err(ReadErr::Ava1)?;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() || out.len() as u64 >= max {
            return Ok(out);
        }
    }
}

enum ReadErr {
    Ava1(ava1::Ava1Error),
    TooBig(u64),
}

fn read_err(e: ReadErr) -> Response {
    match e {
        ReadErr::Ava1(e) => ava1_err(&e),
        ReadErr::TooBig(n) => api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            format!("the PS4's file is unexpectedly large ({n} bytes)"),
        ),
    }
}

async fn stamp_of(c: &Client, addr: &str, path: &str) -> Result<(u64, u64), ava1::Ava1Error> {
    let st = c.fs_stat(addr, path).await?;
    Ok((st.size, st.mtime))
}

/// The add-ons in a copy of addcont.db, by game.
fn add_ons(db: &Path) -> rusqlite::Result<HashMap<String, Vec<AddOn>>> {
    let ac = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut by_title: HashMap<String, Vec<AddOn>> = HashMap::new();
    let has: Option<String> = ac
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='addcont'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if has.is_none() {
        return Ok(by_title);
    }
    let mut st = ac.prepare(
        "SELECT IFNULL(CAST(title_id AS TEXT),''), IFNULL(CAST(content_id AS TEXT),''), IFNULL(CAST(title AS TEXT),'') FROM addcont ORDER BY title",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (tid, content_id, title) = row?;
        by_title
            .entry(tid)
            .or_default()
            .push(AddOn { content_id, title });
    }
    Ok(by_title)
}

/// The games in a copy of app.db (and addcont.db): installed titles the user can see, newest
/// install first. System apps that live in the firmware (`/system_ex`) are left out.
pub fn parse(app_db: &Path, addcont_db: Option<&Path>) -> rusqlite::Result<Vec<Game>> {
    let db = Connection::open_with_flags(app_db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tables: Vec<String> = {
        let mut st = db.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'tbl_appbrowse_%' ORDER BY name",
        )?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut info = db.prepare("SELECT CAST(key AS TEXT), IFNULL(CAST(val AS TEXT),'') FROM tbl_appinfo WHERE titleId = ?1")?;
    let mut seen = std::collections::HashSet::new();
    let mut games = Vec::new();
    for t in tables {
        // The name comes from sqlite_master and matched tbl_appbrowse_%: still, only [A-Za-z0-9_].
        if !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let sql = format!(
            "SELECT CAST(titleId AS TEXT), IFNULL(CAST(titleName AS TEXT),''), IFNULL(CAST(contentSize AS INTEGER),0), \
             IFNULL(CAST(installDate AS TEXT),''), IFNULL(CAST(uiCategory AS TEXT),''), \
             IFNULL(CAST(metaDataPath AS TEXT),''), IFNULL(CAST(hddLocation AS INTEGER),0) \
             FROM {t} WHERE folderInfo IS NULL ORDER BY installDate DESC"
        );
        let mut st = db.prepare(&sql)?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (id, name, size, installed, ui, meta, hdd) = row?;
            if !meta.starts_with("/user/appmeta/") || !seen.insert(id.clone()) {
                continue;
            }
            let mut kv: HashMap<String, String> = HashMap::new();
            for p in info.query_map([&id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })? {
                let (k, v) = p?;
                kv.insert(k, v);
            }
            let get = |k: &str| kv.get(k).cloned().unwrap_or_default();
            let extended = hdd != 0 || meta.starts_with("/user/appmeta/external/");
            games.push(Game {
                name: if name.is_empty() { get("TITLE") } else { name },
                content_id: get("CONTENT_ID"),
                version: {
                    let v = get("APP_VER");
                    if v.is_empty() {
                        get("VERSION")
                    } else {
                        v
                    }
                },
                kind: if ui == "game" {
                    "game".into()
                } else {
                    "app".into()
                },
                category: get("CATEGORY"),
                size: size.max(0) as u64,
                installed_at: installed.split('.').next().unwrap_or_default().to_string(),
                location: if extended {
                    "extended".into()
                } else {
                    "internal".into()
                },
                add_ons: Vec::new(),
                title_id: id,
            });
        }
    }
    if let Some(p) = addcont_db {
        // Damaged, it costs the add-ons, not the games.
        let mut by_title = add_ons(p).unwrap_or_else(|e| {
            ps4upload_core::clog!(Warn, "games", "addcont.db not readable: {e}");
            HashMap::new()
        });
        for g in &mut games {
            if let Some(a) = by_title.remove(&g.title_id) {
                g.add_ons = a;
            }
        }
    }
    Ok(games)
}

fn work_dir(st: &AppState, addr: &str) -> PathBuf {
    let safe: String = addr
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    st.data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("games")
        .join(safe)
}

#[derive(Deserialize)]
pub struct GamesQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// 1: copy the databases again even when they look unchanged.
    refresh: Option<u8>,
}

/// `GET /api/ps4/games?addr=[&refresh=1]` → `{"games":[...],"count":n}`.
pub async fn list(State(st): State<AppState>, Query(q): Query<GamesQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    match load(&st, &c, &addr, q.refresh == Some(1)).await {
        Ok(games) => Json(json!({ "games": &games, "count": games.len() })).into_response(),
        Err(r) => *r,
    }
}

/// The installed games (from the cache while app.db is unchanged), for the other modules.
pub(crate) async fn installed(
    st: &AppState,
    c: &Client,
    addr: &str,
) -> Result<Vec<Game>, Box<Response>> {
    load(st, c, addr, false).await
}

/// Waits until the PS4's own list no longer has a deleted add-on, so that the next answer does not
/// show it again. Its folder is gone already: when the list can't be read or keeps it, that is all.
pub(crate) async fn add_on_unlisted(st: &AppState, addr: &str, tid: &str, label: &str) {
    let Some(c) = st.client.clone() else { return };
    let (whose, which) = (format!("-{tid}_"), format!("-{label}"));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let Ok(games) = load(st, &c, addr, true).await else {
            return;
        };
        let listed = games
            .iter()
            .flat_map(|g| &g.add_ons)
            .any(|a| a.content_id.contains(&whose) && a.content_id.ends_with(&which));
        if !listed || std::time::Instant::now() >= until {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// A copy of one of the PS4's databases, removed when it has been read.
struct Copied(PathBuf);

impl Drop for Copied {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The games list: copied and parsed again when app.db (or addcont.db) changed, or `refresh`.
async fn load(
    st: &AppState,
    c: &Client,
    addr: &str,
    refresh: bool,
) -> Result<Vec<Game>, Box<Response>> {
    let app = stamp_of(c, addr, APP_DB)
        .await
        .map_err(|e| Box::new(ava1_err(&e)))?;
    let addcont = stamp_of(c, addr, ADDCONT_DB).await.ok();
    let stamp = Stamp { app, addcont };
    if !refresh {
        if let Some((s, g)) = st.games.by_addr.lock().unwrap().get(addr) {
            if *s == stamp {
                return Ok(g.clone());
            }
        }
    }
    let dir = work_dir(st, addr);
    std::fs::create_dir_all(&dir).map_err(|e| {
        Box::new(api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", dir.display()),
        ))
    })?;
    let app_bytes = read_whole(c, addr, APP_DB, DB_MAX)
        .await
        .map_err(read_err)?;
    // An empty or cut file reads as a list with no games in it, which would then be kept.
    if !app_bytes.starts_with(b"SQLite format 3\0") {
        return Err(Box::new(api_err(
            StatusCode::BAD_GATEWAY,
            "unsupported",
            "the PS4's games list could not be read: not a whole file",
        )));
    }
    // Their own copies: another request may be reading the list at this moment.
    static COPY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COPY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let copy = |name: &str| dir.join(format!("{name}-{}-{n}.db", std::process::id()));
    let (app_copy, ac_copy) = (Copied(copy("app")), Copied(copy("addcont")));
    let ac_bytes = if stamp.addcont.is_some() {
        read_whole(c, addr, ADDCONT_DB, DB_MAX).await.ok()
    } else {
        None
    };
    // Kept only when it is all there: without the add-ons it is read again next time.
    let whole = ac_bytes.is_some() == stamp.addcont.is_some();
    let parsed = tokio::task::spawn_blocking(move || -> Result<Vec<Game>, String> {
        let (app, ac) = (app_copy, ac_copy);
        std::fs::write(&app.0, &app_bytes).map_err(|e| e.to_string())?;
        let ac_path = match ac_bytes {
            Some(b) => {
                std::fs::write(&ac.0, &b).map_err(|e| e.to_string())?;
                Some(ac.0.as_path())
            }
            None => None,
        };
        parse(&app.0, ac_path).map_err(|e| e.to_string())
    })
    .await;
    match parsed {
        Ok(Ok(games)) => {
            ps4upload_core::clog!(Info, "games", "{addr}: {} titles", games.len());
            if whole {
                st.games
                    .by_addr
                    .lock()
                    .unwrap()
                    .insert(addr.to_string(), (stamp, games.clone()));
            }
            Ok(games)
        }
        Ok(Err(e)) => {
            ps4upload_core::clog!(Warn, "games", "{addr}: app.db not readable: {e}");
            Err(Box::new(api_err(
                StatusCode::BAD_GATEWAY,
                "unsupported",
                format!("the PS4's games list could not be read: {e}"),
            )))
        }
        Err(e) => Err(Box::new(api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            e.to_string(),
        ))),
    }
}

#[derive(Deserialize)]
pub struct IconQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
    /// `back`: the large picture behind the game; left out: its icon.
    kind: Option<String>,
}

/// A title's pictures on the PS4.
#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Icon,
    Back,
}

/// `GET /api/ps4/games/icon?addr=&title_id=CUSA12345[&kind=back]` → the title's icon0.png, or with
/// `back` the large picture behind it (404 for a title without one). Kept on disk while its size and
/// time on the PS4 are unchanged, and for when the PS4 is off or the title is gone from it.
pub async fn icon(State(st): State<AppState>, Query(q): Query<IconQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let id = q.title_id.unwrap_or_default();
    if !title_id_ok(&id) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let which = match q.kind.as_deref() {
        Some("back") => Picture::Back,
        _ => Picture::Icon,
    };
    let bytes = match picture(&st, &c, &addr, &id, which).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        bytes,
    )
        .into_response()
}

/// A title's icon0.png on the PS4 (`id` already checked with [`title_id_ok`]), kept on disk while
/// its size and time there are unchanged. For the icon route and the Collection's covers.
pub(crate) async fn icon_png(
    st: &AppState,
    c: &Client,
    addr: &str,
    id: &str,
) -> Result<Vec<u8>, Box<Response>> {
    picture(st, c, addr, id, Picture::Icon).await
}

async fn picture(
    st: &AppState,
    c: &Client,
    addr: &str,
    id: &str,
    which: Picture,
) -> Result<Vec<u8>, Box<Response>> {
    let (file, kept_as) = match which {
        Picture::Icon => ("icon0.png", format!("{id}-")),
        Picture::Back => ("pic1.png", format!("{id}_back-")),
    };
    let dir = work_dir(st, addr).join("icons");
    let kept = || -> Vec<PathBuf> {
        let all = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        all.filter(|e| e.file_name().to_string_lossy().starts_with(&kept_as))
            .map(|e| e.path())
            .collect()
    };
    let mut found = None;
    for p in [
        format!("/user/appmeta/{id}/{file}"),
        format!("/user/appmeta/external/{id}/{file}"),
    ] {
        match stamp_of(c, addr, &p).await {
            Ok(s) => {
                found = Some((p, s));
                break;
            }
            Err(ava1::Ava1Error::Refused { .. }) => {}
            // The PS4 does not answer: not waited for a second time.
            Err(_) => break,
        }
    }
    let Some((path, (size, mtime))) = found else {
        // The PS4 is off, or the title is gone from it: as it was last seen.
        if let Some(b) = kept().iter().find_map(|p| std::fs::read(p).ok()) {
            return Ok(b);
        }
        return Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "this title has no icon on the PS4",
        )));
    };
    let cached = dir.join(format!("{kept_as}{size}-{mtime}.png"));
    let bytes = match std::fs::read(&cached) {
        Ok(b) => b,
        Err(_) => {
            let b = match read_whole(c, addr, &path, ICON_MAX).await {
                Ok(b) => b,
                Err(e) => return Err(Box::new(read_err(e))),
            };
            if std::fs::create_dir_all(&dir).is_ok() {
                // An older picture of the same title goes: one file per title.
                for old in kept() {
                    let _ = std::fs::remove_file(old);
                }
                let _ = std::fs::write(&cached, &b);
            }
            b
        }
    };
    Ok(bytes)
}

/// The game pictures kept on this computer: every PS4's `icons` folder under `<data>/games`.
fn icon_dirs(st: &AppState) -> Vec<PathBuf> {
    let root = st
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("games");
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path().join("icons"))
        .filter(|p| p.is_dir())
        .collect()
}

/// Files and bytes of the kept game pictures.
pub fn icon_cache_stats(st: &AppState) -> (u64, u64) {
    let (mut files, mut bytes) = (0u64, 0u64);
    for d in icon_dirs(st) {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    files += 1;
                    bytes += m.len();
                }
            }
        }
    }
    (files, bytes)
}

/// `GET /api/ps4/games/icon-cache` → `{files, bytes}`: the game pictures kept on this computer (the
/// engine's), so a screen of games reads each from the PS4 once.
pub async fn icon_cache(State(st): State<AppState>) -> Response {
    let (files, bytes) = tokio::task::spawn_blocking(move || icon_cache_stats(&st))
        .await
        .unwrap_or((0, 0));
    Json(json!({ "files": files, "bytes": bytes })).into_response()
}

/// `POST /api/ps4/games/icon-cache/clear` → `{files, bytes}` left (0 and 0 once cleared): removes
/// the kept game pictures; each is read from its PS4 again when next shown.
pub async fn icon_cache_clear(State(st): State<AppState>) -> Response {
    let (files, bytes) = tokio::task::spawn_blocking(move || {
        for d in icon_dirs(&st) {
            if let Err(e) = std::fs::remove_dir_all(&d) {
                ps4upload_core::clog!(Warn, "games", "cannot clear {}: {e}", d.display());
            }
        }
        icon_cache_stats(&st)
    })
    .await
    .unwrap_or((0, 0));
    ps4upload_core::clog!(Info, "games", "cached game pictures cleared");
    Json(json!({ "files": files, "bytes": bytes })).into_response()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn fixture(dir: &Path) -> (PathBuf, PathBuf) {
        let app = dir.join("app.db");
        let db = Connection::open(&app).unwrap();
        db.execute_batch(
            "CREATE TABLE tbl_appbrowse_0281595758 (titleId TEXT NOT NULL PRIMARY KEY, titleName TEXT, \
               metaDataPath TEXT, uiCategory TEXT, contentSize INT, installDate DATETIME, folderInfo TEXT, \
               hddLocation INT);
             CREATE TABLE tbl_appinfo (titleId TEXT, key TEXT, val TEXT);
             INSERT INTO tbl_appbrowse_0281595758 VALUES
               ('CUSA07211','FINAL FANTASY VII REMAKE','/user/appmeta/CUSA07211','game',90380427264,'2026-01-15 08:12:34.710',NULL,0),
               ('CUSA00127','Netflix','/user/appmeta/CUSA00127','app',199872512,'2026-01-15 05:45:59.498',NULL,0),
               ('CUSA11111','','/user/appmeta/external/CUSA11111','game',1000,'2026-02-01 00:00:00.000',NULL,1),
               ('NPXS20102','Internet Browser','/system_ex/app/NPXS20102/sce_sys','app',0,'2026-01-15 05:55:04.301',NULL,0),
               ('FOLDER001','My folder','/user/appmeta/FOLDER001','app',0,'2026-01-15 05:55:04.301','{}',0);
             INSERT INTO tbl_appinfo VALUES
               ('CUSA07211','APP_VER','01.03'),('CUSA07211','VERSION','01.00'),('CUSA07211','CATEGORY','gd'),
               ('CUSA07211','CONTENT_ID','UP0082-CUSA07211_00-FFVIIREMAKE00000'),
               ('CUSA00127','VERSION','01.10'),('CUSA00127','#_size',199872512),('CUSA00127','CATEGORY','gde'),
               ('CUSA11111','TITLE','Named in appinfo'),('CUSA11111','APP_VER','02.00');",
        )
        .unwrap();
        let ac = dir.join("addcont.db");
        let db = Connection::open(&ac).unwrap();
        db.execute_batch(
            "CREATE TABLE addcont (id INT, title_id TEXT, dir_name TEXT, content_id TEXT, title TEXT, status INT);
             INSERT INTO addcont VALUES (1,'CUSA07211','DLC1','UP0082-CUSA07211_00-DLC1','Intergrade',0);",
        )
        .unwrap();
        (app, ac)
    }

    #[test]
    fn parses_the_home_screen() {
        let dir =
            crate::test_tmp::temp_path(format!("ps4upload-games-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (app, ac) = fixture(&dir);
        let g = parse(&app, Some(&ac)).unwrap();
        let ids: Vec<&str> = g.iter().map(|g| g.title_id.as_str()).collect();
        // Newest install first; firmware apps and folders left out.
        assert_eq!(ids, ["CUSA11111", "CUSA07211", "CUSA00127"]);
        assert_eq!(g[0].name, "Named in appinfo");
        assert_eq!(g[0].location, "extended");
        assert_eq!(g[1].version, "01.03");
        assert_eq!(g[1].kind, "game");
        assert_eq!(g[1].installed_at, "2026-01-15 08:12:34");
        assert_eq!(
            g[1].add_ons,
            vec![AddOn {
                content_id: "UP0082-CUSA07211_00-DLC1".into(),
                title: "Intergrade".into()
            }]
        );
        assert_eq!(g[2].version, "01.10");
        assert_eq!(g[2].kind, "app");
        assert!(parse(&app, None).unwrap()[1].add_ons.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn title_ids() {
        assert!(title_id_ok("CUSA07211"));
        assert!(title_id_ok("NPXS20102"));
        for bad in [
            "cusa07211",
            "CUSA0721",
            "CUSA072111",
            "../../etc",
            "CUSA07/11",
            "",
        ] {
            assert!(!title_id_ok(bad), "{bad}");
        }
    }
}
