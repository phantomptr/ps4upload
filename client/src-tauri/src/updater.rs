//! In-app updates on a computer. The page checks, downloads and installs through
//! `tauri-plugin-updater` (`@tauri-apps/plugin-updater`): it reads
//! https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json (only promoted
//! releases are "latest") and installs only a file signed with the key whose public half is
//! `plugins.updater.pubkey` in tauri.conf.json. publish.yml signs the release files and writes
//! latest.json (scripts/release/gen-updater-manifest.py).
//!
//! What the plugin does not do is start the new version: that is this command. The engine sidecar
//! is stopped first, and the new copy starts its own engine on the same port.

use std::time::Duration;
use tauri::Manager;
use tauri_plugin_updater::UpdaterExt;

/// Opens the signed manifest of a specific preview from this project's releases.
#[tauri::command]
pub async fn check_preview(
    webview: tauri::Webview,
    version: String,
) -> Result<Option<serde_json::Value>, String> {
    if !crate::numeric_release(&version) {
        return Err("Invalid release version".into());
    }
    let endpoint =
        format!("https://github.com/phantomptr/ps4upload/releases/download/v{version}/latest.json")
            .parse::<tauri::Url>()
            .map_err(|err| err.to_string())?;
    let builder = webview
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .endpoints(vec![endpoint])
        .map_err(|err| err.to_string())?;
    let updater = builder.build().map_err(|err| err.to_string())?;
    let update = updater.check().await.map_err(|err| err.to_string())?;
    Ok(update
        .filter(|update| update.version == version)
        .map(|update| {
            let version = update.version.clone();
            let current_version = update.current_version.clone();
            let rid = webview.resources_table().add(update);
            serde_json::json!({
                "rid": rid,
                "version": version,
                "currentVersion": current_version,
                "rawJson": {},
            })
        }))
}

/// Stops the engine and starts the app again (after an update was installed). A restart ends in
/// `RunEvent::Exit` too, where a waiting update installs: it is dropped first, so it never goes
/// over the version just installed.
#[tauri::command]
pub async fn app_relaunch(app: tauri::AppHandle) {
    update_disarm_on_quit();
    crate::engine::stop().await;
    app.restart();
}

/// What waits for the app to quit. Dropping it (`clear`) also refuses what was still on its way:
/// a download started before that ends up nowhere.
struct Waiting<T> {
    turn: u64,
    held: Option<T>,
}

impl<T> Waiting<T> {
    const fn new() -> Self {
        Self {
            turn: 0,
            held: None,
        }
    }

    /// Keeps `item`, unless it was begun (at `turn`) before the last `clear`.
    fn put(&mut self, turn: u64, item: T) -> bool {
        let current = turn == self.turn;
        if current {
            self.held = Some(item);
        }
        current
    }

    fn clear(&mut self) {
        self.turn += 1;
        self.held = None;
    }
}

/// An update downloaded in the background and waiting for the app to quit (install on quit).
static ON_QUIT: std::sync::Mutex<Waiting<(tauri_plugin_updater::Update, Vec<u8>)>> =
    std::sync::Mutex::new(Waiting::new());

/// Whether release `a` is newer than `b` (X.Y.Z; anything else is not).
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u64>> {
        crate::numeric_release(v)
            .then(|| v.split('.').map(|p| p.parse().ok()).collect())
            .flatten()
    };
    matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b)
}

/// Downloads `version` (the Latest release's, signature checked) and keeps it to install when
/// the app quits. Returns false when the release does not offer that version for this copy, or
/// when it was not wanted any more by the time it was here.
#[tauri::command]
pub async fn update_arm_on_quit(app: tauri::AppHandle, version: String) -> Result<bool, String> {
    if !crate::numeric_release(&version) {
        return Err("Invalid release version".into());
    }
    let turn = {
        let waiting = ON_QUIT.lock().map_err(|e| e.to_string())?;
        if waiting
            .held
            .as_ref()
            .is_some_and(|(u, _)| u.version == version)
        {
            return Ok(true);
        }
        waiting.turn
    };
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| err.to_string())?;
    let Some(update) = updater.check().await.map_err(|err| err.to_string())? else {
        return Ok(false);
    };
    if update.version != version {
        return Ok(false);
    }
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|err| err.to_string())?;
    Ok(ON_QUIT
        .lock()
        .map_err(|e| e.to_string())?
        .put(turn, (update, bytes)))
}

/// Forgets a waiting update, and one still downloading (it will not install on quit).
#[tauri::command]
pub fn update_disarm_on_quit() {
    if let Ok(mut waiting) = ON_QUIT.lock() {
        waiting.clear();
    }
}

/// At exit, after the engine stopped: installs the waiting update, if any and newer than this
/// copy. The app is not started again (on Windows the installer would, unless told not to); the
/// next launch is the new version.
pub fn install_on_quit() {
    let held = ON_QUIT.lock().ok().and_then(|mut w| w.held.take());
    if let Some((update, bytes)) = held {
        if !newer(&update.version, &update.current_version) {
            return;
        }
        if let Err(e) = update.restart_after_install(false).install(&bytes) {
            eprintln!("[ps4upload] the update waiting for quit did not install: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_dropped_on_its_way_is_not_kept() {
        let mut w = Waiting::new();
        let turn = w.turn;
        w.clear();
        assert!(!w.put(turn, "0.0.6"));
        assert!(w.held.is_none());
        let turn = w.turn;
        assert!(w.put(turn, "0.0.7"));
        assert_eq!(w.held, Some("0.0.7"));
        w.clear();
        assert!(w.held.is_none());
    }

    #[test]
    fn only_a_newer_version_installs_on_quit() {
        assert!(newer("0.0.10", "0.0.9"));
        assert!(newer("1.0.0", "0.9.9"));
        assert!(!newer("0.0.6", "0.0.7"));
        assert!(!newer("0.0.6", "0.0.6"));
        assert!(!newer("next", "0.0.6"));
    }
}
