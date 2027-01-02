//! The app's settings as a file people can read, keep and edit: `~/.ps4upload/settings.json`
//! (`%USERPROFILE%\.ps4upload\settings.json` on Windows). A phone's is in the app's own folder:
//! its home is shared storage, where the app may not write.
//!
//! The page keeps its settings in the web view's storage; it writes this file after every change
//! and reads it at its start (client state/userConfig.ts), so the settings outlive a reset of that
//! storage or a reinstall. What is in it is the page's business: any JSON.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use tauri::{AppHandle, Manager};

pub(crate) fn file(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(mobile)]
    let dir = app.path().app_config_dir();
    #[cfg(desktop)]
    let dir = app.path().home_dir().map(|h| h.join(".ps4upload"));
    dir.map(|d| d.join("settings.json"))
        .map_err(|e| format!("no folder for the settings file: {e}"))
}

/// Where the file is, for Settings to show.
#[tauri::command]
pub async fn user_config_path_resolved(app: AppHandle) -> Result<String, String> {
    Ok(file(&app)?.to_string_lossy().into_owned())
}

/// The file's JSON; null when there is none.
#[tauri::command]
pub async fn user_config_load(app: AppHandle) -> Result<Value, String> {
    load_from(&file(&app)?)
}

/// Writes the file whole, or leaves the old one.
#[tauri::command]
pub async fn user_config_save(app: AppHandle, config: Value) -> Result<(), String> {
    save_to(&file(&app)?, &config).map_err(|e| e.to_string())
}

fn load_from(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.is_empty() => Ok(Value::Null),
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
            // The page goes on with the settings it has and writes the file from them, so the
            // damaged one (a typo in an edit) is kept beside it.
            let _ = std::fs::write(path.with_extension("json.bad"), &bytes);
            format!("{}: {e}", path.display())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn save_to(path: &Path, config: &Value) -> std::io::Result<()> {
    // Two saves at once each have a temporary file of their own.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(config)?)?;
        // On the disk before the rename: a crash leaves the old file or the new one.
        crate::save_files::flush_to_drive(&f)?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ps4u-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn what_is_saved_is_read_back_and_nothing_is_left_beside_it() {
        let d = scratch("save");
        let f = d.join(".ps4upload").join("settings.json");
        assert_eq!(load_from(&f).unwrap(), Value::Null);
        save_to(&f, &json!({"theme": "dark"})).unwrap();
        save_to(&f, &json!({"theme": "light"})).unwrap();
        assert_eq!(load_from(&f).unwrap(), json!({"theme": "light"}));
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let d = scratch("bad");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("settings.json");
        std::fs::write(&f, b"{\"theme\": ").unwrap();
        assert!(load_from(&f).is_err());
        assert_eq!(
            std::fs::read(d.join("settings.json.bad")).unwrap(),
            b"{\"theme\": "
        );
        std::fs::write(&f, b"").unwrap();
        assert_eq!(load_from(&f).unwrap(), Value::Null);
        let _ = std::fs::remove_dir_all(&d);
    }
}
