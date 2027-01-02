//! Play's screenshots and clips saved as files with no dialog (one would cover the game): into
//! Downloads on a computer and on Android, into the app's own Documents folder on iPhone and iPad
//! (the Files app shows it under On My iPhone, PS4Upload).
//!
//! The page gives only a name; the folder is picked here, so a page tricked into asking can write
//! nowhere else. A name that is taken gets " (2)", " (3)"... The bytes come as the raw IPC body,
//! not as JSON or base64: a clip can be hundreds of MB. The name rides in the `x-name` header,
//! percent-encoded (a header is ASCII; a name may not be).

use std::io::Write;
use std::path::{Path, PathBuf};

/// Save a screenshot or clip. Returns where it went.
#[tauri::command]
pub async fn save_binary_file(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<String, String> {
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_default();
    let bytes = body_bytes(request.body())?;
    let dir = captures_dir(&app)?;
    tokio::task::spawn_blocking(move || {
        save_new(&dir, &name, &bytes).map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| format!("save_binary_file join: {e}"))?
}

/// Has the drive really keep what the page wrote to `path` (a download, `lib/desktop.ts`). It writes
/// nothing. A file that cannot be opened here, as an address from a phone's file window, is left to
/// the system.
#[tauri::command]
pub async fn sync_file(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(
        move || match std::fs::OpenOptions::new().write(true).open(&path) {
            Ok(f) => flush_to_drive(&f).map_err(|e| format!("saving {path}: {e}")),
            Err(_) => Ok(()),
        },
    )
    .await
    .map_err(|e| format!("sync_file join: {e}"))?
}

/// `File::sync_all`; a network share or a drive that knows no such thing is no failure (a Mac asks
/// for more than a share can do, and gets the plain one there).
pub(crate) fn flush_to_drive(f: &std::fs::File) -> std::io::Result<()> {
    let known = |e: &std::io::Error| {
        #[cfg(unix)]
        let odd = matches!(
            e.raw_os_error(),
            Some(n) if [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EINVAL, libc::ENOTTY].contains(&n)
        );
        #[cfg(not(unix))]
        let odd = false;
        !odd && e.kind() != std::io::ErrorKind::Unsupported
    };
    let done = f.sync_all();
    #[cfg(target_os = "macos")]
    let done = match done {
        Err(e) if !known(&e) => {
            use std::os::fd::AsRawFd;
            // SAFETY: the descriptor is open for as long as `f` is borrowed.
            if unsafe { libc::fsync(f.as_raw_fd()) } == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        }
        other => other,
    };
    match done {
        Err(e) if !known(&e) => Ok(()),
        other => other,
    }
}

/// Where the app puts a file it saves without asking.
fn captures_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Ok(PathBuf::from(android::downloads_dir().unwrap_or_else(
            || "/storage/emulated/0/Download".to_string(),
        )))
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        #[cfg(target_os = "ios")]
        let dir = app.path().document_dir();
        #[cfg(not(target_os = "ios"))]
        let dir = app.path().download_dir();
        dir.map_err(|e| e.to_string())
    }
}

/// The last part of the name the page gave, so `../x` stays in the folder.
fn leaf(name: &str) -> &str {
    let last = name.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    if last.is_empty() || last == "." || last == ".." {
        "ps4upload-capture.bin"
    } else {
        last
    }
}

/// `name` for the first try, then "name (2).ext", "name (3).ext"...
fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.to_string();
    }
    match name.rfind('.').filter(|&dot| dot > 0) {
        Some(dot) => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        None => format!("{name} ({n})"),
    }
}

/// Write `bytes` to a new file in `dir`; never over one that is there. A failed write leaves
/// nothing behind.
fn save_new(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let name = leaf(name);
    for n in 1..1000 {
        let path = dir.join(numbered(name, n));
        let opened = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        let mut file = match opened {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("write {}: {e}", path.display())),
        };
        if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("write {}: {e}", path.display()));
        }
        return Ok(path);
    }
    Err(format!(
        "write {}: the name is taken",
        dir.join(name).display()
    ))
}

/// The bytes of an IPC body: raw where the webview sends raw bodies, a JSON array of numbers
/// where it falls back to JSON messages.
pub(crate) fn body_bytes(body: &tauri::ipc::InvokeBody) -> Result<Vec<u8>, String> {
    match body {
        tauri::ipc::InvokeBody::Raw(v) => Ok(v.clone()),
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(a)) => a
            .iter()
            .map(|n| {
                n.as_u64()
                    .filter(|&b| b <= 255)
                    .map(|b| b as u8)
                    .ok_or_else(|| "the body is not bytes".to_string())
            })
            .collect(),
        _ => Err("no bytes in the request".into()),
    }
}

/// `%XX` escapes back to bytes, read as UTF-8 (what `encodeURIComponent` wrote).
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(target_os = "android")]
mod android {
    use crate::android_jni::with_env;
    use jni::objects::{JString, JValue};
    use jni::{jni_sig, jni_str, Env};

    /// Android's public Downloads folder, for this user: a work profile or a second user has
    /// another number there. None if Android cannot say.
    pub fn downloads_dir() -> Option<String> {
        with_env(|env| downloads(env).map_err(|e| e.to_string())).ok()
    }

    fn downloads(env: &mut Env) -> jni::errors::Result<String> {
        let kind = env.new_string("Download")?;
        let dir = env
            .call_static_method(
                jni_str!("android/os/Environment"),
                jni_str!("getExternalStoragePublicDirectory"),
                jni_sig!("(Ljava/lang/String;)Ljava/io/File;"),
                &[JValue::Object(&kind)],
            )?
            .l()?;
        let path = env
            .call_method(
                &dir,
                jni_str!("getAbsolutePath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(path)?.try_to_string(env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_secured_and_what_is_no_file_is_left_alone() {
        let p = crate::test_tmp::temp_path(format!("ps4upload-sync-{}", std::process::id()));
        std::fs::write(&p, b"whole").unwrap();
        let sync = |p: String| tauri::async_runtime::block_on(sync_file(p));
        assert_eq!(sync(p.display().to_string()), Ok(()));
        assert_eq!(std::fs::read(&p).unwrap(), b"whole");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(sync(p.display().to_string()), Ok(()));
        assert!(!p.exists(), "it makes no file");
    }

    #[test]
    fn a_taken_name_gets_a_number_and_nothing_is_written_over() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-captures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = save_new(&dir, "shot.png", b"one").unwrap();
        let b = save_new(&dir, "shot.png", b"two").unwrap();
        assert_eq!(a, dir.join("shot.png"));
        assert_eq!(b, dir.join("shot (2).png"));
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_name_stays_in_its_folder() {
        assert_eq!(leaf("shot.png"), "shot.png");
        assert_eq!(leaf("../../etc/x.png"), "x.png");
        assert_eq!(leaf("C:\\Windows\\x.png"), "x.png");
        for odd in ["", "  ", "..", "/", "a/.."] {
            assert_eq!(leaf(odd), "ps4upload-capture.bin", "{odd:?}");
        }
        assert_eq!(numbered("a.tar.gz", 3), "a.tar (3).gz");
        assert_eq!(numbered(".hidden", 2), ".hidden (2)");
        assert_eq!(numbered("plain", 2), "plain (2)");
    }

    #[test]
    fn percent_decoding_undoes_encode_uri_component() {
        assert_eq!(
            percent_decode("%E5%BC%A0%20PS4%20a.png"),
            "\u{5f20} PS4 a.png"
        );
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn body_bytes_takes_raw_or_a_json_byte_array() {
        let raw = tauri::ipc::InvokeBody::Raw(vec![1, 2, 255]);
        assert_eq!(body_bytes(&raw).unwrap(), vec![1, 2, 255]);
        let json = tauri::ipc::InvokeBody::Json(serde_json::json!([0, 137, 80]));
        assert_eq!(body_bytes(&json).unwrap(), vec![0, 137, 80]);
        let bad = tauri::ipc::InvokeBody::Json(serde_json::json!([256]));
        assert!(body_bytes(&bad).is_err());
    }
}
