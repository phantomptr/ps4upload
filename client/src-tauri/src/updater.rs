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
    if version.len() > 32 || !numeric_release(&version) {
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

fn numeric_release(version: &str) -> bool {
    let mut parts = version.split('.');
    (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    }) && parts.next().is_none()
}

/// Stops the engine and starts the app again (after an update was installed).
#[tauri::command]
pub async fn app_relaunch(app: tauri::AppHandle) {
    crate::engine::stop().await;
    app.restart();
}
