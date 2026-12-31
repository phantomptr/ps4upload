//! A PS4 screenshot or clip handed to Android's own share sheet (Screenshots & Clips › Share;
//! `client/src/lib/captureShare.ts`), and a bug report (Bug Report › Share): the Android app writes
//! a report into its own folder, where nobody but the app can read it.
//!
//! The copy that is shared sits in a folder of its own under the app's cache, `share/<unique>/`,
//! never among the phone's files: `share_sheet_new` makes the folder and lets the page write that
//! one file (as a save dialog does for the path picked in it), the page downloads the capture
//! there, and `share_sheet_open` hands it on. Only a picture, a clip or a bug report in such a
//! folder can be shared.
//!
//! The other app reads the file through the FileProvider the Tauri project template declares
//! (scripts/release/android-postinit-patch.sh checks that it is there). Android never says when
//! that app is done, so the copy goes after an hour, at the next start of the app, or with
//! Android's own clean-up of the cache.
//!
//! Everywhere else: refused (`unsupported`), and the page has no Share button.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_fs::FsExt;

const FOLDER: &str = "share";

/// How long another app may still be reading a copy.
const KEEP: Duration = Duration::from_secs(60 * 60);

fn share_root(app: &AppHandle) -> Result<PathBuf, String> {
    if !cfg!(target_os = "android") {
        return Err("unsupported".into());
    }
    app.path()
        .app_cache_dir()
        .map(|d| d.join(FOLDER))
        .map_err(|e| format!("no cache folder: {e}"))
}

/// Removes the copies older than `keep`.
fn sweep_older(root: &Path, keep: Duration) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .map_or(true, |t| t.elapsed().unwrap_or_default() >= keep);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The copies an earlier run left. Once per process: Android can set the app up again while it
/// runs, and a copy of this run may still be read.
#[cfg(target_os = "android")]
pub fn sweep(app: &AppHandle) {
    static SWEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SWEPT.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Ok(root) = share_root(app) {
        std::thread::spawn(move || sweep_older(&root, Duration::ZERO));
    }
}

/// Whether `name` is a bug report's, as the engine names them:
/// `ps4upload-report-YYYYMMDD-HHMMSS.zip`, with `-2`, `-3`... for one made in the same second
/// (engine `bugreport.rs`, `is_report_name`). No other zip is shared.
fn is_report_name(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix("ps4upload-report-")
        .and_then(|r| r.strip_suffix(".zip"))
    else {
        return false;
    };
    let digits = |s: &str, n: std::ops::RangeInclusive<usize>| {
        n.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    let mut parts = rest.split('-');
    let (Some(day), Some(time), again, None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    digits(day, 8..=8) && digits(time, 6..=6) && again.is_none_or(|n| digits(n, 1..=4))
}

/// The type of what may be shared, by its name: a picture, a clip, or a bug report.
fn media_type(name: &str) -> Option<&'static str> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "mp4" => "video/mp4",
        "zip" if is_report_name(name) => "application/zip",
        _ => return None,
    })
}

/// Where a copy called `name` goes: a new folder of its own under `root`.
fn new_copy(root: &Path, name: &str) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if media_type(name).is_none() || name.contains(['/', '\\', '\0']) {
        return Err(format!("not a picture, a clip or a bug report: {name:?}"));
    }
    sweep_older(root, KEEP);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = root.join(format!(
        "{nanos:x}-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    Ok(dir.join(name))
}

/// The folder of the copy `path`, when it is one: `<root>/<unique>/<name>`. What the page names is
/// checked, not believed.
fn copy_folder<'a>(root: &Path, path: &'a Path) -> Result<&'a Path, String> {
    let is_copy = path.strip_prefix(root).is_ok_and(|rest| {
        rest.components().count() == 2
            && rest.components().all(|c| matches!(c, Component::Normal(_)))
    });
    path.parent()
        .filter(|_| is_copy)
        .ok_or_else(|| format!("not a shared copy: {}", path.display()))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("share: {e}"))?
}

/// Where the page may write the copy of the capture `name`. It opens the sheet for it or discards it.
#[tauri::command]
pub async fn share_sheet_new(app: AppHandle, name: String) -> Result<String, String> {
    let root = share_root(&app)?;
    let path = blocking(move || new_copy(&root, &name)).await?;
    app.fs_scope()
        .allow_file(&path)
        .map_err(|e| format!("share: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Removes a copy that is not shared: its download stopped or failed.
#[tauri::command]
pub async fn share_sheet_discard(app: AppHandle, path: String) -> Result<(), String> {
    let root = share_root(&app)?;
    blocking(move || {
        let dir = copy_folder(&root, Path::new(&path))?;
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
    })
    .await
}

/// Opens the share sheet for a copy.
#[tauri::command]
pub async fn share_sheet_open(app: AppHandle, path: String) -> Result<(), String> {
    let root = share_root(&app)?;
    blocking(move || {
        let path = PathBuf::from(path);
        let dir = copy_folder(&root, &path)?.to_path_buf();
        let mime = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(media_type)
            .ok_or_else(|| format!("not a picture, a clip or a bug report: {}", path.display()))?;
        send(&root, &path, mime)?;
        std::thread::spawn(move || {
            std::thread::sleep(KEEP);
            let _ = std::fs::remove_dir_all(dir);
        });
        Ok(())
    })
    .await
}

#[cfg(not(target_os = "android"))]
fn send(_root: &Path, _path: &Path, _mime: &str) -> Result<(), String> {
    Err("unsupported".into())
}

#[cfg(target_os = "android")]
fn send(root: &Path, path: &Path, mime: &str) -> Result<(), String> {
    android::send(root.parent().ok_or("no cache folder")?, path, mime)
}

/// `path` as the address the FileProvider gives it. The provider is the Tauri template's: its
/// authority is the application id with `.fileprovider`, and `my_cache_images` is the whole cache
/// folder (res/xml/file_paths.xml). `cache` is the folder `path` is under.
#[cfg(any(target_os = "android", test))]
fn provider_uri(package: &str, cache: &Path, path: &Path) -> Result<String, String> {
    use std::fmt::Write;
    let rest = path
        .strip_prefix(cache)
        .map_err(|_| format!("not in the cache: {}", path.display()))?;
    let mut uri = format!("content://{package}.fileprovider/my_cache_images");
    for part in rest.components() {
        uri.push('/');
        for b in part.as_os_str().as_encoded_bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(b) {
                uri.push(*b as char);
            } else {
                let _ = write!(uri, "%{b:02X}");
            }
        }
    }
    Ok(uri)
}

#[cfg(target_os = "android")]
mod android {
    use crate::android_jni::{app_context, with_env};
    use jni::objects::{JObject, JString, JValue};
    use jni::{jni_sig, jni_str, Env};
    use std::path::Path;

    const FLAG_GRANT_READ_URI_PERMISSION: i32 = 1;
    const FLAG_ACTIVITY_NEW_TASK: i32 = 0x1000_0000;

    pub fn send(cache: &Path, path: &Path, mime: &str) -> Result<(), String> {
        with_env(|env| {
            let context = app_context(env)?;
            let package = package(env, &context).map_err(|e| format!("package name: {e}"))?;
            let uri = super::provider_uri(&package, cache, path)?;
            open_chooser(env, &context, &uri, mime).map_err(|e| format!("share sheet: {e}"))
        })
    }

    fn package(env: &mut Env, context: &JObject) -> jni::errors::Result<String> {
        let name = env
            .call_method(
                context,
                jni_str!("getPackageName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(name)?.try_to_string(env)
    }

    fn open_chooser(
        env: &mut Env,
        context: &JObject,
        uri: &str,
        mime: &str,
    ) -> jni::errors::Result<()> {
        let uri = env.new_string(uri)?;
        let uri = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&uri)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.SEND")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&action)],
        )?;
        let mime = env.new_string(mime)?;
        env.call_method(
            &intent,
            jni_str!("setType"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&mime)],
        )?;
        let stream = env.new_string("android.intent.extra.STREAM")?;
        env.call_method(
            &intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;"),
            &[JValue::Object(&stream), JValue::Object(&uri)],
        )?;
        // As clip data too: the chooser passes the read permission on with it, and shows the
        // picture itself.
        let label = env.new_string("")?;
        let clip = env
            .call_static_method(
                jni_str!("android/content/ClipData"),
                jni_str!("newRawUri"),
                jni_sig!("(Ljava/lang/CharSequence;Landroid/net/Uri;)Landroid/content/ClipData;"),
                &[JValue::Object(&label), JValue::Object(&uri)],
            )?
            .l()?;
        env.call_method(
            &intent,
            jni_str!("setClipData"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[JValue::Object(&clip)],
        )?;
        add_flags(env, &intent, FLAG_GRANT_READ_URI_PERMISSION)?;
        let chooser = env
            .call_static_method(
                jni_str!("android/content/Intent"),
                jni_str!("createChooser"),
                jni_sig!(
                    "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"
                ),
                &[JValue::Object(&intent), JValue::Object(&JObject::null())],
            )?
            .l()?;
        add_flags(env, &chooser, FLAG_ACTIVITY_NEW_TASK)?;
        env.call_method(
            context,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&chooser)],
        )?;
        Ok(())
    }

    fn add_flags(env: &mut Env, intent: &JObject, flags: i32) -> jni::errors::Result<()> {
        env.call_method(
            intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(flags)],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let dir =
            crate::test_tmp::temp_path(format!("ps4upload-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn each_copy_gets_a_folder_of_its_own() {
        let root = root("new");
        let a = new_copy(&root, "shot.jpg").unwrap();
        let b = new_copy(&root, "shot.jpg").unwrap();
        assert_ne!(a, b);
        assert!(copy_folder(&root, &a).unwrap().is_dir());
        for bad in ["../x.jpg", "a/b.jpg", "x.apk", "x", "a\\b.png", ""] {
            assert!(new_copy(&root, bad).is_err(), "{bad:?}");
        }
        // A bug report under its own name, and no other zip.
        let report = new_copy(&root, "ps4upload-report-20261230-195812.zip").unwrap();
        assert!(copy_folder(&root, &report).unwrap().is_dir());
        assert_eq!(
            media_type("ps4upload-report-20261230-195812-2.zip"),
            Some("application/zip")
        );
        for bad in [
            "games.zip",
            "ps4upload-report-.zip",
            "ps4upload-report-20261230-195812.zip.apk",
            "ps4upload-report-2026123-195812.zip",
            "ps4upload-report-20261230-195812-2-3.zip",
            "../ps4upload-report-20261230-195812.zip",
        ] {
            assert!(new_copy(&root, bad).is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_a_shared_copy_can_be_named() {
        let root = Path::new("/cache/share");
        assert_eq!(
            copy_folder(root, Path::new("/cache/share/1-0/a.mp4")),
            Ok(Path::new("/cache/share/1-0"))
        );
        for bad in [
            "/cache/share/1-0/../../databases/a.jpg",
            "/cache/share/../a.jpg",
            "/cache/share/a.jpg",
            "/cache/share/1-0/x/a.jpg",
            "/cache/other/1-0/a.jpg",
            "share/1-0/a.jpg",
            "/cache/share",
        ] {
            assert!(copy_folder(root, Path::new(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn old_copies_go_and_new_ones_stay() {
        let root = root("sweep");
        let kept = new_copy(&root, "a.jpg").unwrap();
        std::fs::write(&kept, b"x").unwrap();
        sweep_older(&root, KEEP);
        assert!(kept.exists());
        sweep_older(&root, Duration::ZERO);
        assert!(!kept.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_provider_address_escapes_the_name() {
        let uri = provider_uri(
            "com.example.app",
            Path::new("/data/user/0/com.example.app/cache"),
            Path::new("/data/user/0/com.example.app/cache/share/1f-0/a b#1.jpg"),
        );
        assert_eq!(
            uri.unwrap(),
            "content://com.example.app.fileprovider/my_cache_images/share/1f-0/a%20b%231.jpg"
        );
        assert!(provider_uri("x", Path::new("/a"), Path::new("/b/c")).is_err());
    }
}
