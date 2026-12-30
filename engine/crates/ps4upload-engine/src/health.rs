//! A PS4's health: what is broken or left over among its games, and what can be fixed from here.
//!
//! * `GET /api/ps4/health/scan?addr=` → `{findings:[...], checked}`: read only.
//! * `GET /api/ps4/health/junk?addr=` → the leftover files only (a quick look at `/data` and
//!   `/data/pkg`; the cleanup scan walks all of `/data`).
//! * `POST /api/ps4/health/fix {addr, ids}` → scans again, and fixes the findings named that have
//!   a fix.
//!
//! What it finds:
//! * `broken_entry`: a game on the home screen whose folder is on none of the PS4's drives (it
//!   does not start). Fix: `uninstall` takes the entry away (the PS4's own uninstall), unless the
//!   PS4 says the game is on an extended storage drive: that drive may only be unplugged.
//! * `missing_from_home`: a game folder the home screen does not list (after Rebuild Database).
//!   No fix from here (`GET /api/ps4/games/missing` says more).
//! * `orphan_patch`: an update in `/user/patch` for a game that is not installed. Fix:
//!   `uninstall_patch` (the PS4's own uninstall, the update only).
//! * `orphan_addcont`: add-ons in `/user/addcont` for a game that is not installed. No fix from
//!   here: the PS4 keeps them for when the game comes back.
//! * `leftover`: an upload that never finished (`.ava-part`) or a write that was cut off
//!   (`.ps4upload.tmp`) in `/data` or `/data/pkg`, not written to for ten minutes (a newer one may
//!   be going on from this app on another computer), or a speed test's file left in the helper's
//!   `/data/ps4upload/speedtest` for over ten minutes (none while a test runs). Fix: `delete`.
//!
//! Nothing outside what [`crate::path_policy::cleanup_may_delete`] allows is ever deleted.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use ps4upload_ava1::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::walk::{join, list_all};
use crate::{api_err, ava1_err, is_missing, AppState};

/// Where leftovers are looked for (not recursive).
pub const LEFTOVER_DIRS: &[&str] = &["/data", "/data/pkg"];
/// Names that mark a leftover.
pub const LEFTOVER_SUFFIXES: &[&str] = &[".ava-part", ".ps4upload.tmp"];
/// The speed test's folder on the PS4 (the helper's own): what a test that did not end left there.
pub const SPEEDTEST_DIR: &str = crate::net_doctor::PS4_DIR;
/// A speed test's file this new may be one running now: it is kept.
pub const SPEEDTEST_AGE_S: u64 = 10 * 60;

/// Whether an entry last written at `mtime` (Unix seconds, the PS4's clock) is old enough to go
/// at `now` (this computer's clock). One "from the future" means the clocks disagree: its age is
/// not known, and it is kept.
pub fn is_stale(mtime: u64, now: u64, min_age_s: u64) -> bool {
    mtime > 0 && mtime <= now && now - mtime >= min_age_s
}

/// What a leftover's delete may take: what Cleanup may, or a file in the speed test's folder.
pub fn may_delete_leftover(p: &str) -> bool {
    crate::path_policy::cleanup_may_delete(p)
        || (crate::path_policy::under(p, SPEEDTEST_DIR, true) && crate::path_policy::may_delete(p))
}

/// Where the PS4 keeps updates.
const PATCH_ROOTS: [&str; 3] = [
    "/user/patch",
    "/mnt/ext0/user/patch",
    "/mnt/ext1/user/patch",
];
/// How long updates the PS4 was told to remove are watched, all of them together.
const PATCH_GONE_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Finding {
    /// Stable for one state of the PS4: `<kind>:<title or path>`.
    pub id: String,
    pub kind: &'static str,
    /// `warn` (something does not work) or `info` (space, tidiness).
    pub severity: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub message: String,
    /// `uninstall`, `uninstall_patch`, `delete`, or none.
    pub fix: Option<&'static str>,
}

/// What a PS4 has, as the checks need it.
#[derive(Default, Debug)]
pub struct Seen {
    /// Games on the home screen (app.db, category gd: games, not apps).
    pub listed_games: BTreeSet<String>,
    /// The ones the PS4 says are on an extended storage drive.
    pub listed_extended: BTreeSet<String>,
    /// Everything on the home screen (games and apps).
    pub listed_all: BTreeSet<String>,
    /// Game folders on any drive.
    pub app_folders: BTreeSet<String>,
    pub patch_folders: BTreeSet<String>,
    pub addcont_folders: BTreeSet<String>,
    /// `(path, size)` of leftover files and folders.
    pub leftovers: Vec<(String, u64)>,
}

/// The findings for what was seen, in a stable order.
pub fn findings(s: &Seen) -> Vec<Finding> {
    let mut out = Vec::new();
    let installed = |t: &String| s.app_folders.contains(t);
    for t in s.listed_games.iter().filter(|t| !installed(t)) {
        let extended = s.listed_extended.contains(t);
        out.push(Finding {
            id: format!("broken_entry:{t}"),
            kind: "broken_entry",
            severity: "warn",
            title_id: Some(t.clone()),
            path: None,
            size: None,
            message: if extended {
                format!("{t} is on an external drive that is not connected, or its folder there is gone: it will not start")
            } else {
                format!("{t} is on the home screen, but its folder is on none of the drives: it will not start")
            },
            fix: (!extended).then_some("uninstall"),
        });
    }
    for t in s
        .app_folders
        .iter()
        .filter(|t| crate::games::title_id_ok(t) && !s.listed_all.contains(*t))
    {
        out.push(Finding {
            id: format!("missing_from_home:{t}"),
            kind: "missing_from_home",
            severity: "warn",
            title_id: Some(t.clone()),
            path: None,
            size: None,
            message: format!("{t} is installed, but the home screen does not list it"),
            fix: None,
        });
    }
    for t in s
        .patch_folders
        .iter()
        .filter(|t| crate::games::title_id_ok(t) && !installed(t) && !s.listed_all.contains(*t))
    {
        out.push(Finding {
            id: format!("orphan_patch:{t}"),
            kind: "orphan_patch",
            severity: "info",
            title_id: Some(t.clone()),
            path: Some(format!("/user/patch/{t}")),
            size: None,
            message: format!("an update for {t} is installed, but the game is not"),
            fix: Some("uninstall_patch"),
        });
    }
    for t in s
        .addcont_folders
        .iter()
        .filter(|t| crate::games::title_id_ok(t) && !installed(t) && !s.listed_all.contains(*t))
    {
        out.push(Finding {
            id: format!("orphan_addcont:{t}"),
            kind: "orphan_addcont",
            severity: "info",
            title_id: Some(t.clone()),
            path: Some(format!("/user/addcont/{t}")),
            size: None,
            message: format!("add-ons for {t} are installed, but the game is not; the PS4 keeps them for when it comes back"),
            fix: None,
        });
    }
    for (p, size) in &s.leftovers {
        out.push(Finding {
            id: format!("leftover:{p}"),
            kind: "leftover",
            severity: "info",
            title_id: None,
            path: Some(p.clone()),
            size: Some(*size),
            message: format!("{p} is left over from an upload or a write that did not finish"),
            fix: Some("delete"),
        });
    }
    out
}

fn is_leftover(name: &str) -> bool {
    LEFTOVER_SUFFIXES.iter().any(|s| name.ends_with(s))
}

/// The folders in `path`; none when it is not there. Any other failure is one: a listing that did
/// not come back must not read as "no game is installed".
pub(crate) async fn folder_names(
    c: &Client,
    addr: &str,
    path: &str,
) -> Result<BTreeSet<String>, Box<Response>> {
    match list_all(c, addr, path).await {
        Ok(v) => Ok(v
            .into_iter()
            .filter(|e| e.is_dir())
            .map(|e| e.name)
            .collect()),
        Err(e) if is_missing(&e) => Ok(BTreeSet::new()),
        Err(e) => Err(Box::new(ava1_err(&e))),
    }
}

/// The leftovers in [`LEFTOVER_DIRS`], without those this engine's uploads still need and those
/// written to just now, which another engine's may.
pub async fn leftovers(st: &AppState, c: &Client, addr: &str) -> Vec<(String, u64)> {
    use crate::cleanup::{part_is_new, written_lately, PART_AGE_S};
    let dests = crate::cleanup::upload_dests(st, addr);
    let now = crate::cleanup::ps4_now(c, addr).await;
    let mut out = Vec::new();
    for dir in LEFTOVER_DIRS {
        if let Ok(list) = list_all(c, addr, dir).await {
            for e in list.into_iter().filter(|e| is_leftover(&e.name)) {
                let path = join(dir, &e.name);
                if crate::cleanup::in_progress(&path, &dests)
                    || written_lately(e.mtime, now, PART_AGE_S)
                    || (e.is_dir() && part_is_new(c, addr, &path, now, PART_AGE_S).await)
                {
                    continue;
                }
                out.push((path, e.size));
            }
        }
    }
    if !st.speed_tests.running_on(addr) {
        if let Ok(list) = list_all(c, addr, SPEEDTEST_DIR).await {
            for e in list
                .into_iter()
                .filter(|e| is_stale(e.mtime, now, SPEEDTEST_AGE_S))
            {
                out.push((join(SPEEDTEST_DIR, &e.name), e.size));
            }
        }
    }
    out
}

async fn look(st: &AppState, c: &Client, addr: &str) -> Result<Seen, Box<Response>> {
    let games = crate::games::installed(st, c, addr).await?;
    let mut s = Seen {
        listed_games: games
            .iter()
            .filter(|g| g.kind == "game" && (g.category.is_empty() || g.category.starts_with("gd")))
            .map(|g| g.title_id.clone())
            .collect(),
        listed_extended: games
            .iter()
            .filter(|g| g.location == "extended")
            .map(|g| g.title_id.clone())
            .collect(),
        listed_all: games.iter().map(|g| g.title_id.clone()).collect(),
        ..Seen::default()
    };
    for (root, _) in crate::missing_games::APP_ROOTS {
        s.app_folders.extend(folder_names(c, addr, root).await?);
    }
    for root in PATCH_ROOTS {
        s.patch_folders.extend(folder_names(c, addr, root).await?);
    }
    for root in [
        "/user/addcont",
        "/mnt/ext0/user/addcont",
        "/mnt/ext1/user/addcont",
    ] {
        s.addcont_folders.extend(folder_names(c, addr, root).await?);
    }
    s.leftovers = leftovers(st, c, addr).await;
    Ok(s)
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `GET /api/ps4/health/scan?addr=` — `{findings:[{id, kind, severity, title_id?, path?, size?,
/// message, fix}], checked:{games, game_folders, patches, addons}}`.
pub async fn scan(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let s = match look(&st, &c, &addr).await {
        Ok(s) => s,
        Err(r) => return *r,
    };
    Json(json!({
        "findings": findings(&s),
        "checked": {
            "games": s.listed_all.len(),
            "game_folders": s.app_folders.len(),
            "patches": s.patch_folders.len(),
            "addons": s.addcont_folders.len(),
        },
    }))
    .into_response()
}

/// `GET /api/ps4/health/junk?addr=` — `{findings:[...leftovers], total_bytes}`.
pub async fn junk(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, q.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let s = Seen {
        leftovers: leftovers(&st, &c, &addr).await,
        ..Seen::default()
    };
    let total: u64 = s.leftovers.iter().map(|(_, n)| n).sum();
    Json(json!({ "findings": findings(&s), "total_bytes": total })).into_response()
}

#[derive(Deserialize)]
pub struct FixBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The findings to fix, by `id`.
    #[serde(default)]
    pub ids: Vec<String>,
}

/// Whether the PS4 still has an update of `title`; an error when it doesn't say.
async fn has_patch(c: &Client, addr: &str, title: &str) -> Result<bool, ava1::Ava1Error> {
    for root in PATCH_ROOTS {
        match c.fs_stat(addr, &join(root, title)).await {
            Ok(_) => return Ok(true),
            Err(e) if is_missing(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// The `reason` of an error answer a route would give; `refused` when it has none.
async fn reason_of(r: Response) -> String {
    axum::body::to_bytes(r.into_body(), 64 * 1024)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("reason")?.as_str().map(String::from))
        .unwrap_or_else(|| "refused".into())
}

/// `POST /api/ps4/health/fix {addr, ids}` — `{results:[{id, ok, fix?, job?, error?}]}`. Scans
/// again first: an id that is no longer found is `not_found`, one with no fix `no_fix`. An update
/// the PS4 took the removal of and still has half a minute later is `still_there`; when the PS4
/// doesn't say whether it has it, why not.
pub async fn fix(State(st): State<AppState>, Json(b): Json<FixBody>) -> Response {
    let (c, addr) = match crate::api::client_and_addr_pub(&st, b.addr) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if b.ids.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "ids: the findings to fix",
        );
    }
    let s = match look(&st, &c, &addr).await {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let now = findings(&s);
    let mut results = Vec::new();
    // The updates the PS4 said it removes: `(place in results, title)`.
    let mut patches: Vec<(usize, String)> = Vec::new();
    for id in &b.ids {
        let Some(f) = now.iter().find(|f| &f.id == id) else {
            results.push(json!({ "id": id, "ok": false, "error": "not_found" }));
            continue;
        };
        let r = match (f.fix, &f.title_id, &f.path) {
            (Some(how @ ("uninstall" | "uninstall_patch")), Some(t), _) => {
                let what = if how == "uninstall" { "game" } else { "patch" };
                let mut ask = json!({ "op": "uninstall", "title_id": t, "what": what });
                if what == "game" {
                    // Its files are on no drive: the helper is not to refuse it as not installed.
                    ask["gone"] = "1".into();
                }
                match crate::api::text_call_value(
                    &st,
                    Some(addr.clone()),
                    gen::METHOD_PKG_INSTALL,
                    ask,
                )
                .await
                {
                    Ok(_) => {
                        if what == "patch" {
                            patches.push((results.len(), t.clone()));
                        }
                        json!({ "id": id, "ok": true, "fix": how })
                    }
                    Err(r) => {
                        json!({ "id": id, "ok": false, "fix": how, "error": reason_of(*r).await })
                    }
                }
            }
            (Some("delete"), _, Some(p)) if may_delete_leftover(p) => {
                let args = json!({ "path": p }).to_string();
                match c.job_run(&addr, gen::JOB_OP_DELETE, args.as_bytes()).await {
                    Ok(job) => {
                        json!({ "id": id, "ok": true, "fix": "delete", "job": ava1::hex::encode(&job) })
                    }
                    Err(e) => {
                        json!({ "id": id, "ok": false, "fix": "delete", "error": ps4upload_ava1::classify(&e).reason })
                    }
                }
            }
            (Some("delete"), _, _) => {
                json!({ "id": id, "ok": false, "fix": "delete", "error": "not_allowed" })
            }
            _ => json!({ "id": id, "ok": false, "error": "no_fix" }),
        };
        ps4upload_core::clog!(Info, "health", "fix {id} on {addr}: {r}");
        results.push(r);
    }
    // The PS4 can answer yes to the removal of an update and never do it.
    let until = std::time::Instant::now() + PATCH_GONE_WAIT;
    // Why the last look at one said nothing, by its place in `results`.
    let mut unsaid = std::collections::HashMap::new();
    while !patches.is_empty() {
        let mut left = Vec::new();
        unsaid.clear();
        for (at, t) in patches {
            match has_patch(&c, &addr, &t).await {
                Ok(false) => {}
                Ok(true) => left.push((at, t)),
                Err(e) => {
                    unsaid.insert(at, ps4upload_ava1::classify(&e).reason);
                    left.push((at, t));
                }
            }
        }
        patches = left;
        if patches.is_empty() || std::time::Instant::now() >= until {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    for (at, t) in patches {
        ps4upload_core::clog!(
            Warn,
            "health",
            "the update of {t} on {addr} after its removal: {}",
            unsaid
                .get(&at)
                .map_or("still there".to_string(), |why| format!(
                    "not known ({why})"
                ))
        );
        results[at]["ok"] = false.into();
        results[at]["error"] = match unsaid.get(&at) {
            Some(why) => why.to_string().into(),
            None => "still_there".into(),
        };
    }
    Json(json!({ "results": results })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_speed_test_file_that_sat_long_enough_goes() {
        let now = 1_000_000;
        assert!(is_stale(now - SPEEDTEST_AGE_S, now, SPEEDTEST_AGE_S));
        assert!(!is_stale(now - 5, now, SPEEDTEST_AGE_S));
        // No time, or a time ahead of this computer's: its age is not known.
        assert!(!is_stale(0, now, 60));
        assert!(!is_stale(now + 5, now, 60));
    }

    #[test]
    fn a_leftover_delete_stays_in_its_folders() {
        assert!(may_delete_leftover("/data/a.pkg.ava-part"));
        assert!(may_delete_leftover(
            "/data/ps4upload/speedtest/ps4upload-speedtest.bin"
        ));
        for no in [
            "/data/ps4upload/speedtest",
            "/data/ps4upload/ava/key",
            "/data/ps4upload/backups/x",
            "/data/ps4upload/speedtest/../ava",
            "/user/app/CUSA00001",
        ] {
            assert!(!may_delete_leftover(no), "{no}");
        }
    }

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_kind_is_found_once_and_only_when_it_applies() {
        let s = Seen {
            listed_games: set(&["CUSA00001", "CUSA00002"]),
            listed_extended: set(&["CUSA00001"]),
            listed_all: set(&["CUSA00001", "CUSA00002", "NPXS20001"]),
            app_folders: set(&["CUSA00001", "CUSA00003", "notatitle"]),
            patch_folders: set(&["CUSA00001", "CUSA00004", "CUSA00002"]),
            addcont_folders: set(&["CUSA00005", "CUSA00003"]),
            leftovers: vec![("/data/a.pkg.ava-part".into(), 10)],
        };
        let ids: Vec<String> = findings(&s).into_iter().map(|f| f.id).collect();
        assert_eq!(
            ids,
            [
                // On the home screen, no folder.
                "broken_entry:CUSA00002",
                // A folder the home screen does not list.
                "missing_from_home:CUSA00003",
                // An update with no game (CUSA00002's game is listed: broken, not orphaned).
                "orphan_patch:CUSA00004",
                "orphan_addcont:CUSA00005",
                "leftover:/data/a.pkg.ava-part",
            ]
        );
    }

    #[test]
    fn a_game_on_an_unplugged_drive_is_never_uninstalled() {
        let s = Seen {
            listed_games: set(&["CUSA00001", "CUSA00002"]),
            listed_extended: set(&["CUSA00002"]),
            ..Seen::default()
        };
        let fixes: Vec<_> = findings(&s).into_iter().map(|f| f.fix).collect();
        assert_eq!(fixes, [Some("uninstall"), None]);
    }

    #[test]
    fn leftovers_are_known_by_their_names() {
        assert!(is_leftover("game.pkg.ava-part"));
        assert!(is_leftover("x.ps4upload.tmp"));
        assert!(!is_leftover("game.pkg"));
    }
}
