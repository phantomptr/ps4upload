//! The package library on this computer: `GET /api/library/scan?dir=&addr=`.
//!
//! Finds the .pkg files in a folder (and its subfolders), reads each one's header and param.sfo
//! (title, versions, category; two small reads per file, so a network share is fine) and, when a
//! PS4 is given, says how each relates to what is installed there: not installed, installed, an
//! update newer than the installed version, and so on. Read-only; results are kept per file
//! while its size and time are unchanged.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::pkg_host::{parse_header, HEADER_NEED};
use crate::{api_err, AppState};

pub(crate) const MAX_FILES: usize = 5000;
/// Files a scan of a network source walks at most (packages and everything else).
pub(crate) const MAX_WALK: usize = 50_000;
const MAX_DEPTH: usize = 6;
const SFO_ID: u32 = 0x1000;
const SFO_MAX: u32 = 64 << 10;
/// The package's icon0.png entry.
const ICON_ID: u32 = 0x1200;
/// An icon bigger than this is not served.
pub const ICON_MAX: u32 = 4 << 20;
/// An entry whose bytes are encrypted (flags1's top bit): not readable here.
const ENTRY_ENCRYPTED: u32 = 0x8000_0000;
/// Entries read from a package's table at most.
const MAX_ENTRIES: u32 = 4096;

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Package {
    pub path: String,
    pub file: String,
    pub size: u64,
    pub content_id: String,
    pub title_id: String,
    pub title: String,
    /// "game" | "update" | "addon" | "other"
    pub kind: String,
    /// The version this package brings (APP_VER; an update's is its own, e.g. 01.09).
    pub version: String,
    /// param.sfo CATEGORY (gd, gp, ac, ...).
    pub category: String,
    /// param.sfo APP_VER ("" when it has none).
    pub app_ver: String,
    /// param.sfo VERSION: the package's own version ("" when it has none).
    pub pkg_ver: String,
    /// The PS4 system software it needs, from SYSTEM_VER ("5.05"; "" when it does not say).
    pub system_ver: String,
    /// The installer's name for its type: PS4GD, PS4AC, PS4AL, PS4DP ("" for another type).
    pub content_type: String,
    /// It carries an icon (icon0.png) that can be read.
    pub has_icon: bool,
    /// A game folder (`sce_sys/param.sfo` in it) rather than a package: what the Workshop makes a
    /// package of; it is not installed as it is.
    pub folder: bool,
    /// The file is not as long as its header says (a copy that broke off, a part of a split package
    /// alone): it cannot be installed.
    pub incomplete: bool,
    /// When the file last changed (Unix seconds; 0 when it is not known).
    pub modified: u64,
    /// Where the icon is in the file: (offset, size).
    #[serde(skip)]
    pub icon: Option<(u64, u32)>,
}

/// SYSTEM_VER as firmware: 0x05050000 is "5.05", 0x11000000 "11.00"; "" for 0.
pub fn firmware_from_sfo(v: u32) -> String {
    if v == 0 {
        return String::new();
    }
    let major = (v >> 24) & 0xFF;
    let minor = (v >> 16) & 0xFF;
    let major = format!("{major:x}").parse::<u32>().unwrap_or(major);
    format!("{major}.{minor:02x}")
}

/// The string and number values of a param.sfo.
pub fn parse_sfo(b: &[u8]) -> Option<HashMap<String, String>> {
    if b.len() < 20 || &b[..4] != b"\0PSF" {
        return None;
    }
    let le32 =
        |o: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) };
    let le16 =
        |o: usize| -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) };
    let (kt, dt, n) = (le32(8)? as usize, le32(12)? as usize, le32(16)? as usize);
    if n > 512 {
        return None;
    }
    let mut out = HashMap::new();
    for i in 0..n {
        let e = 20 + i * 16;
        let ko = le16(e)? as usize;
        let fmt = le16(e + 2)?;
        let len = le32(e + 4)? as usize;
        let off = le32(e + 12)? as usize;
        let key_start = kt.checked_add(ko)?;
        let key_end = key_start + b.get(key_start..)?.iter().position(|c| *c == 0)?;
        let key = String::from_utf8_lossy(&b[key_start..key_end]).to_string();
        let raw = b.get(dt.checked_add(off)?..dt.checked_add(off)?.checked_add(len)?)?;
        let val = if fmt == 0x0404 && len >= 4 {
            u32::from_le_bytes(raw[..4].try_into().ok()?).to_string()
        } else {
            let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).to_string()
        };
        out.insert(key, val);
    }
    Some(out)
}

/// Reads one package's header and param.sfo.
pub fn read_package(path: &Path) -> Result<Package, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    // A split package (`Game_0.pkg`, `Game_1.pkg`…): read across its parts, its size all of them.
    if let Some(parts) = crate::split_pkg::parts_of(path) {
        let f = crate::split_pkg::SplitFile::new(parts);
        let size = crate::sources::RemoteFile::size(&f);
        let mut read = |off: u64, len: usize| -> Result<Vec<u8>, String> {
            let b = f
                .read_at_blocking(off, len as u64)
                .map_err(|e| e.to_string())?;
            if b.len() < len {
                return Err(CUT_SHORT.to_string());
            }
            Ok(b)
        };
        return package_from(path.display().to_string(), name, size, &mut read);
    }
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut read = |off: u64, len: usize| -> Result<Vec<u8>, String> {
        f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
        let mut b = vec![0u8; len];
        f.read_exact(&mut b).map_err(|_| CUT_SHORT.to_string())?;
        Ok(b)
    };
    package_from(path.display().to_string(), name, size, &mut read)
}

/// What a read past a file's end says.
pub(crate) const CUT_SHORT: &str = "cut short";

/// `what` for a read that came up short, any other failure as it is.
fn short(what: &'static str) -> impl Fn(String) -> String {
    move |e: String| {
        if e == CUT_SHORT {
            what.to_string()
        } else {
            e
        }
    }
}

/// A package's header and param.sfo, read through `read(offset, len)` (exactly `len` bytes or
/// an error): a file on this computer or on a network source.
pub fn package_from(
    path: String,
    file: String,
    size: u64,
    read: &mut dyn FnMut(u64, usize) -> Result<Vec<u8>, String>,
) -> Result<Package, String> {
    let h = read(0, HEADER_NEED).map_err(short("too short"))?;
    let info = parse_header(&h).ok_or("not a PS4 package")?;
    let be32 = |b: &[u8], o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap());
    let (count, table) = (be32(&h, 0x10), be32(&h, 0x18));
    if count == 0 || count > 100_000 {
        return Err("bad entry table".into());
    }
    // The table in one read (at most 4096 entries of 32 bytes).
    let t = read(table as u64, count.min(MAX_ENTRIES) as usize * 32)
        .map_err(short("entry table cut short"))?;
    let mut sfo = None;
    let mut icon = None;
    for e in t.as_chunks::<32>().0 {
        let (id, flags1) = (be32(e, 0), be32(e, 8));
        let (off, len) = (be32(e, 16), be32(e, 20));
        if id == SFO_ID && sfo.is_none() {
            sfo = Some((off, len));
        } else if id == ICON_ID
            && icon.is_none()
            && flags1 & ENTRY_ENCRYPTED == 0
            && len > 8
            && len <= ICON_MAX
            && off as u64 + len as u64 <= size
        {
            icon = Some((off as u64, len));
        }
    }
    let (off, len) = sfo.ok_or("no param.sfo")?;
    if len == 0 || len > SFO_MAX {
        return Err("bad param.sfo size".into());
    }
    let b = read(off as u64, len as usize).map_err(short("param.sfo cut short"))?;
    let s = parse_sfo(&b).ok_or("param.sfo not readable")?;
    let get = |k: &str| s.get(k).cloned().unwrap_or_default();
    let category = get("CATEGORY");
    let kind = if info.patch || category == "gp" {
        "update"
    } else if category.starts_with("gd") {
        "game"
    } else if category == "ac" || info.bgft_type == Some("PS4AC") || info.bgft_type == Some("PS4AL")
    {
        "addon"
    } else {
        "other"
    };
    let app_ver = get("APP_VER");
    let pkg_ver = get("VERSION");
    let incomplete = info.size != size;
    let system_ver = firmware_from_sfo(get("SYSTEM_VER").parse().unwrap_or(0));
    Ok(Package {
        path,
        file,
        size,
        title: get("TITLE"),
        title_id: if get("TITLE_ID").is_empty() {
            info.title_id.clone()
        } else {
            get("TITLE_ID")
        },
        content_id: info.content_id,
        version: if app_ver.is_empty() {
            pkg_ver.clone()
        } else {
            app_ver.clone()
        },
        category,
        kind: kind.into(),
        app_ver,
        pkg_ver,
        system_ver,
        content_type: info.bgft_type.unwrap_or_default().to_string(),
        has_icon: icon.is_some(),
        folder: false,
        incomplete,
        modified: 0,
        icon,
    })
}

/// The package's icon0.png, when it carries one that can be read.
pub fn read_icon(p: &Package) -> Result<Vec<u8>, String> {
    let (off, len) = p.icon.ok_or("this package has no icon")?;
    let mut f = std::fs::File::open(&p.path).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
    let mut b = vec![0u8; len as usize];
    f.read_exact(&mut b)
        .map_err(|_| "the icon is cut short".to_string())?;
    png_only(b)
}

fn png_only(b: Vec<u8>) -> Result<Vec<u8>, String> {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("the icon is not a PNG".into());
    }
    Ok(b)
}

/// [`read_icon`] for a package on a network source.
pub async fn read_remote_icon(p: &Package) -> Result<Vec<u8>, String> {
    let (off, len) = p.icon.ok_or("this package has no icon")?;
    let (file, _) = crate::sources::api::open_file(&p.path)
        .await
        .map_err(|e| e.to_string())?;
    let b = file
        .read_at(off, len as u64)
        .await
        .map_err(|e| e.to_string())?;
    if b.len() != len as usize {
        return Err("the icon is cut short".into());
    }
    png_only(b)
}

/// A package on a saved network source (`remote://<id>/<path>`), read through the cache: read
/// again when its size or time changed. `stamp` is what a walk already said (size, time); without
/// it the source is asked. A failure is not kept: a server that was away for a moment would
/// leave its packages unreadable until the engine starts again.
pub async fn remote_package(
    cache: &std::sync::Arc<LibraryCache>,
    remote: &str,
    stamp: Option<Stamp>,
) -> Result<Package, String> {
    let stamp = match stamp {
        Some(s) => s,
        None => {
            let e = crate::sources::api::stat(remote)
                .await
                .map_err(|e| e.to_string())?;
            if e.is_dir {
                return Err("this is a folder".into());
            }
            (e.size, e.mtime.unwrap_or(0).max(0) as u64)
        }
    };
    let key = PathBuf::from(remote);
    let hit = cache
        .by_path
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(s, _)| *s == stamp)
        .map(|(_, r)| r.clone());
    if let Some(hit) = hit {
        return hit;
    }
    let r = read_remote(remote).await.map(|mut p| {
        p.modified = stamp.1;
        p
    });
    if r.is_ok() {
        cache.keep(&key, stamp, &r);
    }
    r
}

/// Reads a package's header and param.sfo from a network source: the same few small reads as
/// a file here.
async fn read_remote(remote: &str) -> Result<Package, String> {
    let (file, name) = crate::sources::api::open_file(remote)
        .await
        .map_err(|e| e.to_string())?;
    read_file(file, name, remote).await
}

/// A package at an http(s) link: its size from HEAD, its header from a few ranged reads.
pub async fn link_package(url: &str) -> Result<Package, String> {
    let (file, _) = crate::link::open(url).await.map_err(|e| e.to_string())?;
    read_file(file, crate::link::file_name(url), url).await
}

/// A package on a PS4, read through the cache under `key` (read again when `stamp`, its size and
/// time, changed).
pub(crate) async fn console_package(
    cache: &LibraryCache,
    key: &str,
    stamp: Stamp,
    path: &str,
    file: std::sync::Arc<dyn crate::sources::RemoteFile>,
) -> Result<Package, String> {
    let key = PathBuf::from(key);
    let hit = cache
        .by_path
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .filter(|(s, r)| *s == stamp && r.is_ok())
        .map(|(_, r)| r.clone());
    if let Some(hit) = hit {
        return hit;
    }
    let name = path.rsplit('/').next().unwrap_or_default().to_string();
    let r = read_file(file, name, path).await;
    cache.keep(&key, stamp, &r);
    r
}

/// What the first read of a package on a server brings.
const HEAD: u64 = 64 << 10;

async fn read_file(
    file: std::sync::Arc<dyn crate::sources::RemoteFile>,
    name: String,
    remote: &str,
) -> Result<Package, String> {
    let size = file.size();
    let path = remote.to_string();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let fetch = |off: u64, len: u64| {
            handle
                .block_on(file.read_at(off, len))
                .map_err(|e| e.to_string())
        };
        let mut head: Vec<u8> = Vec::new();
        let mut read = |off: u64, len: usize| -> Result<Vec<u8>, String> {
            if off == 0 {
                head = fetch(0, (len as u64).max(HEAD).min(size))?;
            }
            // The entry table sits soon after the header: brought with it, it is one request less.
            let at = usize::try_from(off).unwrap_or(usize::MAX);
            if let Some(b) = head.get(at..at.saturating_add(len)) {
                return Ok(b.to_vec());
            }
            let b = fetch(off, len as u64)?;
            if b.len() != len {
                return Err(CUT_SHORT.to_string());
            }
            Ok(b)
        };
        package_from(path, name, size, &mut read)
    })
    .await
    .map_err(|_| "reading the package stopped".to_string())?
}

/// A package a request names, on this computer or on a saved source.
pub async fn any_package(st: &AppState, raw: &str) -> Result<Package, String> {
    let raw = raw.trim();
    if crate::link::is_link(raw) {
        return link_package(raw).await;
    }
    if crate::sources::path::is_remote(raw) {
        if !raw.to_ascii_lowercase().ends_with(".pkg") {
            return Err("not a .pkg file".into());
        }
        return remote_package(&st.library, raw, None).await;
    }
    if crate::split_pkg::is_later_file(Path::new(raw)) {
        return Err(crate::split_pkg::LATER_PART.into());
    }
    let path = local_pkg(Some(raw)).map_err(|_| "not a .pkg file on this computer".to_string())?;
    let cache = st.library.clone();
    tokio::task::spawn_blocking(move || cached_package(&cache, &path))
        .await
        .map_err(|_| "reading the package stopped".to_string())?
}

/// A .pkg on this computer a request names: an absolute path to a file ending in .pkg (or the first
/// of a counted set, `Game.pkg.001`).
pub fn local_pkg(raw: Option<&str>) -> Result<PathBuf, Box<Response>> {
    let raw = raw.map(str::trim).unwrap_or_default();
    let path = PathBuf::from(raw);
    let is_pkg = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(crate::split_pkg::is_package_name);
    if raw.is_empty() || !path.is_absolute() || !is_pkg {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "path is the full path of a .pkg on this computer",
        )));
    }
    if !path.is_file() {
        return Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{} is not there", path.display()),
        )));
    }
    Ok(path)
}

/// A package read through the cache (read again when its size or time changed, or when it could
/// not be read).
pub fn cached_package(cache: &LibraryCache, p: &Path) -> Result<Package, String> {
    let stamp = stamp_of(p).unwrap_or((0, 0));
    let hit = cache
        .by_path
        .lock()
        .unwrap()
        .get(p)
        .filter(|(s, _)| *s == stamp)
        .map(|(_, r)| r.clone());
    hit.unwrap_or_else(|| {
        let r = read_package(p).map(|mut pkg| {
            pkg.modified = stamp.1;
            pkg
        });
        if r.is_ok() {
            cache.keep(p, stamp, &r);
        }
        r
    })
}

/// Folders a scan could not read, with the system's words. Without them a network drive that goes
/// away in the middle would look like a library with fewer games.
#[derive(Default)]
pub(crate) struct BadDirs(Vec<(PathBuf, String)>);

impl BadDirs {
    /// More are not named: after a drive is gone, every folder on it fails.
    const MAX: usize = 100;

    fn note(&mut self, dir: &Path, e: &std::io::Error) {
        // Nobody can read these, and no game is in them.
        const SYSTEM: [&str; 3] = ["$RECYCLE.BIN", "System Volume Information", "lost+found"];
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        if self.0.len() < Self::MAX
            && !SYSTEM.iter().any(|s| name.eq_ignore_ascii_case(s))
            && !self.0.iter().any(|(d, _)| d == dir)
        {
            self.0.push((dir.to_path_buf(), e.to_string()));
        }
    }

    /// As `unreadable` lists files: `{path, why}`.
    pub(crate) fn rows(self) -> impl Iterator<Item = serde_json::Value> {
        self.0
            .into_iter()
            .map(|(d, why)| json!({ "path": d.display().to_string(), "why": why }))
    }
}

/// What is in `dir`, by name. What cannot be read of it is noted in `bad`.
pub(crate) fn list_dir(dir: &Path, bad: &mut BadDirs) -> Vec<std::fs::DirEntry> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            bad.note(dir, &e);
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    for e in rd {
        match e {
            Ok(e) => entries.push(e),
            Err(e) => bad.note(dir, &e),
        }
    }
    entries.sort_by_key(|e| e.file_name());
    entries
}

/// The .pkg files under `dir` (hidden names skipped), up to [`MAX_FILES`] in all.
pub(crate) fn find_pkgs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, bad: &mut BadDirs) {
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let entries = list_dir(dir, bad);
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            find_pkgs(&p, depth + 1, out, bad);
        } else if ft.is_file() && crate::split_pkg::is_package_name(&name) {
            out.push(p);
            if out.len() >= MAX_FILES {
                return;
            }
        }
    }
}

/// "01.09" vs "01.04": Some(Greater) when `a` is newer.
pub fn cmp_version(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let p = |v: &str| -> Option<(u32, u32)> {
        let (x, y) = v.trim().split_once('.')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    };
    Some(p(a)?.cmp(&p(b)?))
}

/// How a package relates to the PS4: "not_installed", "installed", "newer" (an update newer than
/// what is installed), "older_or_same" (an update the PS4 already has), "needs_game" (an update or
/// add-on whose game is not installed).
pub fn status_on_ps4(p: &Package, games: &[crate::games::Game]) -> &'static str {
    let g = games.iter().find(|g| g.title_id == p.title_id);
    match (p.kind.as_str(), g) {
        ("game", Some(_)) => "installed",
        ("game", None) | ("other", None) => "not_installed",
        ("update", Some(g)) => match cmp_version(&p.version, &g.version) {
            Some(std::cmp::Ordering::Greater) => "newer",
            Some(_) => "older_or_same",
            None => "installed",
        },
        ("addon", Some(g)) => {
            if g.add_ons.iter().any(|a| a.content_id == p.content_id) {
                "installed"
            } else {
                "not_installed"
            }
        }
        (_, None) => "needs_game",
        (_, Some(_)) => "installed",
    }
}

pub type Stamp = (u64, u64);
type Parsed = (Stamp, Result<Package, String>);

/// Parsed packages by path, while their size and time are unchanged.
#[derive(Default)]
pub struct LibraryCache {
    by_path: Mutex<HashMap<PathBuf, Parsed>>,
}

impl LibraryCache {
    /// A package at `p` was read.
    fn knows(&self, p: &Path) -> bool {
        self.by_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(p)
            .is_some_and(|(_, r)| r.is_ok())
    }

    /// A package renamed from `from` to `to`: what was read of it is kept under its new path, so
    /// it is not read again (a rename keeps its size and time).
    pub fn moved(&self, from: &Path, to: &Path) {
        let mut by_path = self.by_path.lock().unwrap_or_else(|e| e.into_inner());
        let Some((stamp, mut r)) = by_path.remove(from) else {
            return;
        };
        if let Ok(p) = r.as_mut() {
            p.path = to.display().to_string();
            let last = to
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            // A `remote://` path's segments are encoded; the file's name is not.
            p.file = if crate::sources::path::is_remote(&p.path) {
                crate::sources::path::decode_rel(&last)
            } else {
                last
            };
        }
        by_path.insert(to.to_path_buf(), (stamp, r));
    }

    fn keep(&self, p: &Path, stamp: Stamp, r: &Result<Package, String>) {
        self.by_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(p.to_path_buf(), (stamp, r.clone()));
    }
}

fn stamp_of(p: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(p).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some((m.len(), t))
}

#[derive(Deserialize)]
pub struct ScanQuery {
    dir: Option<String>,
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/library/scan?dir=<folder on this computer>[&addr=<PS4>]` →
/// `{"dir","packages":[{path, file, size, content_id, title_id, title, kind, version, category,
/// on_ps4?}],"unreadable":[{path, why}],"truncated":bool,"ps4":bool}`.
pub async fn scan(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ScanQuery>,
) -> Response {
    let dir = q.dir.as_deref().unwrap_or_default();
    if let Some(r) = crate::local_fs::shared_folder_refusal(&st, &headers, dir) {
        return r;
    }
    if let Some(remote) = q
        .dir
        .as_deref()
        .map(str::trim)
        .filter(|d| crate::sources::path::is_remote(d))
    {
        return scan_remote(&st, remote, q.addr).await;
    }
    let Some(dir) = q
        .dir
        .map(PathBuf::from)
        .filter(|d| d.is_absolute() && d.is_dir())
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "dir is a folder on this computer",
        );
    };
    let cache = st.library.clone();
    let dir2 = dir.clone();
    let scanned = tokio::task::spawn_blocking(move || {
        let mut paths = Vec::new();
        let mut dirs = BadDirs::default();
        find_pkgs(&dir2, 0, &mut paths, &mut dirs);
        let truncated = paths.len() >= MAX_FILES;
        let mut ok = Vec::new();
        let mut bad: Vec<serde_json::Value> = dirs.rows().collect();
        for p in paths {
            match cached_package(&cache, &p) {
                Ok(pkg) => ok.push(pkg),
                Err(why) => bad.push(json!({ "path": p.display().to_string(), "why": why })),
            }
        }
        (ok, bad, truncated)
    })
    .await;
    let Ok((pkgs, bad, truncated)) = scanned else {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the scan stopped",
        );
    };
    // With a PS4: compare with what is installed there (its games list).
    let games = match (crate::given_addr(q.addr), st.client.clone()) {
        (Some(addr), Some(c)) => crate::games::installed(&st, &c, &addr).await.ok(),
        _ => None,
    };
    let list: Vec<_> = pkgs
        .iter()
        .map(|p| {
            let mut v = serde_json::to_value(p).unwrap_or_default();
            if let Some(g) = &games {
                v["on_ps4"] = json!(status_on_ps4(p, g));
            }
            v
        })
        .collect();
    Json(json!({
        "dir": dir.display().to_string(),
        "packages": list,
        "unreadable": bad,
        "truncated": truncated,
        "ps4": games.is_some(),
    }))
    .into_response()
}

/// [`scan`] of a folder on a saved network source: the same answer, `path`s as `remote://`.
async fn scan_remote(st: &AppState, dir: &str, addr: Option<String>) -> Response {
    let found = match crate::sources::api::walk(dir, MAX_WALK).await {
        Ok(v) => v,
        Err(e) => return crate::sources::api::remote_err(&e),
    };
    let mut pkgs = Vec::new();
    let mut bad: Vec<serde_json::Value> = Vec::new();
    let mut seen = 0;
    for (path, e) in &found {
        if !e.name.to_ascii_lowercase().ends_with(".pkg") || e.name.starts_with('.') {
            continue;
        }
        seen += 1;
        if seen > MAX_FILES {
            break;
        }
        let stamp = (e.size, e.mtime.unwrap_or(0).max(0) as u64);
        match remote_package(&st.library, path, Some(stamp)).await {
            Ok(p) => pkgs.push(p),
            Err(why) => bad.push(json!({ "path": path, "why": why })),
        }
    }
    let truncated = seen > MAX_FILES || found.len() >= MAX_WALK;
    let games = match (crate::given_addr(addr), st.client.clone()) {
        (Some(addr), Some(c)) => crate::games::installed(st, &c, &addr).await.ok(),
        _ => None,
    };
    let list: Vec<_> = pkgs
        .iter()
        .map(|p| {
            let mut v = serde_json::to_value(p).unwrap_or_default();
            if let Some(g) = &games {
                v["on_ps4"] = json!(status_on_ps4(p, g));
            }
            v
        })
        .collect();
    Json(json!({
        "dir": dir,
        "packages": list,
        "unreadable": bad,
        "truncated": truncated,
        "ps4": games.is_some(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct PackageQuery {
    /// The .pkg on this computer: its full path.
    path: Option<String>,
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// Reads a package off the async threads; the error is the answer to send.
async fn package_at(st: &AppState, raw: Option<&str>) -> Result<Package, Box<Response>> {
    if let Some(url) = raw.map(str::trim).filter(|r| crate::link::is_link(r)) {
        let r = link_package(url).await;
        if r.is_ok() {
            // Looked at: its icon may be shown ([`package_icon`]).
            st.library.keep(Path::new(url), (0, 0), &r);
        }
        return r.map_err(|why| Box::new(api_err(StatusCode::BAD_REQUEST, "not_a_package", why)));
    }
    if let Some(remote) = raw
        .map(str::trim)
        .filter(|r| crate::sources::path::is_remote(r))
    {
        return remote_package(&st.library, remote, None)
            .await
            .map_err(|why| Box::new(api_err(StatusCode::BAD_REQUEST, "not_a_package", why)));
    }
    if raw.is_some_and(|r| crate::split_pkg::is_later_file(Path::new(r.trim()))) {
        return Err(Box::new(crate::pkg_host::later_part()));
    }
    let path = local_pkg(raw)?;
    let cache = st.library.clone();
    match tokio::task::spawn_blocking(move || cached_package(&cache, &path)).await {
        Ok(Ok(p)) => Ok(p),
        Ok(Err(why)) => Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            why,
        ))),
        Err(_) => Err(Box::new(api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "reading the package stopped",
        ))),
    }
}

/// `GET /api/library/package?path=<.pkg on this computer>[&addr=<PS4>]` → `{path, file, size,
/// content_id, title_id, title, kind, version, category, app_ver, pkg_ver, system_ver,
/// content_type, has_icon, ps4, on_ps4?, installed_version?}`: what a package is, read from its
/// header and param.sfo. `system_ver` is the PS4 system software it needs ("5.05"; "" when it
/// does not say). With a PS4: how it relates to what is installed there (as in the scan), and the
/// version of its game installed there ("" when the game is not).
pub async fn package(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PackageQuery>,
) -> Response {
    let path = q.path.as_deref().unwrap_or_default();
    if let Some(r) = crate::local_fs::shared_folder_refusal(&st, &headers, path) {
        return r;
    }
    let p = match package_at(&st, q.path.as_deref()).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    let games = match (crate::given_addr(q.addr), st.client.clone()) {
        (Some(addr), Some(c)) => crate::games::installed(&st, &c, &addr).await.ok(),
        _ => None,
    };
    let mut v = serde_json::to_value(&p).unwrap_or_default();
    v["ps4"] = json!(games.is_some());
    if let Some(g) = &games {
        v["on_ps4"] = json!(status_on_ps4(&p, g));
        v["installed_version"] = json!(g
            .iter()
            .find(|g| g.title_id == p.title_id)
            .map(|g| g.version.clone())
            .unwrap_or_default());
    }
    Json(v).into_response()
}

/// `GET /api/library/package/icon?path=<.pkg on this computer>` → the package's icon0.png; 404
/// when it carries none that can be read.
pub async fn package_icon(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PackageQuery>,
) -> Response {
    // The app's window shows icons as pictures, which do not say who asks (net.rs): those only of
    // a package the app looked at already, so that another site's page names none of its own.
    let path = q.path.as_deref().unwrap_or_default().trim();
    if st.library.knows(Path::new(path)) {
        // Read before, by a request that could say who asked.
    } else if crate::net::from_another_site(&headers) {
        return api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "a page on another site may not use this engine",
        );
    } else if let Some(r) = crate::local_fs::shared_folder_refusal(&st, &headers, path) {
        return r;
    }
    let p = match package_at(&st, q.path.as_deref()).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    let read = if crate::sources::path::is_remote(&p.path) {
        Ok(read_remote_icon(&p).await)
    } else {
        tokio::task::spawn_blocking(move || read_icon(&p)).await
    };
    match read {
        Ok(Ok(png)) => (
            [
                (axum::http::header::CONTENT_TYPE, "image/png"),
                (axum::http::header::CACHE_CONTROL, "private, max-age=300"),
            ],
            png,
        )
            .into_response(),
        Ok(Err(why)) => api_err(StatusCode::NOT_FOUND, "not_found", why),
        Err(_) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "reading the icon stopped",
        ),
    }
}

/// Small made-up packages for tests: a real header, an entry table, a param.sfo and an icon, and
/// nothing else (no game files).
#[cfg(test)]
pub(crate) mod fixture {
    use std::path::{Path, PathBuf};

    /// A param.sfo: `text` values as UTF-8, `ints` as 32-bit numbers.
    pub fn sfo_with(text: &[(&str, &str)], ints: &[(&str, u32)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        let mut idx = Vec::new();
        let mut add = |k: &str, fmt: u16, val: Vec<u8>| {
            let ko = keys.len() as u16;
            keys.extend_from_slice(k.as_bytes());
            keys.push(0);
            let off = data.len() as u32;
            let len = val.len() as u32;
            data.extend_from_slice(&val);
            idx.push((ko, fmt, len, off));
        };
        for (k, v) in text {
            let mut val = v.as_bytes().to_vec();
            val.push(0);
            add(k, 0x0204, val);
        }
        for (k, v) in ints {
            add(k, 0x0404, v.to_le_bytes().to_vec());
        }
        let n = idx.len();
        let kt = 20 + 16 * n;
        let dt = kt + keys.len();
        let mut b = b"\0PSF".to_vec();
        b.extend_from_slice(&0x0101u32.to_le_bytes());
        b.extend_from_slice(&(kt as u32).to_le_bytes());
        b.extend_from_slice(&(dt as u32).to_le_bytes());
        b.extend_from_slice(&(n as u32).to_le_bytes());
        for (ko, fmt, len, off) in idx {
            b.extend_from_slice(&ko.to_le_bytes());
            b.extend_from_slice(&fmt.to_le_bytes());
            b.extend_from_slice(&len.to_le_bytes());
            b.extend_from_slice(&len.to_le_bytes());
            b.extend_from_slice(&off.to_le_bytes());
        }
        b.extend_from_slice(&keys);
        b.extend_from_slice(&data);
        b
    }

    pub fn sfo(pairs: &[(&str, &str)]) -> Vec<u8> {
        sfo_with(pairs, &[])
    }

    /// The icon every fixture carries: a PNG signature and a few bytes.
    pub const ICON: &[u8] = b"\x89PNG\r\n\x1a\nfake icon";

    pub struct Pkg<'a> {
        pub content_id: &'a str,
        pub content_type: u32,
        pub flags: u32,
        pub sfo: Vec<u8>,
        pub icon: Option<&'a [u8]>,
        /// The icon entry's flags1 (its top bit: encrypted).
        pub icon_flags: u32,
    }

    impl Default for Pkg<'_> {
        fn default() -> Self {
            Pkg {
                content_id: "UP0102-CUSA33878_00-SLUS007480000000",
                content_type: 0x1A,
                flags: 0x0A00_0000,
                sfo: sfo_with(
                    &[
                        ("TITLE", "Resident Evil 2"),
                        ("TITLE_ID", "CUSA33878"),
                        ("APP_VER", "01.00"),
                        ("VERSION", "01.01"),
                        ("CATEGORY", "gd"),
                    ],
                    &[("SYSTEM_VER", 0x0505_0000)],
                ),
                icon: Some(ICON),
                icon_flags: 0,
            }
        }
    }

    /// The package's bytes: header, entry table at 0x1000, param.sfo at 0x2000, then the icon.
    pub fn bytes(p: &Pkg) -> Vec<u8> {
        let sfo_at = 0x2000usize;
        let icon_at = sfo_at + p.sfo.len().next_multiple_of(16);
        let total = icon_at + p.icon.map_or(0, <[u8]>::len) + 64;
        let mut b = vec![0u8; total];
        b[..4].copy_from_slice(b"\x7fCNT");
        let n: u32 = if p.icon.is_some() { 2 } else { 1 };
        b[0x10..0x14].copy_from_slice(&n.to_be_bytes());
        b[0x18..0x1c].copy_from_slice(&0x1000u32.to_be_bytes());
        b[0x40..0x64].copy_from_slice(p.content_id.as_bytes());
        b[0x74..0x78].copy_from_slice(&p.content_type.to_be_bytes());
        b[0x78..0x7c].copy_from_slice(&p.flags.to_be_bytes());
        b[0x430..0x438].copy_from_slice(&(total as u64).to_be_bytes());
        let mut entry = |i: usize, id: u32, flags1: u32, off: usize, len: usize| {
            let e = 0x1000 + i * 32;
            b[e..e + 4].copy_from_slice(&id.to_be_bytes());
            b[e + 8..e + 12].copy_from_slice(&flags1.to_be_bytes());
            b[e + 16..e + 20].copy_from_slice(&(off as u32).to_be_bytes());
            b[e + 20..e + 24].copy_from_slice(&(len as u32).to_be_bytes());
        };
        entry(0, 0x1000, 0, sfo_at, p.sfo.len());
        if let Some(icon) = p.icon {
            entry(1, 0x1200, p.icon_flags, icon_at, icon.len());
        }
        b[sfo_at..sfo_at + p.sfo.len()].copy_from_slice(&p.sfo);
        if let Some(icon) = p.icon {
            b[icon_at..icon_at + icon.len()].copy_from_slice(icon);
        }
        b
    }

    /// Writes the package as `dir/name` and returns its path.
    pub fn write(dir: &Path, name: &str, p: &Pkg) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes(p)).unwrap();
        path
    }

    /// A fresh, empty folder for one test.
    pub fn temp_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = crate::test_tmp::temp_path(format!(
            "ps4upload-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{self, sfo};
    use super::*;
    use crate::games::{AddOn, Game};

    #[test]
    fn a_package_says_what_it_is() {
        let dir = fixture::temp_dir("details");
        let path = fixture::write(&dir, "re2.pkg", &fixture::Pkg::default());
        let p = read_package(&path).unwrap();
        assert_eq!(p.title, "Resident Evil 2");
        assert_eq!(p.title_id, "CUSA33878");
        assert_eq!(p.content_id, "UP0102-CUSA33878_00-SLUS007480000000");
        assert_eq!(p.kind, "game");
        assert_eq!(p.version, "01.00");
        assert_eq!(p.app_ver, "01.00");
        assert_eq!(p.pkg_ver, "01.01");
        assert_eq!(p.system_ver, "5.05");
        assert_eq!(p.content_type, "PS4GD");
        assert!(p.has_icon);
        assert_eq!(read_icon(&p).unwrap(), fixture::ICON);

        // An update: the patch flag, its own version, no icon.
        let upd = fixture::Pkg {
            flags: 0x0040_0000,
            sfo: fixture::sfo_with(
                &[
                    ("TITLE", "Resident Evil 2"),
                    ("APP_VER", "01.09"),
                    ("CATEGORY", "gp"),
                ],
                &[("SYSTEM_VER", 0x1100_0000)],
            ),
            icon: None,
            ..Default::default()
        };
        let p = read_package(&fixture::write(&dir, "upd.pkg", &upd)).unwrap();
        assert_eq!(p.kind, "update");
        assert_eq!(p.version, "01.09");
        assert_eq!(p.system_ver, "11.00");
        assert_eq!(
            p.title_id, "CUSA33878",
            "from the content id when the sfo has none"
        );
        assert!(!p.has_icon);
        assert!(read_icon(&p).is_err());

        // An add-on with an encrypted icon: the icon is not offered.
        let dlc = fixture::Pkg {
            content_type: 0x1B,
            flags: 0,
            sfo: sfo(&[("TITLE", "Extra costume"), ("CATEGORY", "ac")]),
            icon_flags: 0x8000_0000,
            ..Default::default()
        };
        let p = read_package(&fixture::write(&dir, "dlc.pkg", &dlc)).unwrap();
        assert_eq!(p.kind, "addon");
        assert_eq!(p.content_type, "PS4AC");
        assert_eq!(p.system_ver, "", "no SYSTEM_VER says nothing");
        assert!(!p.has_icon);

        // Whole or not: a copy that broke off, and a split package with and without its last part.
        assert!(!p.incomplete);
        let mut whole = fixture::bytes(&fixture::Pkg::default());
        whole.resize(0x4000, 0);
        whole[0x430..0x438].copy_from_slice(&0x4000u64.to_be_bytes());
        std::fs::write(dir.join("cut.pkg"), &whole[..0x3000]).unwrap();
        assert!(read_package(&dir.join("cut.pkg")).unwrap().incomplete);
        std::fs::write(dir.join("Split_0.pkg"), &whole[..0x2800]).unwrap();
        std::fs::write(dir.join("Split_1.pkg"), &whole[0x2800..0x3000]).unwrap();
        assert!(read_package(&dir.join("Split_0.pkg")).unwrap().incomplete);
        std::fs::write(dir.join("Split_2.pkg"), &whole[0x3000..]).unwrap();
        assert!(!read_package(&dir.join("Split_0.pkg")).unwrap().incomplete);

        // Not a package at all.
        std::fs::write(dir.join("junk.pkg"), b"hello").unwrap();
        assert!(read_package(&dir.join("junk.pkg")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `PS4UPLOAD_REAL_PKG=/path/to/game.pkg cargo test -p ps4upload-engine -- --ignored
    /// a_real_package --nocapture`: reads a real package (only reads it).
    #[test]
    #[ignore = "needs a real package in PS4UPLOAD_REAL_PKG"]
    fn a_real_package() {
        let path = std::env::var("PS4UPLOAD_REAL_PKG").expect("PS4UPLOAD_REAL_PKG");
        let p = read_package(Path::new(&path)).unwrap();
        println!("{}", serde_json::to_string_pretty(&p).unwrap());
        if p.has_icon {
            println!("icon: {} bytes", read_icon(&p).unwrap().len());
        }
        println!(
            "new name: {}",
            crate::pkg_rename::file_name(crate::pkg_rename::DEFAULT_PATTERN, &p)
        );
    }

    /// A package that could not be read once is read again the next time it is asked for.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_read_is_not_kept() {
        let dir = fixture::temp_dir("notkept");
        let bytes = fixture::bytes(&fixture::Pkg::default());
        let path = dir.join("a.pkg");
        let cache = std::sync::Arc::new(LibraryCache::default());
        std::fs::write(&path, vec![0u8; bytes.len()]).unwrap();
        assert!(cached_package(&cache, &path).is_err());
        let first = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, &bytes).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(first)
            .unwrap();
        assert!(cached_package(&cache, &path).is_ok());
        let _ = std::fs::remove_dir_all(&dir);

        // The same for one on a server, whose size and time stay as they were.
        let r = crate::sources::pool::testing::install_global(&[]);
        let id = r
            .store
            .add(
                crate::sources::store::conn("NAS", crate::sources::store::Protocol::Smb),
                crate::sources::store::Secret::None,
            )
            .unwrap()
            .conn
            .id;
        let at = format!("remote://{id}/not-kept/a.pkg");
        let stamp = Some((bytes.len() as u64, 7));
        assert!(remote_package(&cache, &at, stamp).await.is_err());
        crate::sources::pool::testing::install_global(&[("/not-kept/a.pkg", bytes.as_slice())]);
        let p = remote_package(&cache, &at, stamp).await.unwrap();
        assert_eq!((p.title_id.as_str(), p.modified), ("CUSA33878", 7));
    }

    #[test]
    fn firmware_in_words() {
        assert_eq!(firmware_from_sfo(0x0505_0000), "5.05");
        assert_eq!(firmware_from_sfo(0x0900_0000), "9.00");
        assert_eq!(firmware_from_sfo(0x1102_0000), "11.02");
        assert_eq!(firmware_from_sfo(0), "");
    }

    #[test]
    fn only_a_pkg_path_is_taken() {
        let dir = fixture::temp_dir("localpkg");
        let path = fixture::write(&dir, "a.PKG", &fixture::Pkg::default());
        assert!(local_pkg(Some(path.to_str().unwrap())).is_ok());
        assert!(local_pkg(None).is_err());
        assert!(local_pkg(Some("relative/a.pkg")).is_err());
        assert!(local_pkg(Some(dir.join("a.txt").to_str().unwrap())).is_err());
        let gone = local_pkg(Some(dir.join("gone.pkg").to_str().unwrap())).unwrap_err();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sfo_values() {
        let s = parse_sfo(&sfo(&[
            ("TITLE", "Resident Evil 2"),
            ("APP_VER", "01.00"),
            ("CATEGORY", "gd"),
        ]))
        .unwrap();
        assert_eq!(s["TITLE"], "Resident Evil 2");
        assert_eq!(s["APP_VER"], "01.00");
        assert!(parse_sfo(b"nope").is_none());
    }

    #[test]
    fn versions() {
        use std::cmp::Ordering::*;
        assert_eq!(cmp_version("01.09", "01.04"), Some(Greater));
        assert_eq!(cmp_version("01.04", "01.04"), Some(Equal));
        assert_eq!(cmp_version("1.10", "01.9"), Some(Greater));
        assert_eq!(cmp_version("x", "01.00"), None);
    }

    fn pkg(kind: &str, tid: &str, ver: &str, cid: &str) -> Package {
        Package {
            content_id: cid.into(),
            title_id: tid.into(),
            kind: kind.into(),
            version: ver.into(),
            ..Default::default()
        }
    }

    #[test]
    fn on_ps4() {
        let games = vec![Game {
            title_id: "CUSA07211".into(),
            name: "FF7R".into(),
            content_id: String::new(),
            version: "01.03".into(),
            kind: "game".into(),
            category: "gd".into(),
            size: 0,
            installed_at: String::new(),
            location: "internal".into(),
            add_ons: vec![AddOn {
                content_id: "UP-DLC1".into(),
                title: "DLC".into(),
            }],
        }];
        assert_eq!(
            status_on_ps4(&pkg("game", "CUSA07211", "01.00", ""), &games),
            "installed"
        );
        assert_eq!(
            status_on_ps4(&pkg("game", "CUSA00001", "01.00", ""), &games),
            "not_installed"
        );
        assert_eq!(
            status_on_ps4(&pkg("update", "CUSA07211", "01.05", ""), &games),
            "newer"
        );
        assert_eq!(
            status_on_ps4(&pkg("update", "CUSA07211", "01.03", ""), &games),
            "older_or_same"
        );
        assert_eq!(
            status_on_ps4(&pkg("update", "CUSA00001", "01.05", ""), &games),
            "needs_game"
        );
        assert_eq!(
            status_on_ps4(&pkg("addon", "CUSA07211", "", "UP-DLC1"), &games),
            "installed"
        );
        assert_eq!(
            status_on_ps4(&pkg("addon", "CUSA07211", "", "UP-DLC2"), &games),
            "not_installed"
        );
        assert_eq!(
            status_on_ps4(&pkg("addon", "CUSA00001", "", "X"), &games),
            "needs_game"
        );
    }
}
