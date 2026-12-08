//! PS4Upload's app shell: one window, and on desktop the engine sidecar started with the app and
//! stopped when it exits. The page talks to the engine over HTTP (127.0.0.1:19123); there are no
//! Tauri commands yet.
//!
//! Phones: the engine cannot run as a separate program there. PS5Upload links its engine into the
//! app as a library; that comes once the PS4 engine crate exists, so the phone app shows the
//! engine as not answering for now.

#[cfg(desktop)]
mod engine;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .setup(|_app| {
            // Start the engine in the background; the page polls /api/version and shows its state,
            // so a failure here is logged and the window stays usable.
            #[cfg(desktop)]
            tauri::async_runtime::spawn(async {
                match engine::start().await {
                    Ok(()) => eprintln!(
                        "[tauri] engine ready at http://{}:{}",
                        engine::ENGINE_HOST,
                        engine::ENGINE_PORT
                    ),
                    Err(e) => eprintln!("[tauri] engine not started: {e}"),
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the PS4Upload app");

    // `RunEvent::Exit` fires once, when the run loop ends however the windows closed: the engine
    // is stopped before the process leaves. Its stdin parent watch covers a crash.
    app.run(|_handle, event| {
        if let tauri::RunEvent::Exit = event {
            #[cfg(desktop)]
            tauri::async_runtime::block_on(engine::stop());
        }
    });
}
