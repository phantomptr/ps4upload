//! PS4Upload's app shell: one window, and on desktop the engine sidecar started with the app and
//! stopped when it exits. The page talks to the engine over HTTP (127.0.0.1:19123); its only
//! Tauri commands of our own turn a file picked on a phone into a real path (`picked_files.rs`),
//! keep the app running in the tray when asked (`tray.rs`), find, download and install updates
//! (`updates.rs`, `self_install.rs`, `update_android.rs`) and, on a computer, restart the engine
//! when it stops answering (`engine.rs`).
//! Plugins: file dialogs (pick what to upload, where to save a download), file writes (only to a
//! path the user picked in the save dialog: the dialog adds it to the fs scope), "Show in folder",
//! system notifications (a job finished or failed while the app was in the background), and
//! `ps4upload://` links (`open_links.rs`); on a computer also single instance: a second launch
//! focuses the first and hands it its .pkg file or link (`opened_files.rs`).
//!
//! Phones (Android, iOS): an app cannot start a second program there, so the engine is linked
//! into the app as a library and serves on the same 127.0.0.1:19123 from a task of this process
//! (`engine_mobile.rs`).

#[cfg(desktop)]
mod engine;
#[cfg(mobile)]
mod engine_mobile;
mod engine_probe;
mod open_links;
mod opened_files;
mod picked_files;
mod self_install;
mod shell_error;
#[cfg(test)]
mod test_tmp;
mod update_android;
mod update_fetch;
mod update_files;
mod update_signature;
mod updates;
// Keep running in the background: minimize or close to the tray (desktop only).
#[cfg(desktop)]
mod tray;
#[cfg(mobile)]
mod tray {
    /// No tray on a phone.
    #[derive(serde::Serialize)]
    pub struct TrayStatus {
        available: bool,
        active: bool,
    }

    #[tauri::command]
    pub fn tray_configure(
        _minimize: bool,
        _close: bool,
        _labels: std::collections::HashMap<String, String>,
    ) -> TrayStatus {
        TrayStatus {
            available: false,
            active: false,
        }
    }
}

#[cfg(mobile)]
#[tauri::command]
fn app_update_platform() -> &'static str {
    if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_arch = "arm") {
        "android-armv7"
    } else {
        "android"
    }
}

/// The commands every platform has, and the ones given (a computer's or a phone's own).
macro_rules! commands {
    ($($own:path),*) => {
        tauri::generate_handler![
            $($own,)*
            open_links::open_links_take,
            opened_files::opened_files_take,
            picked_files::picked_stage,
            picked_files::picked_cancel,
            picked_files::picked_release,
            tray::tray_configure,
            updates::update_check,
            updates::update_download,
            update_fetch::update_download_cancel,
            self_install::update_install,
            self_install::update_install_on_quit,
            self_install::update_quit_for_manual_install,
            self_install::update_wait_for_install,
            self_install::update_can_self_install,
            update_files::update_last_install,
            update_files::update_forget_failure,
            update_files::update_old_downloads,
            update_files::update_remove_old_downloads,
            update_files::update_open_log,
            update_android::update_download_apk
        ]
    };
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Started by an update (Windows portable): the old version is still on its way out. Wait for
    // it before anything else, or its single-instance lock sends this launch away and its engine
    // still holds the port.
    #[cfg(desktop)]
    self_install::wait_for_previous_instance();
    // The program file as it is now: an install still working from the last quit may replace it
    // under this launch (`update_wait_for_install` then starts the new one).
    #[cfg(desktop)]
    self_install::note_program();

    let builder = tauri::Builder::default();
    // Single instance first, before any window or the engine: a second launch (another
    // shortcut, a .pkg opened with the app, a ps4upload:// link on Windows and Linux) calls this in
    // the running app with its arguments and then quits, so two apps never fight over the engine.
    // A phone app is one instance by construction.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
        if opened_files::push(opened_files::package_args(
            &argv,
            std::path::Path::new(&cwd),
        )) {
            use tauri::Emitter;
            let _ = app.emit(opened_files::EVENT, ());
        }
        tray::show_main(app);
    }));
    let builder = builder
        // ps4upload:// links, after single instance so a second launch's link reaches this one.
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());
    #[cfg(desktop)]
    let builder = builder.invoke_handler(commands![engine::engine_restart]);
    #[cfg(mobile)]
    let builder = builder.invoke_handler(commands![app_update_platform]);
    let app = builder
        .on_window_event(|_window, _event| {
            #[cfg(desktop)]
            tray::on_window_event(_window, _event);
        })
        .setup(|_app| {
            // A package this launch was asked to open (Windows and Linux pass it as an argument;
            // macOS sends RunEvent::Opened below). The page takes it when it loads.
            #[cfg(desktop)]
            {
                let argv: Vec<String> = std::env::args_os()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                let cwd = std::env::current_dir().unwrap_or_default();
                opened_files::push(opened_files::package_args(&argv, &cwd));
            }
            // ps4upload:// links: the one this launch was opened with, and any that arrive later.
            // Installers register the scheme (bundle config); Windows and Linux also register it
            // at run time, for the portable zip and the AppImage.
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                #[cfg(any(windows, target_os = "linux"))]
                if let Err(e) = _app.deep_link().register_all() {
                    eprintln!("[tauri] could not register ps4upload:// links: {e}");
                }
                if let Ok(Some(urls)) = _app.deep_link().get_current() {
                    open_links::push(&urls);
                }
                let handle = _app.handle().clone();
                _app.deep_link().on_open_url(move |event| {
                    if open_links::push(&event.urls()) {
                        use tauri::Emitter;
                        let _ = handle.emit(open_links::EVENT, ());
                        #[cfg(desktop)]
                        tray::show_main(&handle);
                    }
                });
            }
            // Start the engine in the background; the page polls /api/version and shows its state,
            // so a failure here is logged and the window stays usable.
            #[cfg(mobile)]
            {
                engine_mobile::start(_app.handle());
                // After the engine's start: that is what names the engine's data folder.
                picked_files::sweep(_app.handle(), engine_mobile::data_dir());
                #[cfg(target_os = "android")]
                update_android::sweep(_app.handle());
            }
            #[cfg(desktop)]
            {
                // A helper placed in the resource folder by hand wins; release builds carry it
                // inside the engine instead (engine build.rs), so this is normally None.
                use tauri::Manager;
                let helper_elf = _app
                    .path()
                    .resource_dir()
                    .ok()
                    .map(|dir| dir.join("ps4upload.elf"))
                    .filter(|p| p.is_file());
                tauri::async_runtime::spawn(async move {
                    match engine::start(helper_elf).await {
                        Ok(()) => eprintln!(
                            "[tauri] engine ready at http://{}:{}",
                            engine::ENGINE_HOST,
                            engine::ENGINE_PORT
                        ),
                        Err(e) => eprintln!("[tauri] engine not started: {e}"),
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the PS4Upload app");

    // `RunEvent::Exit` fires once, when the run loop ends however the windows closed: the engine
    // is stopped before the process leaves. Its stdin parent watch covers a crash. On a phone the
    // engine ends with the app's process.
    app.run(|_handle, event| {
        // Back from the background: iOS may have taken the engine's listening socket away.
        #[cfg(mobile)]
        if let tauri::RunEvent::Resumed = &event {
            tauri::async_runtime::spawn(engine_mobile::check_listener(_handle.clone()));
        }
        // macOS: the Dock icon clicked or the app opened again while the window is in the menu
        // bar brings it back.
        // macOS hands files opened with the app ("Open With", a double-click) to the running
        // process as an event, at launch and later alike.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            if opened_files::push(opened_files::package_urls(urls)) {
                use tauri::Emitter;
                let _ = _handle.emit(opened_files::EVENT, ());
                tray::show_main(_handle);
            }
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = &event {
            tray::show_main(_handle);
        }
        if let tauri::RunEvent::Exit = event {
            #[cfg(desktop)]
            {
                // Bounded: a stop that waits for an engine still starting must not hold the quit,
                // and an update waiting for it. An engine left then ends with this process, whose
                // end closes its input.
                let _ = tauri::async_runtime::block_on(async {
                    tokio::time::timeout(std::time::Duration::from_secs(7), engine::stop()).await
                });
                // A downloaded update set to install when the app quits: its script waits for this
                // process to end. After the engine's stop, whose program it replaces.
                self_install::install_armed_on_quit();
            }
        }
    });
}
