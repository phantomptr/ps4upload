//! PS4Upload's app shell: one window, and on desktop the engine sidecar started with the app and
//! stopped when it exits. The page talks to the engine over HTTP (127.0.0.1:19310); its only
//! Tauri commands of our own turn a file picked on a phone into a real path (`picked_files.rs`),
//! keep the app running in the tray when asked (`tray.rs`), find, download and install updates
//! (`updates.rs`, `self_install.rs`, `update_android.rs`) and, on a computer, restart the engine
//! when it stops answering (`engine.rs`), keep the computer awake while a job runs
//! (`keep_awake.rs`) and add the engine to a coding agent (`agent_mcp.rs`); and what Play needs of the
//! system: full screen on phones, controllers, picture in picture, screenshots (`system_bars.rs`,
//! `pad_*.rs`, `pip_*.rs`, `save_*.rs`, `game_mode.rs`, `linux_*.rs`).
//! Plugins: file dialogs (pick what to upload, where to save a download), file writes (only to a
//! path the user picked in the save dialog: the dialog adds it to the fs scope), "Show in folder",
//! system notifications (a job finished or failed while the app was in the background), and
//! `ps4upload://` links (`open_links.rs`); on a computer also single instance: a second launch
//! focuses the first and hands it its .pkg file or link (`opened_files.rs`).
//!
//! Phones (Android, iOS): an app cannot start a second program there, so the engine is linked
//! into the app as a library and serves on the same 127.0.0.1:19310 from a task of this process
//! (`engine_mobile.rs`).

#[cfg(target_os = "android")]
mod android_bg;
#[cfg(target_os = "android")]
mod android_jni;
// Work that goes on while the Android app is in the background.
#[cfg(any(mobile, test))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod bg_activity;
// Adding the engine to the coding agents on this computer (desktop only).
#[cfg(desktop)]
mod agent_mcp;
// What the app leaves behind when it dies, and the message when it cannot start.
#[cfg_attr(mobile, allow(dead_code))]
mod crash_hook;
#[cfg(desktop)]
mod engine;
#[cfg(mobile)]
mod engine_mobile;
mod engine_probe;
mod esc_keeper;
// Settings: "Reset all settings & data".
mod app_reset;
// What the system gives a game, while a stream plays.
mod game_mode;
// Linux: the graphics switches the web view starts with, and the video decoder probe.
mod linux_gpu;
mod linux_va;
// Linux: a dead web process reloads the page instead of leaving a white window.
mod linux_webview;
mod open_links;
mod opened_files;
// Keep the computer awake while a job runs (desktop only).
#[cfg(desktop)]
mod keep_awake;
// What a stream sends back to the controller: rumble, light bar, player number.
#[cfg(desktop)]
mod pad_dualsense;
// Controllers on Linux, where the web view may see none, and on Windows.
#[cfg(desktop)]
mod pad_native;
// A DualSense's or DualShock 4's touchpad and motion while a stream plays.
#[cfg(desktop)]
mod pad_touchpad;
mod picked_files;
// The picture-in-picture window keeps the picture's shape and its place (desktop only).
#[cfg(desktop)]
mod pip_place;
mod pip_window;
#[cfg(target_os = "linux")]
mod quit_signals;
// The Mac and Linux web views' 60 pictures a second limit, off (Remote Play).
#[cfg(any(target_os = "macos", target_os = "linux", test))]
mod screen_rate;
// Play's screenshots and clips: files saved with no dialog, and the phone's photo library.
mod save_files;
mod save_photos;
mod self_install;
// A PS4 screenshot or clip to Android's share sheet.
mod share_sheet;
mod shell_error;
// Full screen on phones, and controllers on iOS and the Mac.
mod system_bars;
// The engine's own file: where its data folder is, for the crash reports that go beside it. (The
// app on a computer does not link the engine.)
#[cfg(desktop)]
#[path = "../../../engine/crates/ps4upload-core/src/state_dir.rs"]
#[allow(dead_code)]
mod state_dir;
#[cfg(test)]
mod test_tmp;
mod update_android;
mod update_fetch;
mod update_files;
mod update_signature;
mod update_sources;
mod updates;
mod user_config;
// The window opens at the size and place it was left (desktop only).
#[cfg(desktop)]
mod window_state;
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
            app_reset::app_data_reset,
            app_reset::app_close_after_reset,
            open_links::open_links_take,
            opened_files::opened_files_take,
            engine_probe::engine_start_error,
            game_mode::game_mode_set,
            linux_gpu::linux_graphics_get,
            linux_gpu::linux_graphics_safe_mode_set,
            linux_gpu::linux_gpu_renderer_set,
            linux_gpu::linux_video_hardware_seen,
            linux_gpu::linux_video_software_set,
            linux_gpu::linux_video_starting,
            linux_va::linux_video_probe,
            pip_window::pip_set_on_top,
            pip_window::pip_set_shape,
            save_files::save_binary_file,
            save_files::sync_file,
            esc_keeper::esc_keep,
            save_photos::save_to_photos,
            share_sheet::share_sheet_new,
            share_sheet::share_sheet_open,
            share_sheet::share_sheet_discard,
            system_bars::android_system_ui,
            system_bars::focus_webview,
            system_bars::hold_controller_home,
            system_bars::set_status_bar_hidden,
            picked_files::picked_stage,
            picked_files::picked_cancel,
            picked_files::picked_release,
            tray::tray_configure,
            user_config::user_config_load,
            user_config::user_config_save,
            user_config::user_config_path_resolved,
            updates::update_check,
            updates::update_download,
            update_sources::update_mirrors,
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

/// The first time, or when its old place is gone: the middle of the screen, made to fit a small
/// one.
#[cfg(desktop)]
fn center_main(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    if let (Some(monitor), Ok(size)) = (monitor, win.outer_size()) {
        let max_w = (monitor.size().width as f64 * 0.95) as u32;
        let max_h = (monitor.size().height as f64 * 0.90) as u32;
        if size.width > max_w || size.height > max_h {
            let _ = win.set_size(tauri::PhysicalSize::new(
                size.width.min(max_w),
                size.height.min(max_h),
            ));
        }
    }
    let _ = win.center();
}

/// Started as the Linux video decoder probe (a child of the app, see linux_va.rs): answers, then
/// exits the process. False for a normal launch and on other systems.
pub fn gst_probe_child() -> bool {
    linux_va::gst_probe_child()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crash_hook::install();
    // A white window on several Linux graphics stacks: which of WebKit's renderers to turn off, and
    // when none, is in linux_gpu.rs. A value set by hand wins. First the AppImage's one restart
    // with the system's own Wayland and video driver libraries where its copies do not work. Before
    // anything else starts a thread or the web view.
    #[cfg(target_os = "linux")]
    {
        linux_gpu::restore_tmpdir();
        linux_gpu::reexec_with_system_libs();
        linux_gpu::apply();
    }
    // Started by an update (Windows portable): the old version is still on its way out. Wait for
    // it before anything else, or its single-instance lock sends this launch away and its engine
    // still holds the port.
    #[cfg(desktop)]
    self_install::wait_for_previous_instance();
    // The program file as it is now: an install still working from the last quit may replace it
    // under this launch (`update_wait_for_install` then starts the new one).
    #[cfg(desktop)]
    self_install::note_program();

    // Where the engine will listen, before the page that has to know is made.
    #[cfg(desktop)]
    engine::choose_port();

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
    let builder = builder.plugin(
        tauri::plugin::Builder::<tauri::Wry>::new("engine-port")
            .js_init_script(engine::page_script())
            .build(),
    );
    #[cfg(desktop)]
    let builder = builder.invoke_handler(commands![
        engine::engine_restart,
        agent_mcp::agent_mcp_status,
        agent_mcp::agent_mcp_add,
        agent_mcp::agent_mcp_remove,
        agent_mcp::agent_mcp_bridge_path,
        keep_awake::keep_awake,
        pad_dualsense::pad_dualsense_light,
        pad_dualsense::pad_dualsense_player,
        pad_dualsense::pad_dualsense_reset,
        pad_dualsense::pad_dualsense_rumble,
        pad_dualsense::pad_dualsense_stats,
        pad_native::pad_native_start,
        pad_touchpad::pad_touchpad_set,
        keep_awake::keep_awake_supported
    ]);
    #[cfg(mobile)]
    let builder = builder.invoke_handler(commands![
        app_update_platform,
        bg_activity::bg_work_hold,
        bg_activity::bg_strings
    ]);
    let built = builder
        .on_window_event(|_window, _event| {
            #[cfg(desktop)]
            tray::on_window_event(_window, _event);
            #[cfg(desktop)]
            pip_window::on_window_event(_window, _event);
            #[cfg(desktop)]
            pip_place::on_window_event(_window, _event);
            #[cfg(desktop)]
            window_state::on_window_event(_window, _event);
        })
        .setup(|_app| {
            #[cfg(target_os = "linux")]
            crash_hook::optional("the desktop's title bar buttons", || {
                linux_gpu::use_desktop_title_buttons();
            });
            // Tauri turns an error from setup into a panic with no explanation, and the app is
            // nothing without this window: end here and say why.
            #[cfg(desktop)]
            if let Err(e) = pip_window::build_main(_app.handle()) {
                crash_hook::fatal(crash_hook::Stage::Window, &e.to_string());
            }
            #[cfg(mobile)]
            pip_window::build_main(_app.handle())?;
            // Mac and Linux: the page may draw as often as the screen shows (screen_rate.rs).
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                use tauri::Manager;
                if let Some(w) = _app.get_webview_window("main") {
                    screen_rate::lift(&w);
                }
            }
            // Linux: a web process that dies reloads the page instead of leaving the window white.
            #[cfg(target_os = "linux")]
            {
                use tauri::Manager;
                if let Some(w) = _app.get_webview_window("main") {
                    linux_webview::watch(_app.handle(), &w);
                }
            }
            #[cfg(desktop)]
            window_state::place_main(_app.handle(), center_main);
            // SIGTERM and Ctrl+C quit as Quit does, so the web view does not crash.
            #[cfg(target_os = "linux")]
            quit_signals::spawn(_app.handle().clone());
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
                #[cfg(target_os = "android")]
                share_sheet::sweep(_app.handle());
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
                            engine::port()
                        ),
                        Err(e) => {
                            let _ = crash_hook::stderr_line(&format!(
                                "[tauri] engine not started: {e}"
                            ));
                        }
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match built {
        Ok(app) => app,
        #[cfg(desktop)]
        Err(e) => crash_hook::fatal(crash_hook::Stage::Start, &e.to_string()),
        #[cfg(mobile)]
        Err(e) => panic!("the app could not be built: {e}"),
    };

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
            // Linux: this run with Faster video did not crash (linux_gpu.rs).
            #[cfg(target_os = "linux")]
            {
                linux_webview::set_exiting();
                linux_gpu::gpu_renderer_clean_exit();
            }
            #[cfg(desktop)]
            {
                window_state::flush();
                tauri::async_runtime::block_on(game_mode::game_mode_release_on_exit());
                keep_awake::release_on_exit();
                pad_touchpad::pad_touchpad_stop_on_exit();
                pad_native::pad_native_stop_on_exit();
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
