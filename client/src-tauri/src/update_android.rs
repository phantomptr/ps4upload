//! Android: download the update APK inside the app so it can be handed to the
//! system installer.
//!
//! The APK is streamed into the app's own cache dir (`<cacheDir>/updates`) with
//! progress events, checked (APK header, and the SHA-256 from latest.json), and
//! the page passes the path to `window.PS4UploadUpdater.install`
//! (scripts/release/android/AppUpdater.kt, put in the Android project by
//! android-postinit-patch.sh), which checks the app's id and signing key and opens
//! Android's own "Update?" dialog through a PackageInstaller session.
//!
//! latest.json carries no signature of ours for an APK (the computers' files have one), so what
//! makes its SHA-256 trustworthy is where latest.json comes from: GitHub over TLS as ever, or a
//! mirror whose whole latest.json we signed (`update_sources::signed_manifest`). The APK itself may
//! then come from either. Android has the last word: it refuses an APK that is not signed with the
//! key of the installed app.
//!
//! The command builds on every platform (its checks are tested on the host),
//! but only the Android page calls it.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::shell_error::{code_only, coded};

/// Event the page listens on for download progress.
pub const PROGRESS_EVENT: &str = "update-apk-progress";

/// Release APKs are ~40 MB; nothing legitimate comes near this.
const APK_MAX_BYTES: u64 = 300 * 1024 * 1024;

/// Manifest keys for the APKs this device can run, best first, from its ABI
/// list (`ro.product.cpu.abilist`, best first, e.g. `arm64-v8a,armeabi-v7a`).
/// `compiled` (the key of the running build) is the last resort, so an
/// unreadable ABI list still updates. A 32-bit copy on a 64-bit
/// phone moves to the 64-bit APK; a 32-bit-only phone never gets it.
#[cfg(any(target_os = "android", test))]
pub fn asset_keys_for_abis(abilist: &str, compiled: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for abi in abilist.split(',').map(str::trim) {
        let key = match abi {
            "arm64-v8a" => "android",
            "armeabi-v7a" => "android-armv7",
            _ => continue,
        };
        if !keys.iter().any(|k| k == key) {
            keys.push(key.to_string());
        }
    }
    if !keys.iter().any(|k| k == compiled) {
        keys.push(compiled.to_string());
    }
    keys
}

/// This device's ABI list, best first. Empty when it cannot be read.
#[cfg(target_os = "android")]
pub fn device_abilist() -> String {
    std::process::Command::new("getprop")
        .arg("ro.product.cpu.abilist")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// A plain `<name>.apk` basename: no separators, no leading dot.
fn is_apk_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && name.len() > 4
        && name.to_ascii_lowercase().ends_with(".apk")
}

/// Where update APKs live: inside the app's cache dir, which is where
/// AppUpdater.kt accepts them from.
fn updates_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("no cache dir: {e}"))?
        .join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {dir:?}: {e}"))?;
    Ok(dir)
}

/// `<name>.part`: what an interrupted download of `name` has so far.
fn part_name(name: &str) -> String {
    format!("{name}.part")
}

/// Remove earlier downloads (other versions, finished or interrupted). `keep` stays, and what an
/// interrupted download of it has so far, which the next try carries on from.
fn remove_others(dir: &std::path::Path, keep: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let part = part_name(keep);
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_str();
        if name != Some(keep) && name != Some(part.as_str()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The release an update APK (or the `.part` of one) is of, by its file name.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn apk_version(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("PS4Upload-")?;
    let rest = rest.strip_suffix(".part").unwrap_or(rest);
    rest.strip_suffix("-android.apk")
        .or_else(|| rest.strip_suffix("-android-armv7.apk"))
}

/// Deletes everything in the updates folder but a newer version's APK and what an interrupted
/// download of one has so far.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn remove_installed(dir: &std::path::Path, current: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let newer = e
            .file_name()
            .to_str()
            .and_then(apk_version)
            .is_some_and(|v| crate::updates::is_newer(current, v));
        if !newer {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// At start: the APK this copy was installed from goes. Once a process: Android can run the
/// app's setup again while this run's download waits for its install.
#[cfg(target_os = "android")]
pub fn sweep(app: &AppHandle) {
    static SWEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SWEPT.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let current = app.package_info().version.to_string();
    if let Ok(cache) = app.path().app_cache_dir() {
        std::thread::spawn(move || remove_installed(&cache.join("updates"), &current));
    }
}

/// An APK is a zip: anything else is an error page or a wrong asset.
fn looks_like_apk(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"PK\x03\x04"
}

#[derive(Serialize, Clone)]
struct Progress {
    /// The place it comes from: "github" or a mirror's id.
    source: &'static str,
    received: u64,
    /// 0 when the server did not say.
    total: u64,
}

#[derive(Serialize)]
pub struct ApkDownload {
    /// Absolute path of the verified APK, for `PS4UploadUpdater.install`.
    pub path: String,
    pub bytes: u64,
    /// The SHA-256 from latest.json matched: always, since an APK without one is not
    /// downloaded. Kept for the page.
    pub verified: bool,
}

/// Download the update APK into the app's cache, with progress events, and
/// check it. `url` must be the APK the last check offered, and it must match the
/// SHA-256 latest.json published for it (`updates::offered_sha256`); `sha256`, the
/// page's copy of that hash, is not what counts. A mismatch deletes the file and
/// fails. A download that was cut off carries on where it stopped (`update_fetch`,
/// which is the desktop's path too). `source` is the person's choice, as in `update_check`.
#[tauri::command]
pub async fn update_download_apk(
    app: AppHandle,
    url: String,
    filename: String,
    sha256: Option<String>,
    source: Option<String>,
) -> Result<ApkDownload, String> {
    if !crate::updates::is_allowed_download_url(&url) {
        return Err(coded(
            "update_unsafe_url",
            serde_json::json!({ "url": url }),
        ));
    }
    let _ = sha256;
    let expected = crate::updates::offered_sha256(&url)?;
    if !is_apk_filename(&filename) || filename != crate::updates::offered_file_name(&url) {
        return Err(coded(
            "update_bad_name",
            serde_json::json!({ "name": filename }),
        ));
    }
    let active = crate::update_fetch::ActiveDownload::begin()?;
    let dir = updates_dir(&app)?;
    remove_others(&dir, &filename);
    let target = dir.join(&filename);

    // Already downloaded and verified once: hand it over again (the person
    // cancelled Android's dialog and tapped again).
    if let Ok(meta) = std::fs::metadata(&target) {
        let t = target.clone();
        let actual = tokio::task::spawn_blocking(move || crate::update_fetch::sha256_file(&t))
            .await
            .ok()
            .and_then(Result::ok);
        if actual.as_ref() == Some(&expected) {
            return Ok(ApkDownload {
                path: target.to_string_lossy().into_owned(),
                bytes: meta.len(),
                verified: true,
            });
        }
    }

    let part = dir.join(part_name(&filename));
    let progress_app = app.clone();
    let mut report = move |source: &'static str, received: u64, total: u64| {
        let progress = Progress {
            source,
            received,
            total,
        };
        let _ = progress_app.emit(PROGRESS_EVENT, progress);
    };
    let done = crate::update_fetch::download_verified(
        crate::updates::routes_of_offer(&url, source.as_deref())?,
        &part,
        APK_MAX_BYTES,
        Some(&expected),
        active.cancel_signal(),
        &mut report,
        &crate::update_files::source_log(&app),
    )
    .await?;

    let to = target.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if !looks_like_apk(&part) {
            let _ = std::fs::remove_file(&part);
            return Err(code_only("update_not_apk"));
        }
        crate::update_fetch::replace_file(&part, &to).map_err(|e| {
            coded(
                "update_disk",
                serde_json::json!({ "detail": e.to_string() }),
            )
        })
    })
    .await
    .map_err(|e| {
        coded(
            "update_disk",
            serde_json::json!({ "detail": e.to_string() }),
        )
    })??;
    Ok(ApkDownload {
        path: target.to_string_lossy().into_owned(),
        bytes: done.bytes,
        verified: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_64_bit_phone_gets_the_arm64_apk_first() {
        assert_eq!(
            asset_keys_for_abis("arm64-v8a,armeabi-v7a,armeabi", "android"),
            vec!["android", "android-armv7"]
        );
        // A 32-bit copy on a 64-bit phone moves to arm64.
        assert_eq!(
            asset_keys_for_abis("arm64-v8a,armeabi-v7a", "android-armv7"),
            vec!["android", "android-armv7"]
        );
    }

    #[test]
    fn a_32_bit_phone_never_gets_the_arm64_apk() {
        assert_eq!(
            asset_keys_for_abis("armeabi-v7a,armeabi", "android-armv7"),
            vec!["android-armv7"]
        );
    }

    #[test]
    fn unknown_abis_fall_back_to_the_running_build() {
        assert_eq!(asset_keys_for_abis("", "android"), vec!["android"]);
        assert_eq!(
            asset_keys_for_abis("x86_64,x86", "android"),
            vec!["android"]
        );
        assert_eq!(
            asset_keys_for_abis(" x86_64 , arm64-v8a ", "android"),
            vec!["android"]
        );
    }

    #[test]
    fn only_plain_apk_names_are_accepted() {
        assert!(is_apk_filename("PS4Upload-android.apk"));
        assert!(is_apk_filename("PS4Upload-10.2.0-android-armv7.APK"));
        assert!(!is_apk_filename(".apk"));
        assert!(!is_apk_filename(".hidden.apk"));
        assert!(!is_apk_filename("../x.apk"));
        assert!(!is_apk_filename("a\\b.apk"));
        assert!(!is_apk_filename("PS4Upload.zip"));
        assert!(!is_apk_filename(""));
    }

    #[test]
    fn a_new_download_keeps_only_its_own_file_and_part() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-apk-others-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["new.apk", "new.apk.part", "old.apk", "old.apk.part"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        remove_others(&dir, "new.apk");
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["new.apk", "new.apk.part"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_removes_what_is_installed_and_keeps_a_newer_download() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-apk-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in [
            "app-update.apk",
            "PS4Upload-0.0.9-android.apk",
            "PS4Upload-0.0.9-android-armv7.apk",
            "PS4Upload-0.0.10-android.apk",
            "PS4Upload-0.0.11-android-armv7.apk.part",
        ] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        remove_installed(&dir, "0.0.9");
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "PS4Upload-0.0.10-android.apk",
                "PS4Upload-0.0.11-android-armv7.apk.part"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_zip_counts_as_an_apk() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-apk-head-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.apk");
        std::fs::write(&p, b"PK\x03\x04rest").unwrap();
        assert!(looks_like_apk(&p));
        std::fs::write(&p, b"<html>").unwrap();
        assert!(!looks_like_apk(&p));
        std::fs::write(&p, b"PK").unwrap();
        assert!(!looks_like_apk(&p), "shorter than the signature");
        assert!(!looks_like_apk(&dir.join("missing.apk")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
