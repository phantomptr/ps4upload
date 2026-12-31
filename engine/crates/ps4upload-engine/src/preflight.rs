//! Checks before an install: `POST /api/ps4/install/preflight`.
//!
//! For packages on this computer, before they go on the install list: is there room for them on
//! the PS4's internal storage, is its firmware new enough, is the same version (or a newer one)
//! already there, and is the game there for an update or add-on. Only reads: the PS4's status,
//! its free space and its games list (each read once for the whole list). What can't be read is
//! `unknown`, never `ok`.

use std::path::PathBuf;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::games::Game;
use crate::library::{cmp_version, status_on_ps4, Package};
use crate::{api_err, AppState};

/// Where installs go: the internal storage.
const INSTALL_DRIVE: &str = "/user";
/// Packages checked in one request at most.
const MAX_PATHS: usize = 500;

/// What was read from the PS4; `None` where it could not be.
#[derive(Default)]
pub struct Ps4Side {
    /// "9.00".
    pub firmware: Option<String>,
    /// Bytes the installer can use on the internal storage.
    pub free: Option<u64>,
    pub games: Option<Vec<Game>>,
}

/// One check of one package: `ok`, `warn` (the user may still go ahead) or `unknown` (it could
/// not be checked).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Check {
    pub check: &'static str,
    pub state: &'static str,
    /// The facts behind it (`need`/`free`, `required`/`firmware`, `on_ps4`/`installed_version`).
    #[serde(flatten)]
    pub facts: Value,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PreflightItem {
    pub path: String,
    pub file: String,
    /// The package, or null when it could not be read (`why` says why).
    pub package: Option<Package>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// `later_part` when it is a later part of a package, which installs only with its first part.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub reason: &'static str,
    pub checks: Vec<Check>,
    /// Every check is `ok`.
    pub ok: bool,
}

fn check(name: &'static str, state: &'static str, facts: Value) -> Check {
    Check {
        check: name,
        state,
        facts,
    }
}

/// "9.00" → (9, 0).
fn firmware_number(v: &str) -> Option<(u32, u32)> {
    let (a, b) = v.trim().split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The checks of each package, in order. Space is counted for the list as a whole: a package
/// that fits alone but not after the ones before it is `warn`.
pub fn evaluate(
    pkgs: Vec<(PathBuf, Result<Package, String>)>,
    ps4: &Ps4Side,
) -> Vec<PreflightItem> {
    let mut need_so_far: u64 = 0;
    // Games that come in the same list: they install before their updates and add-ons.
    let coming: std::collections::HashSet<String> = pkgs
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok())
        .filter(|p| p.kind == "game" && !p.content_type.is_empty())
        .map(|p| p.title_id.clone())
        .collect();
    let mut out = Vec::new();
    for (path, read) in pkgs {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut item = PreflightItem {
            path: path.display().to_string(),
            file,
            package: None,
            why: String::new(),
            reason: "",
            checks: Vec::new(),
            ok: false,
        };
        let p = match read {
            Ok(p) if p.content_type.is_empty() => {
                item.why = "the PS4's installer doesn't take this kind of package".into();
                item.checks.push(check("package", "warn", json!({})));
                item.package = Some(p);
                out.push(item);
                continue;
            }
            Ok(p) => p,
            Err(why) => {
                if why == crate::split_pkg::LATER_PART {
                    item.reason = "later_part";
                }
                item.why = why;
                item.checks.push(check("package", "warn", json!({})));
                out.push(item);
                continue;
            }
        };
        item.checks.push(check("package", "ok", json!({})));

        // Room on the internal storage, for this package after the ones before it.
        need_so_far = need_so_far.saturating_add(p.size);
        item.checks.push(match ps4.free {
            Some(free) => check(
                "space",
                if need_so_far <= free { "ok" } else { "warn" },
                json!({ "need": p.size, "need_total": need_so_far, "free": free }),
            ),
            None => check(
                "space",
                "unknown",
                json!({ "need": p.size, "need_total": need_so_far }),
            ),
        });

        // The firmware it needs.
        let required = p.system_ver.clone();
        item.checks.push(
            match (
                firmware_number(&required),
                ps4.firmware.as_deref().and_then(firmware_number),
            ) {
                (None, _) => check("firmware", "ok", json!({ "required": "" })),
                (Some(need), Some(have)) => check(
                    "firmware",
                    if have >= need { "ok" } else { "warn" },
                    json!({ "required": required, "firmware": ps4.firmware }),
                ),
                (Some(_), None) => check("firmware", "unknown", json!({ "required": required })),
            },
        );

        // Already there, and the game for an update or add-on.
        match &ps4.games {
            Some(games) => {
                let on_ps4 = status_on_ps4(&p, games);
                let installed_version = games
                    .iter()
                    .find(|g| g.title_id == p.title_id)
                    .map(|g| g.version.clone())
                    .unwrap_or_default();
                let facts = json!({ "on_ps4": on_ps4, "installed_version": installed_version });
                let already = match p.kind.as_str() {
                    "update" => {
                        on_ps4 == "older_or_same"
                            || (on_ps4 == "installed"
                                && cmp_version(&p.version, &installed_version)
                                    == Some(std::cmp::Ordering::Equal))
                    }
                    _ => on_ps4 == "installed",
                };
                item.checks.push(check(
                    "installed",
                    if already { "warn" } else { "ok" },
                    facts.clone(),
                ));
                if matches!(p.kind.as_str(), "update" | "addon") {
                    item.checks.push(check(
                        "base_game",
                        if on_ps4 == "needs_game" && !coming.contains(&p.title_id) {
                            "warn"
                        } else {
                            "ok"
                        },
                        facts,
                    ));
                }
            }
            None => {
                item.checks.push(check("installed", "unknown", json!({})));
                if matches!(p.kind.as_str(), "update" | "addon") {
                    item.checks.push(check("base_game", "unknown", json!({})));
                }
            }
        }
        item.ok = item.checks.iter().all(|c| c.state == "ok");
        item.package = Some(p);
        out.push(item);
    }
    out
}

/// What the PS4 at `addr` says of itself for the checks.
async fn ps4_side(st: &AppState, addr: &str) -> Ps4Side {
    let mut ps4 = Ps4Side::default();
    if let Some(c) = st.client.clone() {
        let (status, space, games) = tokio::join!(
            c.node_status(addr),
            c.fs_freespace(addr, INSTALL_DRIVE),
            crate::games::installed(st, &c, addr),
        );
        ps4.firmware = status.ok().map(|s| s.ps5_kernel).filter(|f| !f.is_empty());
        ps4.free = space.ok().map(|s| s.usable);
        ps4.games = games.ok();
    }
    ps4
}

/// The checks of one package on this computer, as [`preflight`] answers them.
pub(crate) async fn check_one(st: &AppState, addr: &str, path: &str) -> Option<PreflightItem> {
    let read = crate::library::any_package(st, path).await;
    let ps4 = ps4_side(st, addr).await;
    evaluate(vec![(PathBuf::from(path), read)], &ps4).pop()
}

#[derive(Deserialize)]
pub struct PreflightBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The .pkg files on this computer, in the order they would install.
    paths: Option<Vec<String>>,
}

/// `POST /api/ps4/install/preflight {addr, paths:[<.pkg on this computer>]}` → `{firmware, free,
/// need, ok, items:[{path, file, package, why?, reason?, ok, checks:[{check, state, ...}]}]}`: what stands
/// in the way of installing these packages on the PS4, in the order given. Each `check` is
/// `package` (it can be read and installed), `space` (`need`, `need_total` for it and the ones
/// before it, `free` on the internal storage), `firmware` (`required`, `firmware`), `installed`
/// (the same version or a newer one is there: `on_ps4`, `installed_version`) and, for an update or
/// add-on, `base_game` (its game is there, or in the same list). `state` is `ok`, `warn` or `unknown` (the PS4 could
/// not be read). Nothing changes on the PS4 or the computer.
pub async fn preflight(State(st): State<AppState>, Json(b): Json<PreflightBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let paths: Vec<PathBuf> = b
        .paths
        .unwrap_or_default()
        .into_iter()
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    if paths.is_empty() || paths.len() > MAX_PATHS {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("paths lists 1 to {MAX_PATHS} .pkg files on this computer"),
        );
    }
    let mut pkgs = Vec::with_capacity(paths.len());
    for p in paths {
        let r = crate::library::any_package(&st, &p.to_string_lossy()).await;
        pkgs.push((p, r));
    }
    let ps4 = ps4_side(&st, &addr).await;
    let need: u64 = pkgs
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok().map(|p| p.size))
        .sum();
    let items = evaluate(pkgs, &ps4);
    Json(json!({
        "firmware": ps4.firmware,
        "free": ps4.free,
        "need": need,
        "ok": items.iter().all(|i| i.ok),
        "items": items,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::AddOn;
    use crate::library::fixture::{self, sfo_with, Pkg};
    use crate::library::read_package;

    fn game_on_ps4(version: &str, add_ons: Vec<AddOn>) -> Game {
        Game {
            title_id: "CUSA33878".into(),
            name: "Resident Evil 2".into(),
            content_id: String::new(),
            version: version.into(),
            kind: "game".into(),
            category: "gd".into(),
            size: 0,
            installed_at: String::new(),
            location: "internal".into(),
            add_ons,
        }
    }

    fn state(item: &PreflightItem, name: &str) -> &'static str {
        item.checks
            .iter()
            .find(|c| c.check == name)
            .map(|c| c.state)
            .unwrap_or("absent")
    }

    fn update(ver: &str, system: u32) -> Pkg<'static> {
        Pkg {
            flags: 0x0040_0000,
            sfo: sfo_with(
                &[
                    ("TITLE", "Resident Evil 2"),
                    ("APP_VER", ver),
                    ("CATEGORY", "gp"),
                ],
                &[("SYSTEM_VER", system)],
            ),
            ..Default::default()
        }
    }

    #[test]
    fn checks_each_package_against_the_ps4() {
        let dir = fixture::temp_dir("preflight");
        let game = fixture::write(&dir, "game.pkg", &Pkg::default());
        let upd = fixture::write(&dir, "upd.pkg", &update("01.09", 0x0900_0000));
        let new_fw = fixture::write(&dir, "new.pkg", &update("01.10", 0x1100_0000));
        let dlc = fixture::write(
            &dir,
            "dlc.pkg",
            &Pkg {
                content_type: 0x1B,
                flags: 0,
                sfo: sfo_with(&[("TITLE", "Costume"), ("CATEGORY", "ac")], &[]),
                ..Default::default()
            },
        );
        std::fs::write(dir.join("junk.pkg"), b"junk").unwrap();
        let list = |paths: &[&PathBuf]| -> Vec<(PathBuf, Result<Package, String>)> {
            paths
                .iter()
                .map(|p| ((*p).clone(), read_package(p)))
                .collect()
        };
        let size = std::fs::metadata(&game).unwrap().len();

        // Nothing installed, plenty of room, firmware 9.00.
        let ps4 = Ps4Side {
            firmware: Some("9.00".into()),
            free: Some(10 * size),
            games: Some(vec![]),
        };
        let items = evaluate(list(&[&game, &upd, &new_fw, &dlc]), &ps4);
        assert!(items[0].ok, "{:?}", items[0]);
        assert_eq!(
            state(&items[0], "base_game"),
            "absent",
            "a game needs no game"
        );
        assert_eq!(
            state(&items[1], "base_game"),
            "ok",
            "its game is in the same list"
        );
        let alone = evaluate(list(&[&upd]), &ps4);
        assert_eq!(state(&alone[0], "base_game"), "warn");
        assert_eq!(
            state(&items[1], "firmware"),
            "ok",
            "9.00 is enough for 9.00"
        );
        assert_eq!(
            state(&items[2], "firmware"),
            "warn",
            "11.00 is newer than 9.00"
        );
        assert_eq!(items[2].checks[2].facts["required"], "11.00");
        assert_eq!(state(&items[3], "base_game"), "ok");
        let alone = evaluate(list(&[&dlc]), &ps4);
        assert_eq!(state(&alone[0], "base_game"), "warn");
        assert_eq!(
            state(&items[3], "firmware"),
            "ok",
            "no SYSTEM_VER asks nothing"
        );

        // The game there at 01.09, with the add-on: the game, the same update and the add-on are
        // already there; 01.10 is not.
        let ps4 = Ps4Side {
            firmware: Some("11.00".into()),
            free: Some(10 * size),
            games: Some(vec![game_on_ps4(
                "01.09",
                vec![AddOn {
                    content_id: "UP0102-CUSA33878_00-SLUS007480000000".into(),
                    title: "Costume".into(),
                }],
            )]),
        };
        let items = evaluate(list(&[&game, &upd, &new_fw, &dlc]), &ps4);
        assert_eq!(state(&items[0], "installed"), "warn");
        assert_eq!(state(&items[1], "installed"), "warn");
        assert_eq!(state(&items[1], "base_game"), "ok");
        assert!(items[2].ok, "{:?}", items[2]);
        assert_eq!(state(&items[3], "installed"), "warn");

        // Room for two packages, not three; the junk file can't be read.
        let ps4 = Ps4Side {
            firmware: Some("11.00".into()),
            free: Some(2 * size + 1),
            games: Some(vec![]),
        };
        let junk = dir.join("junk.pkg");
        let items = evaluate(list(&[&game, &game, &game, &junk]), &ps4);
        assert_eq!(state(&items[1], "space"), "ok");
        assert_eq!(state(&items[2], "space"), "warn");
        assert_eq!(items[2].checks[1].facts["need_total"], 3 * size);
        assert_eq!(state(&items[3], "package"), "warn");
        assert!(!items[3].why.is_empty() && items[3].package.is_none());

        // The PS4 doesn't answer: nothing is called fine.
        let items = evaluate(list(&[&upd]), &Ps4Side::default());
        for name in ["space", "firmware", "installed", "base_game"] {
            assert_eq!(state(&items[0], name), "unknown", "{name}");
        }
        assert!(!items[0].ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_type_the_installer_does_not_take_is_said() {
        let dir = fixture::temp_dir("preflight-type");
        let odd = fixture::write(
            &dir,
            "odd.pkg",
            &Pkg {
                content_type: 0x99,
                ..Default::default()
            },
        );
        let items = evaluate(vec![(odd.clone(), read_package(&odd))], &Ps4Side::default());
        assert_eq!(state(&items[0], "package"), "warn");
        assert!(items[0].package.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
