//! PS4Upload Play on a PS4, from PS4Upload: install, update, remove and open the console app
//! (title `FAKE99264`) through PS4Upload's own package install.
//!
//! The app ships as a PS4 package with each release (`PS4Upload-Play-<version>-ps4.pkg`, the same
//! version as this engine). Installing it is a Stream & install of that package
//! (`POST /api/ps4/install/stream`, pkg_host.rs): from the release's link, which the PS4 downloads
//! itself, or from a local package when `PS4UPLOAD_PLAY_PKG` names one (a local build of the app:
//! `make -C apps/play ps4`), which this computer serves to the PS4. An update is the newer
//! package installed over the old one, as the PS4 does for any app. Remove is the PS4's uninstall
//! (`POST /api/ps4/uninstall`); its saved settings in `/data/ps4upload-play` stay unless
//! `delete_data`. Open is the PS4's app launch (`POST /api/ps4/apps/launch`, experimental and off
//! until the owner turns it on, as for every game).
//!
//! The installed version is the games list's (`GET /api/ps4/games`, app.db: `APP_VER`); the
//! package's is VERSION in its PS4 form, `NN.NN`: the major, then minor x 30 + patch (`0.0.3` is
//! `00.03`, as `apps/play/tools/ps4-build.sh` writes it). Both are compared as text.
//!
//! Routes (host only, as the rest of the host API):
//! * `GET /api/play/app/installed?addr=` -> `{title_id, bundled, installed, action}`. `bundled`:
//!   `{version, app_ver, src, local}` (null with `bundled_missing: "no_ps4_form"` for a version
//!   with no PS4 form); `installed`: `{version, name, location}` or null; `action`: `install`,
//!   `update`, `none`, `newer_installed` or `unavailable`.
//! * `POST /api/play/app/install {addr, replace?}`: the install route's answer (`task`, ...).
//!   409 `not_newer` when the same or a newer version is installed (without `replace`).
//! * `POST /api/play/app/remove {addr, delete_data?, confirm_friends?}`.
//! * `POST /api/play/app/open {addr, confirm_friends?}`.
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

/// The PS4 build's title id (`apps/play/tools/ps4-build.sh`).
pub(crate) const TITLE_ID: &str = "FAKE99264";
/// A local package to install instead of the release's (a path on this computer, or a link).
pub(crate) const PKG_ENV: &str = "PS4UPLOAD_PLAY_PKG";
/// Where the console app keeps its settings on the PS4.
const DATA_DIR: &str = "/data/ps4upload-play";

/// `version` (`X.Y.Z`) in the PS4's `NN.NN` form, or None when it has none (a part too large).
pub(crate) fn app_ver(version: &str) -> Option<String> {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
    let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
        (it.next(), it.next(), it.next(), it.next())
    else {
        return None;
    };
    let m = minor * 30 + patch;
    (major <= 99 && patch <= 29 && m <= 99).then(|| format!("{major:02}.{m:02}"))
}

/// The release's package of `version`.
pub(crate) fn release_url(version: &str) -> String {
    format!(
        "https://github.com/phantomptr/ps4upload/releases/download/v{version}/PS4Upload-Play-{version}-ps4.pkg"
    )
}

/// The package this engine installs: `(version, app_ver, src, local)`.
fn bundled(env: Option<String>) -> Option<(String, String, String, bool)> {
    let v = crate::VERSION;
    let ver = app_ver(v)?;
    match env.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(src) => Some((v.to_string(), ver, src, true)),
        None => Some((v.to_string(), ver, release_url(v), false)),
    }
}

fn bundled_now() -> Option<(String, String, String, bool)> {
    bundled(std::env::var(PKG_ENV).ok())
}

/// Whether `src` is the package this engine installs as PS4Upload Play.
pub(crate) fn is_bundled(src: &str) -> bool {
    bundled_now().is_some_and(|(_, _, s, _)| s == src.trim())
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
    addr: &str,
) -> Result<Option<crate::games::Game>, Box<Response>> {
    let Some(c) = st.client.clone() else {
        return Err(Box::new(crate::no_client()));
    };
    let games = crate::games::installed(st, &c, addr).await?;
    Ok(games.into_iter().find(|g| g.title_id == TITLE_ID))
}

#[derive(Deserialize)]
pub struct AddrQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/play/app/installed?addr=`: what is installed, what this engine would install.
pub async fn installed(State(st): State<AppState>, Query(q): Query<AddrQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let app = match installed_app(&st, &addr).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let b = bundled_now();
    let mut v = json!({
        "title_id": TITLE_ID,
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

/// `POST /api/play/app/install {addr, replace?}`: installs or updates the app from its package.
pub async fn install(State(st): State<AppState>, Json(b): Json<InstallBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some((version, ver, src, local)) = bundled_now() else {
        return api_err(
            StatusCode::CONFLICT,
            "unavailable",
            format!(
                "PS4Upload {} has no PS4 version number for the app",
                crate::VERSION
            ),
        );
    };
    let app = match installed_app(&st, &addr).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    if let Some(g) = &app {
        if !b.replace && action(Some(&g.version), Some(&ver)) != "update" {
            let mut r = api_err(
                StatusCode::CONFLICT,
                "not_newer",
                format!(
                    "PS4Upload Play {} is installed; this computer has {ver}",
                    g.version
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
        "PS4Upload Play {version} ({}) to {addr}",
        if local { "local package" } else { "release" }
    );
    if app.is_some() {
        // The PS4 takes no whole app over an installed one: the old one goes first, once the new
        // one is known to be there. Its settings are in a folder of their own and stay.
        if let Err(r) = crate::pkg_host::check_source(&src, &addr).await {
            return *r;
        }
        let gone: crate::api::UninstallBody =
            match serde_json::from_value(json!({ "addr": addr, "title_id": TITLE_ID })) {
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

/// `POST /api/play/app/remove {addr, delete_data?}`: the PS4's uninstall of the app.
pub async fn remove(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(cq): Query<crate::together_guard::ConfirmQuery>,
    Json(b): Json<RemoveBody>,
) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    if let Some(r) =
        crate::together_guard::check(Some(&addr), &headers, b.confirm_friends || cq.yes())
    {
        return r;
    }
    let body: crate::api::UninstallBody =
        match serde_json::from_value(json!({ "addr": addr, "title_id": TITLE_ID })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    let r = crate::api::uninstall(State(st.clone()), Json(body)).await;
    if r.status() != StatusCode::OK || !b.delete_data {
        return r;
    }
    // The settings folder goes in a job on the PS4 (as Files' delete).
    let del: crate::api::PathBody =
        match serde_json::from_value(json!({ "addr": addr, "path": DATA_DIR })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    let gone = crate::api::fs_delete_job(State(st), Json(del)).await;
    Json(json!({
        "ok": true,
        "title_id": TITLE_ID,
        "data_deleted": gone.status() == StatusCode::OK,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct OpenBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    #[serde(default, deserialize_with = "crate::together_guard::de_confirm")]
    confirm_friends: bool,
}

/// `POST /api/play/app/open {addr}`: starts the app on the PS4.
pub async fn open(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(cq): Query<crate::together_guard::ConfirmQuery>,
    Json(b): Json<OpenBody>,
) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    if let Some(r) =
        crate::together_guard::check(Some(&addr), &headers, b.confirm_friends || cq.yes())
    {
        return r;
    }
    let body: crate::api::LaunchBody =
        match serde_json::from_value(json!({ "addr": addr, "title_id": TITLE_ID })) {
            Ok(b) => b,
            Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
        };
    crate::api::app_launch(State(st), Json(body)).await
}

/// For the bug report and the app channel: what this engine would install.
pub(crate) fn summary() -> Value {
    match bundled_now() {
        Some((version, ver, _, local)) => {
            json!({ "title_id": TITLE_ID, "version": version, "app_ver": ver, "local": local })
        }
        None => json!({ "title_id": TITLE_ID, "version": null }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ps4_version_is_the_build_scripts() {
        // The same as apps/play/tools/ps4-build.sh: major, then minor x 30 + patch.
        assert_eq!(app_ver("0.0.3").as_deref(), Some("00.03"));
        assert_eq!(app_ver("0.0.10").as_deref(), Some("00.10"));
        assert_eq!(app_ver("0.1.2").as_deref(), Some("00.32"));
        assert_eq!(app_ver("1.0.0").as_deref(), Some("01.00"));
        assert_eq!(app_ver("2.3.9").as_deref(), Some("02.99"));
        assert_eq!(app_ver("0.0.3-beta.1").as_deref(), Some("00.03"));
        // No PS4 form: a patch over 29, a minor over 3, a major over 99, not X.Y.Z.
        for v in ["0.0.30", "0.4.0", "100.0.0", "1.2", "1.2.3.4", "a.b.c", ""] {
            assert_eq!(app_ver(v), None, "{v}");
        }
        assert!(app_ver(crate::VERSION).is_some(), "VERSION has no PS4 form");
        let script = include_str!("../../../../apps/play/tools/ps4-build.sh");
        assert!(script.contains(&format!("title_id={TITLE_ID}")));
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
        let (v, ver, src, local) = bundled(None).unwrap();
        assert_eq!(v, crate::VERSION);
        assert_eq!(ver, app_ver(crate::VERSION).unwrap());
        assert!(!local);
        assert_eq!(
            src,
            format!(
                "https://github.com/phantomptr/ps4upload/releases/download/v{v}/PS4Upload-Play-{v}-ps4.pkg"
            )
        );
        // The release workflow's asset name.
        let publish = include_str!("../../../../.github/workflows/publish.yml");
        assert!(publish.contains("PS4Upload-Play-$V-$console.pkg"));
        let (_, _, src, local) = bundled(Some(" /tmp/play.pkg ".into())).unwrap();
        assert_eq!((src.as_str(), local), ("/tmp/play.pkg", true));
        assert!(!bundled(Some("  ".into())).unwrap().3);
    }
}
