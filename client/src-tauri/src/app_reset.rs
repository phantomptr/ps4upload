//! "Reset all settings & data" (Settings): deletes what PS4Upload keeps on this device, so the
//! next start is a first one: the engine's data folder (its identity and pairings, saved servers,
//! history, logs, ...) and the settings file. Backups taken from a PS4 stay ([`kept`]). The page
//! clears its own storage and loads again.
//!
//! On a computer the engine is stopped first and started again after. A phone's engine runs inside
//! the app and still holds its data, so what it writes back goes at the next launch
//! ([`finish`]): the page has the app closed.

use std::path::{Path, PathBuf};

use tauri::AppHandle;

/// Kept, as nothing else has them: what friends sent, and every backup taken from a PS4 (saves, the
/// whole console, accounts, profile pictures: the engine's `*-backups` folders), but for the
/// copies of this app's own settings.
fn kept(name: &str) -> bool {
    name == "received" || (name.ends_with("-backups") && name != "settings-backups")
}
/// Beside a phone's engine folder: the rest of the reset is due at the next launch.
#[cfg(any(mobile, test))]
const MARKER: &str = "ps4upload-reset-pending";

/// Deletes it all; how many files and folders went.
#[tauri::command]
pub async fn app_data_reset(app: AppHandle) -> Result<usize, String> {
    eprintln!("[reset] asked from the page");
    #[cfg(desktop)]
    crate::engine::stop().await;
    let wiped = wipe(&app);
    // Started again also when the wipe failed: the app is nothing without it.
    #[cfg(desktop)]
    if let Err(e) = crate::engine::restart().await {
        eprintln!("[reset] the engine did not start again: {e}");
    }
    wiped
}

/// A phone: ends the app, which ends the engine in it. Nothing on a computer.
#[tauri::command]
pub async fn app_close_after_reset() {
    #[cfg(mobile)]
    std::process::exit(0);
}

fn wipe(app: &AppHandle) -> Result<usize, String> {
    let mut gone = 0;
    // Set by hand, it can be a folder with the user's own files in it, whatever its name is.
    #[cfg(desktop)]
    if std::env::var_os("PS4UPLOAD_DATA_DIR").is_some_and(|v| !v.is_empty()) {
        return Err(
            "PS4UPLOAD_DATA_DIR is set, so nothing was deleted: empty that folder by hand".into(),
        );
    }
    if let Some(dir) = engine_dir() {
        #[cfg(mobile)]
        mark(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        gone += empty(&dir)?;
    }
    let settings = crate::user_config::file(app)?;
    for f in [settings.with_extension("json.bad"), settings] {
        match std::fs::remove_file(&f) {
            Ok(()) => gone += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", f.display())),
        }
    }
    Ok(gone)
}

fn engine_dir() -> Option<PathBuf> {
    #[cfg(mobile)]
    return crate::engine_mobile::data_dir();
    #[cfg(desktop)]
    return crate::state_dir::state_dir();
}

/// Whether `dir` is a folder of PS4Upload's own. It can be set to any folder by hand
/// (`PS4UPLOAD_DATA_DIR`): one that may hold other things is never emptied.
fn is_ours(dir: &Path) -> bool {
    dir.is_absolute()
        && dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().contains("ps4upload"))
}

/// Deletes what is in the folder, but for what is [`kept`]. The folder stays. A link is deleted, never
/// followed.
fn empty(dir: &Path) -> Result<usize, String> {
    if !is_ours(dir) {
        return Err(format!(
            "{} is not a folder only PS4Upload uses, so nothing in it was deleted",
            dir.display()
        ));
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut gone = 0;
    for entry in entries.flatten() {
        // A name that can't be read as text is not one of the engine's: left alone too.
        if entry.file_name().to_str().is_none_or(kept) {
            continue;
        }
        let path = entry.path();
        let folder = entry.file_type().is_ok_and(|t| t.is_dir());
        let r = if folder {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        r.map_err(|e| format!("{}: {e}", path.display()))?;
        gone += 1;
    }
    Ok(gone)
}

#[cfg(any(mobile, test))]
fn marker_of(dir: &Path) -> PathBuf {
    dir.with_file_name(MARKER)
}

#[cfg(any(mobile, test))]
fn mark(dir: &Path) -> std::io::Result<()> {
    std::fs::write(marker_of(dir), b"")
}

/// A phone, before the engine starts: what the last run's engine wrote back after a reset goes.
#[cfg(any(mobile, test))]
pub fn finish(dir: &Path) {
    let marker = marker_of(dir);
    // The marker goes only once the folder is empty: a failure is tried again at the next launch.
    if marker.exists() && empty(dir).is_ok() {
        let _ = std::fs::remove_file(marker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ps4u-reset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn fill(dir: &Path) {
        std::fs::create_dir_all(dir.join("ava")).unwrap();
        std::fs::create_dir_all(dir.join("save-backups/CUSA00001")).unwrap();
        std::fs::write(dir.join("ava/identity"), b"key").unwrap();
        std::fs::write(dir.join("engine.log"), b"log").unwrap();
        std::fs::write(dir.join("save-backups/CUSA00001/save"), b"save").unwrap();
        for folder in [
            "console-backups",
            "account-backups",
            "np-backups",
            "received",
        ] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join("only-copy"), b"1").unwrap();
        }
        std::fs::create_dir_all(dir.join("settings-backups")).unwrap();
    }

    #[test]
    fn everything_goes_but_the_backups_and_what_friends_sent() {
        let base = scratch("all");
        let dir = base.join("PS4Upload");
        fill(&dir);
        assert_eq!(empty(&dir).unwrap(), 3);
        assert!(!dir.join("settings-backups").exists());
        for folder in [
            "console-backups",
            "account-backups",
            "np-backups",
            "received",
        ] {
            assert!(dir.join(folder).join("only-copy").exists(), "{folder}");
        }
        assert!(!dir.join("ava").exists() && !dir.join("engine.log").exists());
        assert!(dir.join("save-backups/CUSA00001/save").exists());
        assert_eq!(empty(&base.join("PS4Upload-not-there")).unwrap(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_folder_that_is_not_ours_is_left_alone() {
        let base = scratch("other");
        let dir = base.join("Documents");
        fill(&dir);
        assert!(empty(&dir).is_err());
        assert!(dir.join("engine.log").exists());
        assert!(empty(Path::new("/")).is_err());
        assert!(empty(Path::new("ps4upload")).is_err(), "not a full path");
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_deleted_and_not_what_it_points_at() {
        let base = scratch("link");
        let dir = base.join("ps4upload");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(base.join("photos")).unwrap();
        std::fs::write(base.join("photos/a.jpg"), b"a").unwrap();
        std::os::unix::fs::symlink(base.join("photos"), dir.join("link")).unwrap();
        assert_eq!(empty(&dir).unwrap(), 1);
        assert!(base.join("photos/a.jpg").exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn on_a_phone_what_the_engine_writes_back_goes_at_the_next_launch() {
        let base = scratch("phone");
        let dir = base.join("ps4upload");
        fill(&dir);
        mark(&dir).unwrap();
        empty(&dir).unwrap();
        std::fs::write(dir.join("rp.json"), b"written back").unwrap();
        finish(&dir);
        assert!(!dir.join("rp.json").exists() && !base.join(MARKER).exists());
        // A launch after that deletes nothing.
        std::fs::write(dir.join("rp.json"), b"new").unwrap();
        finish(&dir);
        assert!(dir.join("rp.json").exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
