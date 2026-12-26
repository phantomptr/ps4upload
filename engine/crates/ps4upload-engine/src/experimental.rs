//! Experimental features the owner turns on in the app (Settings › Experimental). Off by default.
//!
//! * `launch_games`: launching and closing a game (`POST /api/ps4/apps/launch`, `/apps/stop`, and
//!   the MCP tools `games_launch` and `games_stop`, which call them). A past launch crashed the
//!   PS4's shell (payload/src/apps.c), so with the switch off both routes answer 403
//!   `experimental_off`.
//!
//! * `delete_users`: deleting a user on the PS4 (`POST /api/ps4/users/delete`, users_manage.rs),
//!   which removes the user and their saves. Off: 403 `experimental_off`.
//!
//! Kept in `experimental.json` in the engine's data folder.
//!
//! * `GET /api/settings/experimental` -> `{launch_games}`.
//! * `PUT /api/settings/experimental` `{launch_games: bool}` -> the same, after the change.
//!
//! Like the switch for what agents may do (`mcp/access.rs`), an agent cannot turn it on: the route
//! is mounted outside the router the MCP server calls in-process, and the MCP server refuses its
//! path however it is written. A program that can run commands on this computer can still call it
//! directly (the API has no password, by the owner's decision).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The route, as it is mounted.
pub const ROUTE: &str = "/api/settings/experimental";
const FILE: &str = "experimental.json";

/// What a refused launch or close says.
pub const LAUNCH_OFF: &str = "Launching and closing games is turned off: it can crash the PS4, \
                              which then has to be restarted by hand. The owner can turn it on in \
                              the app under Settings › Experimental.";

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExperimentalState {
    #[serde(default)]
    pub launch_games: bool,
    #[serde(default)]
    pub delete_users: bool,
}

/// The switches and where they are kept.
#[derive(Default)]
pub struct Experimental {
    launch_games: AtomicBool,
    delete_users: AtomicBool,
    /// Where they are kept; `None` keeps them in memory (tests, no data folder).
    file: Option<PathBuf>,
    /// Writes one at a time.
    write: Mutex<()>,
}

impl Experimental {
    /// The engine's: as saved in `data_dir` (none: in memory only, all off).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let file = data_dir.map(|d| d.join(FILE));
        let saved = file.as_deref().map(read).unwrap_or_default();
        if saved.launch_games {
            ps4upload_core::clog!(Info, "settings", "experimental: launching games is on");
        }
        if saved.delete_users {
            ps4upload_core::clog!(Info, "settings", "experimental: deleting users is on");
        }
        Self {
            launch_games: AtomicBool::new(saved.launch_games),
            delete_users: AtomicBool::new(saved.delete_users),
            file,
            write: Mutex::new(()),
        }
    }

    pub fn launch_games(&self) -> bool {
        self.launch_games.load(Ordering::SeqCst)
    }

    pub fn delete_users(&self) -> bool {
        self.delete_users.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> ExperimentalState {
        ExperimentalState {
            launch_games: self.launch_games(),
            delete_users: self.delete_users(),
        }
    }

    /// Changes the switches and keeps them; in force at once.
    pub fn set(&self, next: ExperimentalState) -> Result<(), String> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = &self.file {
            save(file, next)
                .map_err(|e| format!("Could not keep the setting in {}: {e}", file.display()))?;
        }
        self.launch_games.store(next.launch_games, Ordering::SeqCst);
        self.delete_users.store(next.delete_users, Ordering::SeqCst);
        let word = |on: bool| if on { "on" } else { "off" };
        ps4upload_core::clog!(
            Info,
            "settings",
            "experimental: launching games is {}, deleting users is {}",
            word(next.launch_games),
            word(next.delete_users)
        );
        Ok(())
    }
}

/// The saved switches; a missing or unreadable file is all off.
fn read(file: &Path) -> ExperimentalState {
    match crate::settings_store::read(file, &crate::settings_store::EXPERIMENTAL) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            ps4upload_core::clog!(
                Warn,
                "settings",
                "{} unreadable ({e}): experimental features off",
                file.display()
            );
            ExperimentalState::default()
        }),
        Err(_) => ExperimentalState::default(),
    }
}

/// Written whole through a temporary file, so a crash never leaves half of it.
fn save(file: &Path, state: ExperimentalState) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(&state).map_err(std::io::Error::other)?;
    crate::settings_store::write(file, &crate::settings_store::EXPERIMENTAL, &bytes)
}

/// The switch's routes, merged beside the API in `router` (lib.rs).
pub fn router(exp: Arc<Experimental>) -> axum::Router {
    axum::Router::new()
        .route(
            "/api/settings/experimental",
            axum::routing::get(get).put(put),
        )
        // Mounted beside the API, so outside its audit log: the owner's switch goes in it too.
        .layer(axum::middleware::from_fn(crate::audit::record))
        .with_state(exp)
}

/// `GET /api/settings/experimental`: the switches.
pub async fn get(State(exp): State<Arc<Experimental>>) -> Json<ExperimentalState> {
    Json(exp.state())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperimentalChange {
    /// Launching and closing games: `true` turns it on (left out: as it is).
    #[serde(default)]
    launch_games: Option<bool>,
    /// Deleting users on the PS4 (left out: as it is).
    #[serde(default)]
    delete_users: Option<bool>,
}

/// `PUT /api/settings/experimental` `{launch_games}`: the app's switch.
pub async fn put(
    State(exp): State<Arc<Experimental>>,
    Json(change): Json<ExperimentalChange>,
) -> Response {
    let now = exp.state();
    let next = ExperimentalState {
        launch_games: change.launch_games.unwrap_or(now.launch_games),
        delete_users: change.delete_users.unwrap_or(now.delete_users),
    };
    let e = exp.clone();
    match tokio::task::spawn_blocking(move || e.set(next)).await {
        Ok(Ok(())) => Json(exp.state()).into_response(),
        Ok(Err(message)) => crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", message),
        Err(e) => crate::api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Could not change the setting: {e}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn off_by_default_and_kept_in_its_file() {
        static SEQ_TEST: AtomicU64 = AtomicU64::new(0);
        let dir = crate::test_tmp::temp_path(format!(
            "ps4upload-experimental-{}-{}",
            std::process::id(),
            SEQ_TEST.fetch_add(1, Ordering::Relaxed)
        ));
        let exp = Experimental::load(Some(&dir));
        assert!(!exp.launch_games());
        exp.set(ExperimentalState {
            launch_games: true,
            delete_users: false,
        })
        .unwrap();
        assert!(exp.launch_games());
        assert!(Experimental::load(Some(&dir)).launch_games());
        exp.set(ExperimentalState::default()).unwrap();
        assert!(!Experimental::load(Some(&dir)).launch_games());
        std::fs::write(dir.join(FILE), b"not json").unwrap();
        assert!(!Experimental::load(Some(&dir)).launch_games());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_memory_without_a_data_folder() {
        let exp = Experimental::load(None);
        exp.set(ExperimentalState {
            launch_games: true,
            delete_users: false,
        })
        .unwrap();
        assert!(exp.launch_games());
    }
}
