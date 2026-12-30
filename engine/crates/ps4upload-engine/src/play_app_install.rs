//! PS4Upload's own PS4 apps, from PS4Upload: install, update, remove and open them through
//! PS4Upload's own package install. Two apps, the same way ([`ConsoleApp`]):
//! * PS4Upload Play (title `FAKE99264`), routes under `/api/play/app/`;
//! * PS4Upload Minion (title `FAKE99266`), routes under `/api/minion/app/`: a tiny app that shows
//!   Minion in a window of its own: the helper's own pages on the PS4, else this
//!   computer's (apps/minion, minion/app_file.rs).
//!
//! Each ships as a PS4 package with each release (`PS4Upload-Play-<version>-ps4.pkg`,
//! `Minion-FAKE99266-<version>.pkg`, the same version as this engine). Installing it is a
//! Stream & install of that package (`POST /api/ps4/install/stream`, pkg_host.rs): from the
//! release's link, which the PS4 downloads itself, or from a local package when the app's variable
//! names one (`PS4UPLOAD_PLAY_PKG`, `PS4UPLOAD_MINION_PKG`: a local build, `make -C apps/play ps4`
//! or `make -C apps/minion ps4`), which this computer serves to the PS4. The PS4 takes no whole
//! app over an installed one, so an update uninstalls the old one first. Remove is the PS4's
//! uninstall (`POST /api/ps4/uninstall`); the app's files in its data folder
//! (`/data/ps4upload-play`, `/data/ps4upload-minion`) stay unless `delete_data`. Open is the PS4's
//! app launch (`POST /api/ps4/apps/launch`, experimental and off until the owner turns it on, as
//! for every game).
//!
//! The installed version is the games list's (`GET /api/ps4/games`, app.db: `APP_VER`); the
//! package's is VERSION in its PS4 form, `NN.NN`: major x 10 + minor, then the patch (`0.0.3` is
//! `00.03`; from 14.0.0 on see [`app_ver`]), as `apps/play/tools/ps4-build.sh` writes it. Both are
//! compared as text.
//!
//! Routes (host only, as the rest of the host API), `<app>` is `play` or `minion`:
//! * `GET /api/<app>/app/installed?addr=` -> `{title_id, bundled, installed, action}`. `bundled`:
//!   `{version, app_ver, src, local}` (null with `bundled_missing: "no_ps4_form"` for a version
//!   with no PS4 form); `installed`: `{version, name, location}` or null; `action`: `install`,
//!   `update`, `none`, `newer_installed` or `unavailable`.
//! * `POST /api/<app>/app/install {addr, replace?}`: the install route's answer (`task`, ...).
//!   409 `not_newer` when the same or a newer version is installed (without `replace`).
//! * `POST /api/<app>/app/remove {addr, delete_data?, confirm_friends?}`.
//! * `POST /api/<app>/app/open {addr, confirm_friends?}`.
//!
//! Opening an app ends the game friends are playing in Play Together, so `open` asks first while
//! friends are in (409 `friends_playing`, together_guard.rs); `remove` too, when the app is the
//! one running. Errors are `{error, reason}`.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, missing_addr, need_addr, AppState};

/// One of PS4Upload's PS4 apps.
pub(crate) struct ConsoleApp {
    /// What people read ("PS4Upload Play").
    pub name: &'static str,
    /// The PS4 build's title id (its build script's `title_id=`).
    pub title_id: &'static str,
    /// A local package to install instead of the release's (a path on this computer, or a link).
    pub pkg_env: &'static str,
    /// Where the app keeps its files on the PS4.
    pub data_dir: &'static str,
    /// The release file's name, `{v}` for the version. Only Play's says "PS4" (publish.yml).
    pub asset: &'static str,
    /// Its `installed` route, which the install queue asks before an update.
    pub installed_route: &'static str,
}

/// PS4Upload Play (apps/play/tools/ps4-build.sh).
pub(crate) const PLAY: ConsoleApp = ConsoleApp {
    name: "PS4Upload Play",
    title_id: "FAKE99264",
    pkg_env: "PS4UPLOAD_PLAY_PKG",
    data_dir: "/data/ps4upload-play",
    asset: "PS4Upload-Play-{v}-ps4.pkg",
    installed_route: "/api/play/app/installed",
};

/// PS4Upload Minion, the app that shows Minion in its own window (apps/minion/tools/build.sh).
pub(crate) const MINION: ConsoleApp = ConsoleApp {
    name: "PS4Upload Minion",
    title_id: "FAKE99266",
    pkg_env: "PS4UPLOAD_MINION_PKG",
    data_dir: crate::minion::app_file::DIR,
    asset: "Minion-FAKE99266-{v}.pkg",
    installed_route: "/api/minion/app/installed",
};

/// Every app, for the install queue.
pub(crate) const APPS: [&ConsoleApp; 2] = [&PLAY, &MINION];

/// The routes' `APP`: which app a handler serves (lib.rs mounts each handler once per app).
pub(crate) const PLAY_APP: u8 = 0;
pub(crate) const MINION_APP: u8 = 1;

const fn app_for<const APP: u8>() -> &'static ConsoleApp {
    match APP {
        MINION_APP => &MINION,
        _ => &PLAY,
    }
}

/// `version` (`X.Y.Z`) in the PS4's `NN.NN` form, or None when it has none (a part too large).
pub(crate) fn app_ver(version: &str) -> Option<String> {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
    let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
        (it.next(), it.next(), it.next(), it.next())
    else {
        return None;
    };
    // PS4Upload went on from 0.0.37 to 14.0.0, PS5Upload's number: from there the first part starts
    // at 14, so 15.0.0 still counts higher than any 14.x.
    let first = match major {
        0..=9 => major * 10 + minor,
        10..=13 => return None,
        _ => 14 + (major - 14) * 10 + minor,
    };
    (minor <= 9 && patch <= 99 && first <= 99).then(|| format!("{first:02}.{patch:02}"))
}

/// The release's package of `app` in `version`.
pub(crate) fn release_url(app: &ConsoleApp, version: &str) -> String {
    format!(
        "https://github.com/phantomptr/ps4upload/releases/download/v{version}/{}",
        app.asset.replace("{v}", version)
    )
}

/// The package this engine installs: `(version, app_ver, src, local)`.
fn bundled(app: &ConsoleApp, env: Option<String>) -> Option<(String, String, String, bool)> {
    let v = crate::VERSION;
    let ver = app_ver(v)?;
    match env.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(src) => Some((v.to_string(), ver, src, true)),
        None => Some((v.to_string(), ver, release_url(app, v), false)),
    }
}

fn bundled_now(app: &ConsoleApp) -> Option<(String, String, String, bool)> {
    bundled(app, std::env::var(app.pkg_env).ok())
}

/// The app whose package `src` is, as this engine installs it.
pub(crate) fn bundled_app(src: &str) -> Option<&'static ConsoleApp> {
    APPS.into_iter()
        .find(|a| bundled_now(a).is_some_and(|(_, _, s, _)| s == src.trim()))
}

/// What the app's card offers: the installed `NN.NN` against the package's.
pub(crate) fn action(installed: Option<&str>, bundled: Option<&str>) -> &'static str {
    match (installed, bundled) {
        (_, None) => "unavailable",
        (None, Some(_)) => "install",
        (Some(i), Some(b)) if i < b => "update",
        (Some(i), Some(b)) if i > b => "newer_installed",
        _ => "none",
    }
}

/// The installed app, from the PS4's games list.
async fn installed_app(
    st: &AppState,
    app: &ConsoleApp,
    addr: &str,
) -> Result<Option<crate::games::Game>, Box<Response>> {
    let Some(c) = st.client.clone() else {
        return Err(Box::new(crate::no_client()));
    };
    let games = crate::games::installed(st, &c, addr).await?;
    Ok(games.into_iter().find(|g| g.title_id == app.title_id))
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/<app>/app/installed?addr=`: what is installed, what this engine would install.
pub async fn installed<const APP: u8>(
    State(st): State<AppState>,
    Query(q): Query<AddrQuery>,
) -> Response {
    let which = app_for::<APP>();
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let app = match installed_app(&st, which, &addr).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let b = bundled_now(which);
    let mut v = json!({
        "title_id": which.title_id,
        "bundled": b.as_ref().map(|(version, ver, src, local)| json!({
            "version": version,
            "app_ver": ver,
            "src": src,
            "local": local,
        })),
        "installed": app.as_ref().map(|g| json!({
            "version": g.version,
            "name": g.name,
            "location": g.location,
        })),
        "action": action(
            app.as_ref().map(|g| g.version.as_str()),
            b.as_ref().map(|(_, ver, _, _)| ver.as_str()),
        ),
    });
    if b.is_none() {
        v["bundled_missing"] = "no_ps4_form".into();
    }
    Json(v).into_response()
}

#[derive(Deserialize)]
pub struct InstallBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// Install even when the same or a newer version is there.
    #[serde(default)]
    replace: bool,
}

/// `POST /api/<app>/app/install {addr, replace?}`: installs or updates the app from its package.
pub async fn install<const APP: u8>(
    State(st): State<AppState>,
    Json(b): Json<InstallBody>,
) -> Response {
    let which = app_for::<APP>();
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some((version, ver, src, local)) = bundled_now(which) else {
        return api_err(
            StatusCode::CONFLICT,
            "unavailable",
            format!(
                "PS4Upload {} has no PS4 version number for the app",
                crate::VERSION
            ),
        );
    };
    let app = match installed_app(&st, which, &addr).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    if let Some(g) = &app {
        if !b.replace && action(Some(&g.version), Some(&ver)) != "update" {
            let mut r = api_err(
                StatusCode::CONFLICT,
                "not_newer",
                format!(
                    "{} {} is installed; this computer has {ver}",
                    which.name, g.version
                ),
            );
            r.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store"),
            );
            return r;
        }
    }
    ps4upload_core::clog!(
        Info,
        "install",
        "{} {version} ({}) to {addr}",
        which.name,
        if local { "local package" } else { "release" }
    );
    if app.is_some() {
        // The PS4 takes no whole app over an installed one: the old one goes first, once the new
        // one is known to be there. Its settings are in a folder of their own and stay.
        if let Err(r) = crate::pkg_host::check_source(&src, &addr).await {
            return *r;
        }
        // And that the PS4 can get it from here: else it would be left with no app at all.
        if let Err(r) = crate::install_runs::must_reach(&st, &addr).await {
            return *r;
        }
        let gone: crate::api::UninstallBody =
            match serde_json::from_value(json!({ "addr": addr, "title_id": which.title_id })) {
                Ok(b) => b,
                Err(e) => {
                    return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string())
                }
            };
        let r = crate::api::uninstall(State(st.clone()), Json(gone)).await;
        if r.status() != StatusCode::OK && r.status() != StatusCode::NOT_FOUND {
            return r;
        }
    }
    let body: crate::pkg_host::StreamBody =
        match serde_json::from_value(json!({ "addr": addr, "src": src })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    crate::pkg_host::install_stream(State(st), Json(body)).await
}

#[derive(Deserialize)]
pub struct RemoveBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// Also delete the app's settings on the PS4.
    #[serde(default)]
    delete_data: bool,
    #[serde(default, deserialize_with = "crate::together_guard::de_confirm")]
    confirm_friends: bool,
}

/// `POST /api/<app>/app/remove {addr, delete_data?}`: the PS4's uninstall of the app;
/// `delete_data` also deletes its folder on the PS4 (`data_deleted`: it is gone now).
pub async fn remove<const APP: u8>(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(cq): Query<crate::together_guard::ConfirmQuery>,
    Json(b): Json<RemoveBody>,
) -> Response {
    let which = app_for::<APP>();
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    if let Some(r) =
        crate::together_guard::check(Some(&addr), &headers, b.confirm_friends || cq.yes())
    {
        return r;
    }
    let body: crate::api::UninstallBody =
        match serde_json::from_value(json!({ "addr": addr, "title_id": which.title_id })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    let r = crate::api::uninstall(State(st.clone()), Json(body)).await;
    if r.status() != StatusCode::OK || !b.delete_data {
        return r;
    }
    // The settings folder goes in a job on the PS4 (as Files' delete).
    let del: crate::api::PathBody =
        match serde_json::from_value(json!({ "addr": addr, "path": which.data_dir })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    let minion = st.minion.clone();
    let client = st.client.clone();
    let started = crate::api::fs_delete_job(State(st), Json(del)).await;
    let gone = match client {
        Some(c) if started.status() == StatusCode::OK => {
            folder_gone(&c, &addr, which.data_dir).await
        }
        _ => false,
    };
    if APP == MINION_APP {
        // Minion's address file went with the folder: written again the next time Minion's
        // settings are read while it is on (minion/app_file.rs).
        minion.forget_app_file();
    }
    Json(json!({
        "ok": true,
        "title_id": which.title_id,
        "data_deleted": gone,
    }))
    .into_response()
}

/// Whether the folder `path` is gone from the PS4 within a few seconds of its delete's start.
async fn folder_gone(c: &ps4upload_ava1::Client, addr: &str, path: &str) -> bool {
    for _ in 0..50 {
        if matches!(c.fs_stat(addr, path).await, Err(e) if crate::is_missing(&e)) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    false
}

#[derive(Deserialize)]
pub struct OpenBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    #[serde(default, deserialize_with = "crate::together_guard::de_confirm")]
    confirm_friends: bool,
}

/// `POST /api/<app>/app/open {addr}`: starts the app on the PS4 (PS4Upload Minion then shows
/// Minion in a window of its own).
pub async fn open<const APP: u8>(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(cq): Query<crate::together_guard::ConfirmQuery>,
    Json(b): Json<OpenBody>,
) -> Response {
    let which = app_for::<APP>();
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    if let Some(r) =
        crate::together_guard::check(Some(&addr), &headers, b.confirm_friends || cq.yes())
    {
        return r;
    }
    let body: crate::api::LaunchBody =
        match serde_json::from_value(json!({ "addr": addr, "title_id": which.title_id })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    crate::api::app_launch(State(st), Json(body)).await
}

/// For the bug report and the app channel: what this engine would install.
pub(crate) fn summary() -> Value {
    summary_of(&PLAY)
}

pub(crate) fn summary_of(app: &ConsoleApp) -> Value {
    match bundled_now(app) {
        Some((version, ver, _, local)) => {
            json!({ "title_id": app.title_id, "version": version, "app_ver": ver, "local": local })
        }
        None => json!({ "title_id": app.title_id, "version": null }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ps4_version_is_the_build_scripts() {
        // The same as apps/play/tools/ps4-build.sh: major x 10 + minor, then the patch. Every
        // release up to 0.0.29 maps as under the old rule (major, then minor x 30 + patch).
        assert_eq!(app_ver("0.0.3").as_deref(), Some("00.03"));
        assert_eq!(app_ver("0.0.10").as_deref(), Some("00.10"));
        assert_eq!(app_ver("0.0.29").as_deref(), Some("00.29"));
        assert_eq!(app_ver("0.0.30").as_deref(), Some("00.30"));
        assert_eq!(app_ver("0.1.2").as_deref(), Some("01.02"));
        assert_eq!(app_ver("1.0.0").as_deref(), Some("10.00"));
        assert_eq!(app_ver("9.9.99").as_deref(), Some("99.99"));
        assert_eq!(app_ver("0.0.3-beta.1").as_deref(), Some("00.03"));
        // From 14.0.0 on, each counts higher than all before it.
        let mut last = app_ver("0.0.99").unwrap();
        for (v, want) in [
            ("14.0.0", "14.00"),
            ("14.0.1", "14.01"),
            ("14.0.58", "14.58"),
            ("14.1.0", "15.00"),
            ("14.9.99", "23.99"),
            ("15.0.0", "24.00"),
            ("22.5.0", "99.00"),
        ] {
            let got = app_ver(v).unwrap();
            assert_eq!(got, want, "{v}");
            assert!(got > last, "{v}");
            last = got;
        }
        // No PS4 form: a patch over 99, a minor or major over 9, not X.Y.Z.
        for v in [
            "0.0.100", "0.10.0", "10.0.0", "13.1.0", "14.10.0", "14.0.100", "22.6.0", "1.2",
            "1.2.3.4", "a.b.c", "",
        ] {
            assert_eq!(app_ver(v), None, "{v}");
        }
        assert!(app_ver(crate::VERSION).is_some(), "VERSION has no PS4 form");
        let script = include_str!("../../../../apps/play/tools/ps4-build.sh");
        assert!(script.contains(&format!("title_id={}", PLAY.title_id)));
        assert!(script.contains("$1 < 14 ? $1 * 10 + $2 : 14 + ($1 - 14) * 10 + $2"));
        // Minion's build: its title, and the same NN.NN rule.
        let script = include_str!("../../../../apps/minion/tools/build.sh");
        assert!(script.contains(&format!("title_id={}", MINION.title_id)));
        assert!(script.contains("$1 < 14 ? $1 * 10 + $2 : 14 + ($1 - 14) * 10 + $2"));
    }

    #[test]
    fn the_action_compares_the_two_versions() {
        assert_eq!(action(None, Some("00.03")), "install");
        assert_eq!(action(Some("00.02"), Some("00.03")), "update");
        assert_eq!(action(Some("00.03"), Some("00.03")), "none");
        assert_eq!(action(Some("00.12"), Some("00.03")), "newer_installed");
        assert_eq!(action(Some("00.03"), None), "unavailable");
        assert_eq!(action(None, None), "unavailable");
    }

    #[test]
    fn the_package_is_the_releases_unless_a_local_one_is_named() {
        let (v, ver, src, local) = bundled(&PLAY, None).unwrap();
        assert_eq!(v, crate::VERSION);
        assert_eq!(ver, app_ver(crate::VERSION).unwrap());
        assert!(!local);
        assert_eq!(
            src,
            format!(
                "https://github.com/phantomptr/ps4upload/releases/download/v{v}/PS4Upload-Play-{v}-ps4.pkg"
            )
        );
        let (_, _, src, _) = bundled(&MINION, None).unwrap();
        assert_eq!(
            src,
            format!(
                "https://github.com/phantomptr/ps4upload/releases/download/v{v}/Minion-FAKE99266-{v}.pkg"
            )
        );
        // The release workflow's file names, and the release's list of files.
        let publish = include_str!("../../../../.github/workflows/publish.yml");
        assert!(publish.contains("PS4Upload-Play-$V-ps4.pkg"));
        assert!(publish.contains("Minion-FAKE99266-$V.pkg"));
        let assets = include_str!("../../../../scripts/release/expected-assets.sh");
        assert!(
            assets.contains("Minion-FAKE99266-$v.pkg")
                && assets.contains("Play-for-PS5-FAKE99265-$v.pkg")
        );
        let (_, _, src, local) = bundled(&PLAY, Some(" /tmp/play.pkg ".into())).unwrap();
        assert_eq!((src.as_str(), local), ("/tmp/play.pkg", true));
        assert!(!bundled(&PLAY, Some("  ".into())).unwrap().3);
    }

    #[test]
    fn each_app_is_its_own() {
        // Two apps never share a title, a package, a variable or a folder.
        assert_ne!(PLAY.title_id, MINION.title_id);
        assert_ne!(PLAY.pkg_env, MINION.pkg_env);
        assert_ne!(PLAY.data_dir, MINION.data_dir);
        assert_ne!(release_url(&PLAY, "0.0.1"), release_url(&MINION, "0.0.1"));
        // The install queue knows each release package as its app's.
        let v = crate::VERSION;
        if std::env::var(PLAY.pkg_env).is_err() && std::env::var(MINION.pkg_env).is_err() {
            let of = |src: &str| bundled_app(src).map(|a| a.title_id);
            assert_eq!(of(&release_url(&PLAY, v)), Some("FAKE99264"));
            assert_eq!(
                of(&format!(" {} ", release_url(&MINION, v))),
                Some("FAKE99266")
            );
            assert_eq!(of("/tmp/other.pkg"), None);
        }
        assert_eq!(summary_of(&MINION)["title_id"], "FAKE99266");
    }
}
