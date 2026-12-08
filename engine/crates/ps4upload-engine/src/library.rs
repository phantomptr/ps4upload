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
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::pkg_host::{parse_header, HEADER_NEED};
use crate::{api_err, AppState};

const MAX_FILES: usize = 5000;
const MAX_DEPTH: usize = 6;
const SFO_ID: u32 = 0x1000;
const SFO_MAX: u32 = 64 << 10;

#[derive(Debug, Clone, Serialize, PartialEq)]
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
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut h = vec![0u8; HEADER_NEED];
    f.read_exact(&mut h).map_err(|_| "too short".to_string())?;
    let info = parse_header(&h).ok_or("not a PS4 package")?;
    let be32 = |b: &[u8], o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap());
    let (count, table) = (be32(&h, 0x10), be32(&h, 0x18));
    if count == 0 || count > 100_000 {
        return Err("bad entry table".into());
    }
    f.seek(SeekFrom::Start(table as u64))
        .map_err(|e| e.to_string())?;
    let mut sfo = None;
    let mut e = [0u8; 32];
    for _ in 0..count.min(4096) {
        f.read_exact(&mut e)
            .map_err(|_| "entry table cut short".to_string())?;
        if be32(&e, 0) == SFO_ID {
            sfo = Some((be32(&e, 16), be32(&e, 20)));
            break;
        }
    }
    let (off, len) = sfo.ok_or("no param.sfo")?;
    if len == 0 || len > SFO_MAX {
        return Err("bad param.sfo size".into());
    }
    f.seek(SeekFrom::Start(off as u64))
        .map_err(|e| e.to_string())?;
    let mut b = vec![0u8; len as usize];
    f.read_exact(&mut b)
        .map_err(|_| "param.sfo cut short".to_string())?;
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
    Ok(Package {
        path: path.display().to_string(),
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        size,
        title: get("TITLE"),
        title_id: if get("TITLE_ID").is_empty() {
            info.title_id.clone()
        } else {
            get("TITLE_ID")
        },
        content_id: info.content_id,
        version: if get("APP_VER").is_empty() {
            get("VERSION")
        } else {
            get("APP_VER")
        },
        category,
        kind: kind.into(),
    })
}

fn find_pkgs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            find_pkgs(&p, depth + 1, out);
        } else if ft.is_file() && name.to_ascii_lowercase().ends_with(".pkg") {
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

type Stamp = (u64, u64);
type Parsed = (Stamp, Result<Package, String>);

/// Parsed packages by path, while their size and time are unchanged.
#[derive(Default)]
pub struct LibraryCache {
    by_path: Mutex<HashMap<PathBuf, Parsed>>,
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
pub async fn scan(State(st): State<AppState>, Query(q): Query<ScanQuery>) -> Response {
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
        find_pkgs(&dir2, 0, &mut paths);
        let truncated = paths.len() >= MAX_FILES;
        let mut ok = Vec::new();
        let mut bad = Vec::new();
        for p in paths {
            let stamp = stamp_of(&p).unwrap_or((0, 0));
            let hit = cache
                .by_path
                .lock()
                .unwrap()
                .get(&p)
                .filter(|(s, _)| *s == stamp)
                .map(|(_, r)| r.clone());
            let r = hit.unwrap_or_else(|| {
                let r = read_package(&p);
                cache
                    .by_path
                    .lock()
                    .unwrap()
                    .insert(p.clone(), (stamp, r.clone()));
                r
            });
            match r {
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
    let games = match (crate::need_addr(q.addr), st.client.clone()) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{AddOn, Game};

    fn sfo(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        let mut idx = Vec::new();
        for (k, v) in pairs {
            let ko = keys.len() as u16;
            keys.extend_from_slice(k.as_bytes());
            keys.push(0);
            let off = data.len() as u32;
            let mut val = v.as_bytes().to_vec();
            val.push(0);
            let len = val.len() as u32;
            data.extend_from_slice(&val);
            idx.push((ko, len, off));
        }
        let kt = 20 + 16 * pairs.len();
        let dt = kt + keys.len();
        let mut b = b"\0PSF".to_vec();
        b.extend_from_slice(&0x0101u32.to_le_bytes());
        b.extend_from_slice(&(kt as u32).to_le_bytes());
        b.extend_from_slice(&(dt as u32).to_le_bytes());
        b.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
        for (ko, len, off) in idx {
            b.extend_from_slice(&ko.to_le_bytes());
            b.extend_from_slice(&0x0204u16.to_le_bytes());
            b.extend_from_slice(&len.to_le_bytes());
            b.extend_from_slice(&len.to_le_bytes());
            b.extend_from_slice(&off.to_le_bytes());
        }
        b.extend_from_slice(&keys);
        b.extend_from_slice(&data);
        b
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
            path: String::new(),
            file: String::new(),
            size: 0,
            content_id: cid.into(),
            title_id: tid.into(),
            title: String::new(),
            kind: kind.into(),
            version: ver.into(),
            category: String::new(),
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
