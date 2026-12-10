//! The `ps4upload-engine` sidecar: find it, start it, wait until `/api/version` answers, stop it
//! when the app exits. The same lifecycle as PS5Upload's shell, trimmed to the essentials.
//!
//! The engine listens on 127.0.0.1:19123 (PS5Upload's is 19113, so both can run on one computer).
//! An engine already answering there is used as it is and never stopped by this app: one the
//! developer runs from `make engine`, say.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout, Instant};

use crate::engine_probe::READINESS_PROBE;
pub use crate::engine_probe::{probe, ENGINE_HOST, ENGINE_PORT};

const READINESS_TIMEOUT: Duration = Duration::from_secs(30);
const READINESS_POLL: Duration = Duration::from_millis(200);
/// How long `stop()` gives the engine to exit on its own after its stdin closes.
const SHUTDOWN_EOF_GRACE: Duration = Duration::from_secs(2);

#[cfg(windows)]
const ENGINE_FILE: &str = "ps4upload-engine.exe";
#[cfg(not(windows))]
const ENGINE_FILE: &str = "ps4upload-engine";

/// The engine this app started, if any.
static CHILD: Mutex<Option<Child>> = Mutex::const_new(None);

/// The bundled helper the first start was given, kept for a restart.
static HELPER_ELF: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Where the engine binary is, first found wins:
/// 1. `PS4UPLOAD_ENGINE_BIN` (a developer's own build anywhere);
/// 2. next to this app's executable (where a bundle puts its sidecar);
/// 3. in a debug build, the repo's `engine/target/{debug,release}` (`make engine`).
pub fn find_engine_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PS4UPLOAD_ENGINE_BIN").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        let beside = dir.join(ENGINE_FILE);
        if beside.is_file() {
            return Some(beside);
        }
    }
    if cfg!(debug_assertions) {
        // client/src-tauri -> repo root.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for profile in ["debug", "release"] {
            let p = root.join("engine/target").join(profile).join(ENGINE_FILE);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Start the engine and wait until it answers. Idempotent: an engine already answering (ours
/// or not) is used as it is.
///
/// `helper_elf`: the helper the app bundles (`<resource dir>/ps4upload.elf` in a release build),
/// passed as `PS4UPLOAD_HELPER_ELF` for "Send helper". None (a dev build without it) leaves the
/// engine to its own lookup.
pub async fn start(helper_elf: Option<PathBuf>) -> Result<(), String> {
    let _ = HELPER_ELF.set(helper_elf.clone());
    let mut guard = CHILD.lock().await;
    if probe().await {
        if guard.is_none() {
            eprintln!("[engine] using the engine already answering on {ENGINE_HOST}:{ENGINE_PORT}");
        }
        return Ok(());
    }
    // Our child is registered but not answering: replace it.
    if let Some(mut old) = guard.take() {
        let _ = old.kill().await;
        let _ = old.wait().await;
    }

    let binary = find_engine_binary().ok_or_else(|| {
        format!("{ENGINE_FILE} not found: build it with `make engine`, or set PS4UPLOAD_ENGINE_BIN")
    })?;
    let mut cmd = Command::new(&binary);
    cmd.stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        // Piped stdin: the engine's parent watch (PS4UPLOAD_PARENT_WATCH) exits on EOF, which the
        // OS delivers however this process ends (a crash, a forced quit), so no engine is left
        // holding the port.
        .stdin(std::process::Stdio::piped())
        .env("PS4UPLOAD_PARENT_WATCH", "1")
        .env("PS4UPLOAD_ENGINE_PORT", ENGINE_PORT.to_string())
        .env("RUST_BACKTRACE", "1")
        // The graceful path: the child is killed when its handle drops.
        .kill_on_drop(true);
    if let Some(elf) = &helper_elf {
        cmd.env("PS4UPLOAD_HELPER_ELF", elf);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("starting {}: {e}", binary.display()))?;
    eprintln!(
        "[engine] started {} (pid {:?})",
        binary.display(),
        child.id()
    );

    let deadline = Instant::now() + READINESS_TIMEOUT;
    loop {
        if probe().await {
            *guard = Some(child);
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("the engine exited before answering ({status})"));
        }
        if Instant::now() >= deadline {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!(
                "the engine did not answer {READINESS_PROBE} within {} s",
                READINESS_TIMEOUT.as_secs()
            ));
        }
        sleep(READINESS_POLL).await;
    }
}

/// Stop the engine this app started (never one it found running): close its stdin so it can
/// finish on its own terms, then kill it after a short grace. Safe to call twice.
pub async fn stop() {
    let Some(mut child) = CHILD.lock().await.take() else {
        return;
    };
    drop(child.stdin.take());
    if timeout(SHUTDOWN_EOF_GRACE, child.wait()).await.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

/// Stop the engine this app started (if any) and start it again, waiting until it answers. An
/// engine this app did not start is never stopped: when one answers, it is used as it is.
pub async fn restart() -> Result<(), String> {
    stop().await;
    start(HELPER_ELF.get().cloned().flatten()).await
}

/// The page's Restart engine button (shown while the engine does not answer).
#[tauri::command]
pub async fn engine_restart() -> Result<(), String> {
    eprintln!("[engine] restart asked from the page");
    restart().await
}
