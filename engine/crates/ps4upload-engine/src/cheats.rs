//! Cheats and patches for GoldHEN: `GET /api/ps4/cheats` and `POST /api/ps4/cheats/add`.
//!
//! GoldHEN reads cheat files from `/data/GoldHEN/cheats/{json,shn,mc4}/<TITLE>_<VERSION>[_n].<ext>`
//! (for example CUSA00004_01.07.json) and game patches from `/data/GoldHEN/patches/xml/<TITLE>.xml`;
//! its own in-game menu turns them on. nexHEN reads the same cheat files, by the same names, all
//! in one folder: `/data/nexHEN/cheats/<TITLE>_<VERSION>.<ext>` (its daemon/source/cheats.cpp); it
//! has no patch files. With a `/data/nexHEN` folder on the PS4 a cheat goes to both places, and
//! the list shows both. The app only puts files there and says which installed games have them,
//! for the version that is installed (a cheat file is for one game version).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const ROOT: &str = "/data/GoldHEN";
/// nexHEN's own folder, and where it reads cheat files (all formats in one folder).
pub const NEXHEN_ROOT: &str = "/data/nexHEN";
pub const NEXHEN_CHEATS: &str = "/data/nexHEN/cheats";
pub const FORMATS: [&str; 3] = ["json", "shn", "mc4"];

/// What a cheat or patch file name says.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileName {
    pub title_id: String,
    /// "01.07" for a cheat file; None for a patch file (all versions in one).
    pub version: Option<String>,
    /// "json" | "shn" | "mc4" | "xml" (patch)
    pub format: String,
}

/// Parses `CUSA00004_01.07.json`, `CUSA00004_01.07_2.shn` or `CUSA02557.xml`.
pub fn parse_name(name: &str) -> Option<FileName> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    if ext == "xml" {
        return crate::games::title_id_ok(stem).then(|| FileName {
            title_id: stem.to_string(),
            version: None,
            format: "xml".into(),
        });
    }
    if !FORMATS.contains(&ext.as_str()) {
        return None;
    }
    let (tid, rest) = stem.split_once('_')?;
    if !crate::games::title_id_ok(tid) {
        return None;
    }
    // "01.07" or "01.07_2", and nothing after it: only the second part was looked at, so
    // `CUSA00004_01.07_2_/../../x.json` passed as a cheat file's name. A download then asked the
    // repository's server for that path and wrote the answer under it on this computer (on
    // Windows, where `..` needs no folder to be there, anywhere).
    let mut parts = rest.split('_');
    let ver = parts.next()?;
    let ok = parts
        .next()
        .is_none_or(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && parts.next().is_none();
    let b = ver.as_bytes();
    if !ok
        || b.len() != 5
        || b[2] != b'.'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
    {
        return None;
    }
    Some(FileName {
        title_id: tid.to_string(),
        version: Some(ver.to_string()),
        format: ext,
    })
}

/// Where GoldHEN looks for a file of this kind.
pub fn folder_for(f: &FileName) -> String {
    if f.format == "xml" {
        format!("{ROOT}/patches/xml")
    } else {
        format!("{ROOT}/cheats/{}", f.format)
    }
}

/// The names in a PS4 folder; none when it is not there. Any other failure is one: a list that did
/// not come back must not read as "no cheat files".
pub(crate) async fn names_in(
    c: &Client,
    addr: &str,
    dir: &str,
) -> Result<Vec<String>, ava1::Ava1Error> {
    match crate::walk::list_all(c, addr, dir).await {
        Ok(l) => Ok(l.into_iter().map(|e| e.name).collect()),
        Err(e) if crate::is_missing(&e) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
pub struct CheatsQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/cheats?addr=` → `{"goldhen":bool,"games":[{title_id, name, version, cheats:[{file,
/// format, version, matches}], patch:bool}]}` for installed games that have a cheat or patch file.
/// `matches`: the cheat file is for the installed version.
pub async fn list(State(st): State<AppState>, Query(q): Query<CheatsQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    // No GoldHEN or nexHEN folder: nothing to show (the helper answering is checked by the games
    // list).
    let goldhen = c.fs_stat(&addr, ROOT).await.is_ok();
    let nexhen = c.fs_stat(&addr, NEXHEN_ROOT).await.is_ok();
    if !goldhen && !nexhen {
        if let Err(e) = c.fs_stat(&addr, "/data").await {
            return ava1_err(&e);
        }
        return Json(json!({ "goldhen": false, "nexhen": false, "games": [] })).into_response();
    }
    // The installed games, from the games list (its cache when fresh).
    let games = match crate::games::installed(&st, &c, &addr).await {
        Ok(g) => g,
        Err(r) => return *r,
    };
    let mut files: Vec<(FileName, String)> = Vec::new();
    for f in FORMATS {
        let names = match names_in(&c, &addr, &format!("{ROOT}/cheats/{f}")).await {
            Ok(n) => n,
            Err(e) => return ava1_err(&e),
        };
        for n in names {
            if let Some(p) = parse_name(&n) {
                files.push((p, n));
            }
        }
    }
    // nexHEN's own folder: the same names; one shown once when both have it.
    let names = match names_in(&c, &addr, NEXHEN_CHEATS).await {
        Ok(n) => n,
        Err(e) => return ava1_err(&e),
    };
    for n in names {
        if files.iter().any(|(_, have)| *have == n) {
            continue;
        }
        if let Some(p) = parse_name(&n).filter(|p| p.format != "xml") {
            files.push((p, n));
        }
    }
    let mut patches = std::collections::HashSet::new();
    let names = match names_in(&c, &addr, &format!("{ROOT}/patches/xml")).await {
        Ok(n) => n,
        Err(e) => return ava1_err(&e),
    };
    for n in names {
        if let Some(p) = parse_name(&n) {
            patches.insert(p.title_id);
        }
    }
    let mut out = Vec::new();
    for g in games.iter() {
        let cheats: Vec<_> = files
            .iter()
            .filter(|(p, _)| p.title_id == g.title_id)
            .map(|(p, n)| {
                json!({
                    "file": n,
                    "format": p.format,
                    "version": p.version,
                    "matches": p.version.as_deref() == Some(g.version.as_str()),
                })
            })
            .collect();
        let patch = patches.contains(&g.title_id);
        if cheats.is_empty() && !patch {
            continue;
        }
        out.push(json!({
            "title_id": g.title_id,
            "name": g.name,
            "version": g.version,
            "cheats": cheats,
            "patch": patch,
        }));
    }
    Json(json!({ "goldhen": goldhen, "nexhen": nexhen, "games": out })).into_response()
}

#[derive(Deserialize)]
pub struct AddBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// A cheat (.json/.shn/.mc4) or patch (.xml) file on this computer, named as GoldHEN expects.
    src: Option<String>,
}

/// `POST /api/ps4/cheats/add {addr, src}` → `{"id":"t3","dest":"/data/GoldHEN/cheats/json",
/// "title_id","version","format"}`: queues the upload (follow it in `/api/transfers`). A file
/// whose name GoldHEN would not read is refused (400 `bad_name`).
pub async fn add(State(st): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(src) = b
        .src
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
    else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "src is a file on this computer",
        );
    };
    queue(&st, addr, src).await
}

#[derive(Deserialize)]
pub struct RemoveBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
    /// Only this file; left out, every cheat file of the game.
    file: Option<String>,
}

/// `POST /api/ps4/cheats/remove {addr, title_id, file?}` → `{ok, removed:[paths]}`: deletes a
/// game's cheat files (each place they are in), or only `file`; the switches of its other files
/// stay as they are. A patch goes only when named. 409 `cheats_on`, and nothing is deleted, while
/// one of their cheats is on in the running game: switch it off first, or close the game.
pub async fn remove(State(st): State<AppState>, Json(b): Json<RemoveBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "title_id is like CUSA12345",
        );
    }
    let only = b.file.filter(|f| !f.is_empty());
    let of_this_game = |n: &str| {
        parse_name(n).is_some_and(|p| {
            p.title_id == tid
                && match only.as_deref() {
                    Some(f) => f == n,
                    None => p.format != "xml",
                }
        })
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    if let Err(e) = c.fs_stat(&addr, "/data").await {
        return ava1_err(&e);
    }
    // Nothing is switched on from a file while it goes.
    let _turn = st.cheats_live.my_turn().await;
    match crate::cheats_live::on_in_game(&st, &c, &addr, &tid, only.as_deref()).await {
        Ok(false) => {}
        Ok(true) => {
            return api_err(
                StatusCode::CONFLICT,
                "cheats_on",
                format!(
                    "Cheats of {} are on. Switch them off first, or close the game.",
                    only.as_deref().unwrap_or(&tid)
                ),
            )
        }
        Err(r) => return *r,
    }
    let mut dirs: Vec<String> = FORMATS
        .iter()
        .map(|f| format!("{ROOT}/cheats/{f}"))
        .collect();
    dirs.push(NEXHEN_CHEATS.to_string());
    dirs.push(format!("{ROOT}/patches/xml"));
    let mut removed = Vec::new();
    for dir in dirs {
        let names = match names_in(&c, &addr, &dir).await {
            Ok(n) => n,
            Err(e) => return ava1_err(&e),
        };
        for n in names {
            if !of_this_game(&n) {
                continue;
            }
            let path = format!("{dir}/{n}");
            if let Err(e) = crate::remove_helper::delete(&c, &addr, &path).await {
                return api_err(
                    StatusCode::BAD_GATEWAY,
                    "refused",
                    format!("{path} was not deleted: {e}"),
                );
            }
            removed.push(path);
        }
    }
    ps4upload_core::clog!(Info, "cheats", "removed {} file(s) of {tid}", removed.len());
    if removed.is_empty() {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "this game has no such cheat file on the PS4",
        );
    }
    let gone: Vec<&str> = removed
        .iter()
        .filter_map(|p| p.rsplit('/').next())
        .collect();
    if let Err(e) = st.cheats_live.forget(&addr, &tid, &gone) {
        ps4upload_core::clog!(Warn, "cheats", "{tid}: the switches were not saved: {e}");
    }
    Json(json!({ "ok": true, "removed": removed })).into_response()
}

/// Queues the upload of the cheat or patch file `src` (on this computer) to where GoldHEN reads
/// it: what `add` answers. The cheat repositories' downloads come through here too.
pub async fn queue(st: &AppState, addr: String, src: std::path::PathBuf) -> Response {
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let Some(f) = parse_name(&name) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_name",
            "GoldHEN reads cheat files named like CUSA00004_01.07.json (.shn, .mc4) and patches like CUSA00004.xml",
        );
    };
    if std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0) > 8 << 20 {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a cheat or patch file is small: this one is over 8 MB",
        );
    }
    let dest = folder_for(&f);
    // nexHEN reads cheats (not patches) from its own folder: a copy there too when it is set up.
    let also = if f.format != "xml" && c.fs_stat(&addr, NEXHEN_ROOT).await.is_ok() {
        let _ = c.fs_mkdir(&addr, NEXHEN_CHEATS).await;
        st.transfers
            .add(
                Arc::clone(&c),
                addr.clone(),
                src.clone(),
                NEXHEN_CHEATS.to_string(),
            )
            .ok()
    } else {
        None
    };
    match st.transfers.add(Arc::clone(&c), addr, src, dest.clone()) {
        Ok(id) => {
            ps4upload_core::clog!(Info, "cheats", "add {name} -> {dest}");
            Json(json!({
                "id": id,
                "dest": dest,
                "nexhen_id": also,
                "nexhen_dest": also.as_ref().map(|_| NEXHEN_CHEATS),
                "title_id": f.title_id,
                "version": f.version,
                "format": f.format,
            }))
            .into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is not there holds nothing; one that could not be listed is an error, not a
    /// game without cheats.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_list_that_did_not_come_back_is_not_an_empty_one() {
        use ps4upload_ava1::gen;
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/data/GoldHEN/cheats/json/CUSA00004_01.07.json", vec![1]);
        let (c, addr) = (node.client.clone(), node.console());
        let dir = format!("{ROOT}/cheats/json");
        node.refuse(gen::METHOD_FS_LIST, 1, gen::ERR_BUSY);
        assert!(names_in(&c, &addr, &dir).await.is_err());
        let names = names_in(&c, &addr, &dir).await.unwrap();
        assert_eq!(names, ["CUSA00004_01.07.json"]);
        assert!(names_in(&c, &addr, NEXHEN_CHEATS).await.unwrap().is_empty());
    }

    #[test]
    fn names() {
        let p = parse_name("CUSA00004_01.07.json").unwrap();
        assert_eq!(
            (p.title_id.as_str(), p.version.as_deref(), p.format.as_str()),
            ("CUSA00004", Some("01.07"), "json")
        );
        assert_eq!(
            parse_name("CUSA00004_01.07_2.shn")
                .unwrap()
                .version
                .as_deref(),
            Some("01.07")
        );
        assert_eq!(parse_name("CUSA02557.xml").unwrap().format, "xml");
        assert_eq!(parse_name("CUSA02557.XML").unwrap().format, "xml");
        for bad in [
            "CUSA00004.json",
            "CUSA00004_1.07.json",
            "CUSA00004_01.07.txt",
            "cusa00004_01.07.json",
            "CUSA00004_01.07_.json",
            "CUSA00004_01.07_x.json",
            "../CUSA00004.xml",
            "CUSA0000_01.07.mc4",
            // Nothing after the number: never a path.
            "CUSA00004_01.07_2_/../../x.json",
            "CUSA00004_01.07_2_\\..\\..\\x.json",
            "CUSA00004_01.07_2_3.json",
            "CUSA00004_01.07_2_.json",
            "CUSA00004_01.07/../x.json",
        ] {
            assert!(parse_name(bad).is_none(), "{bad}");
        }
        assert_eq!(
            folder_for(&parse_name("CUSA00004_01.07.mc4").unwrap()),
            "/data/GoldHEN/cheats/mc4"
        );
        assert_eq!(
            folder_for(&parse_name("CUSA00004.xml").unwrap()),
            "/data/GoldHEN/patches/xml"
        );
    }
}
