//! In-app updates on a computer. The page checks, downloads and installs through
//! `tauri-plugin-updater` (`@tauri-apps/plugin-updater`): it reads
//! https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json (only promoted
//! releases are "latest") and installs only a file signed with the key whose public half is
//! `plugins.updater.pubkey` in tauri.conf.json. publish.yml signs the release files and writes
//! latest.json (scripts/release/gen-updater-manifest.py).
//!
//! What the plugin does not do is start the new version: that is this command. The engine sidecar
//! is stopped first, because a restart does not pass through `RunEvent::Exit`, and the new copy
//! starts its own engine on the same port.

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

/// Stops the engine and starts the app again (after an update was installed).
#[tauri::command]
pub async fn app_relaunch(app: tauri::AppHandle) {
    crate::engine::stop().await;
    app.restart();
}

/// An update downloaded in the background and waiting for the app to quit (install on quit).
static ON_QUIT: std::sync::Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>> =
    std::sync::Mutex::new(None);

/// Downloads `version` (the Latest release's, signature checked) and keeps it to install when
/// the app quits. Returns false when the release does not offer that version for this copy.
#[tauri::command]
pub async fn update_arm_on_quit(app: tauri::AppHandle, version: String) -> Result<bool, String> {
    if !crate::numeric_release(&version) {
        return Err("Invalid release version".into());
    }
    if ON_QUIT
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .is_some_and(|(u, _)| u.version == version)
    {
        return Ok(true);
    }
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
    *ON_QUIT.lock().map_err(|e| e.to_string())? = Some((update, bytes));
    Ok(true)
}

/// Forgets a waiting update (it will not install on quit).
#[tauri::command]
pub fn update_disarm_on_quit() {
    if let Ok(mut held) = ON_QUIT.lock() {
        *held = None;
    }
}

/// At exit, after the engine stopped: installs the waiting update, if any. The app is not
/// started again; the next launch is the new version.
pub fn install_on_quit() {
    let held = ON_QUIT.lock().ok().and_then(|mut h| h.take());
    if let Some((update, bytes)) = held {
        if let Err(e) = update.install(&bytes) {
            eprintln!("[ps4upload] the update waiting for quit did not install: {e}");
        }
    }
}
