//! Download a release APK into the app's private cache. Android's installer
//! checks the package, signing identity and version when applying the update.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tauri::{ipc::Channel, AppHandle, Manager};

const MAX_APK: u64 = 300 * 1024 * 1024;
const MAX_MANIFEST: u64 = 1024 * 1024;
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// At start: an update downloaded by an earlier run goes (it is installed by now, or was given
/// up). Once a process: Android can run the app's setup again while this run's download waits
/// for its install.
pub fn sweep(app: &AppHandle) {
    static SWEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SWEPT.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Ok(cache) = app.path().app_cache_dir() {
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(cache.join("updates"));
        });
    }
}

#[tauri::command]
pub async fn download_apk(
    app: AppHandle,
    version: String,
    on_percent: Channel<Option<u8>>,
) -> Result<PathBuf, String> {
    if !crate::numeric_release(&version) {
        return Err("Invalid update version".into());
    }
    let _download = DOWNLOAD.try_lock().map_err(|err| err.to_string())?;
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|err| err.to_string())?
        .join("updates");
    tokio::task::spawn_blocking(move || download(&dir, &version, on_percent))
        .await
        .map_err(|err| err.to_string())?
}

fn download(dir: &Path, version: &str, on_percent: Channel<Option<u8>>) -> Result<PathBuf, String> {
    let platform = if cfg!(target_arch = "arm") {
        "android-armv7"
    } else {
        "android"
    };
    let base = format!("https://github.com/phantomptr/ps4upload/releases/download/v{version}");
    let url = format!("{base}/PS4Upload-{version}-{platform}.apk");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .build()
        .into();
    let manifest = agent
        .get(format!("{base}/latest.json"))
        .call()
        .map_err(|err| err.to_string())?
        .body_mut()
        .with_config()
        .limit(MAX_MANIFEST)
        .read_to_string()
        .map_err(|err| err.to_string())?;
    let manifest: serde_json::Value =
        serde_json::from_str(&manifest).map_err(|err| err.to_string())?;
    let checksum = manifest["sha256"][platform]
        .as_str()
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let Some(checksum) =
        checksum.filter(|_| manifest["version"] == version && manifest["assets"][platform] == url)
    else {
        return Err("The release manifest does not match this APK".into());
    };
    std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let part = dir.join("app-update.part");
    let target = dir.join("app-update.apk");
    let result = write_verified(&agent, &url, &part, checksum, on_percent)
        .and_then(|()| std::fs::rename(&part, &target).map_err(|err| err.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| target)
}

fn write_verified(
    agent: &ureq::Agent,
    url: &str,
    part: &Path,
    expected: &str,
    on_percent: Channel<Option<u8>>,
) -> Result<(), String> {
    let mut response = agent.get(url).call().map_err(|err| err.to_string())?;
    let total = response
        .body()
        .content_length()
        .filter(|&length| length > 0);
    if total.is_some_and(|length| length > MAX_APK) {
        return Err("APK is too large".into());
    }
    let mut file = std::fs::File::create(part).map_err(|err| err.to_string())?;
    let mut reader = response.body_mut().as_reader();
    let mut bytes = 0;
    let mut hash = Sha256::new();
    let mut buf = [0; 64 * 1024];
    let mut last = total.map(|_| 0);
    let _ = on_percent.send(last);
    loop {
        let count = reader.read(&mut buf).map_err(|err| err.to_string())?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > MAX_APK {
            return Err("APK is too large".into());
        }
        hash.update(&buf[..count]);
        file.write_all(&buf[..count])
            .map_err(|err| err.to_string())?;
        let percent = total.map(|total| (bytes * 100 / total).min(100) as u8);
        if percent != last {
            last = percent;
            let _ = on_percent.send(percent);
        }
    }
    let matches = hash.finalize().iter().enumerate().all(|(index, byte)| {
        u8::from_str_radix(&expected[2 * index..2 * index + 2], 16) == Ok(*byte)
    });
    if !matches {
        return Err("APK does not match its published checksum".into());
    }
    Ok(())
}
