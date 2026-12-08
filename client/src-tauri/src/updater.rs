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

/// Stops the engine and starts the app again (after an update was installed).
#[tauri::command]
pub async fn app_relaunch(app: tauri::AppHandle) {
    crate::engine::stop().await;
    app.restart();
}
