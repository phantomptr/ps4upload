//! The engine inside the phone app (Android, iOS).
//!
//! A phone app cannot start a second program, so the engine (`ps4upload-engine`) is linked into
//! the app as a library and its HTTP server runs on a task of this process, on the same
//! 127.0.0.1:19310 the desktop sidecar uses. The page calls it exactly as on a computer.
//!
//! Its data folder (AVA1 identity, pairing, engine.log, bug reports) is this app's private data
//! folder: a phone has no home folder for the engine's own lookup.
//!
//! Back from the background, the app checks the engine still answers: iOS can take a suspended
//! app's listening socket away. When it does not answer, the server is started again with the
//! same engine state, so transfers and pairing carry on.

use std::sync::{Mutex, OnceLock};

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};

use crate::engine_probe::{note_start, version_on, ENGINE_HOST, ENGINE_PORT};

/// The engine's state, made once per process: a second start (Android can run setup again when
/// its Activity is recreated) reuses it.
static STATE: OnceLock<ps4upload_engine::AppState> = OnceLock::new();

/// The running server task.
static SERVER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Start the engine's server, unless it is already running.
pub fn start(app: &AppHandle) {
    let state = STATE
        .get_or_init(|| {
            point_engine_at_app_data(app);
            if let Some(dir) = data_dir() {
                crate::crash_hook::set_base_dir(&dir);
                crate::app_reset::finish(&dir);
            }
            ps4upload_engine::AppState::from_env()
        })
        .clone();
    #[cfg(target_os = "android")]
    crate::bg_activity::spawn(app, state.clone());
    let Ok(mut server) = SERVER.lock() else {
        return;
    };
    if server.as_ref().is_some_and(|h| !h.inner().is_finished()) {
        return;
    }
    *server = Some(spawn_server(state));
}

/// Back in front: if the engine no longer answers, stop what is left of its server and serve
/// again.
pub async fn check_listener(app: AppHandle) {
    if version_on(ENGINE_PORT).await.is_some() {
        return;
    }
    eprintln!("[engine] not answering after the app came back: serving again");
    let old = SERVER.lock().ok().and_then(|mut s| s.take());
    if let Some(old) = old {
        old.abort();
        // The old listener is closed once its task has ended.
        let _ = old.await;
    }
    start(&app);
}

fn spawn_server(state: ps4upload_engine::AppState) -> JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        // Every interface, as the desktop engine: friends and PS4Upload Play reach their pages over
        // the home network, and the engine's guard keeps the API to this phone.
        let addr = std::net::SocketAddr::from(([0, 0, 0, 0], ENGINE_PORT));
        let listener = match ps4upload_engine::net::listen(addr).await {
            Ok(l) => l,
            Err(e) => {
                let why = format!("cannot listen on {addr}: {e}");
                eprintln!("[engine] {why}");
                note_start(Some(&why));
                return;
            }
        };
        note_start(None);
        eprintln!(
            "[engine] {} in the app, listening on http://{addr}",
            ps4upload_engine::VERSION
        );
        if let Err(e) = ps4upload_engine::serve(listener, state).await {
            eprintln!("[engine] server stopped: {e}");
        }
    })
}

/// The engine's data folder, once [`start`] has named it.
pub fn data_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(ps4upload_core::state_dir::DATA_DIR_ENV)
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

/// Point the engine's data folder at this app's private data folder before the engine reads it.
/// An explicit `PS4UPLOAD_DATA_DIR` wins.
fn point_engine_at_app_data(app: &AppHandle) {
    let var = ps4upload_core::state_dir::DATA_DIR_ENV;
    if std::env::var_os(var).is_some_and(|v| !v.is_empty()) {
        return;
    }
    match app.path().app_data_dir() {
        Ok(base) => {
            let dir = base.join("ps4upload");
            if let Err(e) = std::fs::create_dir_all(&dir) {
                eprintln!(
                    "[engine] cannot create the data folder {}: {e}",
                    dir.display()
                );
                return;
            }
            // Set before the engine's state is made; nothing else touches the environment at
            // this point of startup.
            std::env::set_var(var, &dir);
        }
        Err(e) => eprintln!("[engine] no app data folder for the engine: {e}"),
    }
}
