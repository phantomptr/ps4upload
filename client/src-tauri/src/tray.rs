//! Keep running in the background: minimize or close to the system tray (the menu bar on macOS).
//! Desktop only, and off until the person turns it on in Settings: the page calls
//! `tray_configure` with the two switches (and the menu's words in the app's language) at start
//! and whenever they change.
//!
//! * Windows: the notification area. Linux: the AppIndicator tray (needs
//!   libayatana-appindicator3 or libappindicator3; without it there is no tray, and closing or
//!   minimizing does what it always did: a window is never hidden where it cannot be found).
//! * macOS: the menu bar. Closing hides the window and its Dock icon; so does hiding the app
//!   (Cmd+H, PS4Upload › Hide) while closing goes to the menu bar. The menu bar icon's Show or
//!   launching the app again brings it back. Minimizing stays the system's (to the Dock).
//!
//! Quit in the tray menu quits: the engine stops with the app (`RunEvent::Exit` in lib.rs).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime, Window, WindowEvent};

const TRAY_ID: &str = "ps4upload-main";

static MINIMIZE: AtomicBool = AtomicBool::new(false);
static CLOSE: AtomicBool = AtomicBool::new(false);
/// The tray icon exists (created, not removed).
static SHOWN: AtomicBool = AtomicBool::new(false);
/// The words the menu was built with: rebuilt when the language changes.
static LABELS: Mutex<Option<Labels>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Labels {
    pub show: String,
    pub quit: String,
    pub tooltip: String,
}

#[derive(Debug, serde::Serialize)]
pub struct TrayStatus {
    /// This system can show a tray icon at all.
    pub available: bool,
    /// The icon is up now (one of the switches is on).
    pub active: bool,
}

/// Whether this system can show a tray icon. Windows and macOS always can; Linux needs the
/// AppIndicator library, which the tray code loads at run time (and panics without).
pub fn available() -> bool {
    #[cfg(target_os = "linux")]
    {
        const LIBS: [&str; 4] = [
            "libayatana-appindicator3.so.1",
            "libayatana-appindicator3.so",
            "libappindicator3.so.1",
            "libappindicator3.so",
        ];
        let library = LIBS.iter().any(|name| {
            let Ok(c) = std::ffi::CString::new(*name) else {
                return false;
            };
            // SAFETY: dlopen/dlclose with a valid C string; the handle is only closed again.
            unsafe {
                let h = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY);
                if h.is_null() {
                    false
                } else {
                    libc::dlclose(h);
                    true
                }
            }
        });
        library && !gnome_without_tray()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// GNOME shows no tray icons of its own: an extension does (Ubuntu has it on), and with it off the
/// icon goes nowhere. Other desktops may show it in ways the session bus doesn't tell of.
#[cfg(target_os = "linux")]
fn gnome_without_tray() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    is_gnome(&desktop) && watcher_runs() == Some(false)
}

/// `XDG_CURRENT_DESKTOP` is a list: "ubuntu:GNOME", "GNOME-Classic:GNOME".
#[cfg(any(target_os = "linux", test))]
fn is_gnome(desktop: &str) -> bool {
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("gnome"))
}

/// Whether something on the session bus takes tray icons; None when the bus does not say in 2 s.
#[cfg(target_os = "linux")]
fn watcher_runs() -> Option<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    // Not waited for on this thread's own runtime: the page's command may run on it.
    tauri::async_runtime::spawn(async move {
        let ask = async {
            let bus = zbus::Connection::session().await?;
            let name = "org.freedesktop.DBus";
            let reply = bus
                .call_method(
                    Some(name),
                    "/org/freedesktop/DBus",
                    Some(name),
                    "NameHasOwner",
                    &("org.kde.StatusNotifierWatcher",),
                )
                .await?;
            reply.body().deserialize::<bool>()
        };
        let _ = tx.send(ask.await.ok());
    });
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .ok()
        .flatten()
}

/// Brings the main window back (from the tray, a second launch, the Dock).
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.set_dock_visibility(true);
        let _ = app.show();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn hide_main<R: Runtime>(window: &Window<R>) {
    let _ = window.hide();
    #[cfg(target_os = "macos")]
    let _ = window.app_handle().set_dock_visibility(false);
}

/// Hiding the app (Cmd+H) goes to the menu bar while "Keep running in the menu bar" is on: the
/// Dock icon goes as it does on close. Off, Cmd+H is the system's own, Dock icon kept.
#[cfg(target_os = "macos")]
fn hidden_goes_to_menu_bar() -> bool {
    SHOWN.load(Ordering::SeqCst) && CLOSE.load(Ordering::SeqCst)
}

/// The app was hidden (Cmd+H, the app menu's Hide, Hide in the Dock or the app switcher).
#[cfg(target_os = "macos")]
fn on_app_hidden<R: Runtime>(app: &AppHandle<R>) {
    if !hidden_goes_to_menu_bar() {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    let _ = app.set_dock_visibility(false);
}

/// Watches for the app being hidden, once per run (macOS).
#[cfg(target_os = "macos")]
fn watch_app_hidden<R: Runtime>(app: &AppHandle<R>) {
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use std::ptr::NonNull;
    use std::sync::Once;

    static WATCHING: Once = Once::new();
    WATCHING.call_once(|| {
        let (Some(center_class), Some(strings)) = (
            AnyClass::get(c"NSNotificationCenter"),
            AnyClass::get(c"NSString"),
        ) else {
            return;
        };
        let app = app.clone();
        // Runs on the thread that hid the app: the main thread.
        let block = RcBlock::new(move |_note: NonNull<AnyObject>| on_app_hidden(&app));
        // SAFETY: documented Foundation selectors; every object checked for nil before use. The
        // centre copies the block and keeps it (and the registration) for the life of the app.
        unsafe {
            let center: *mut AnyObject = msg_send![center_class, defaultCenter];
            // NSApplicationDidHideNotification's value is its own name.
            let name: *mut AnyObject = msg_send![
                strings,
                stringWithUTF8String: c"NSApplicationDidHideNotification".as_ptr()
            ];
            if center.is_null() || name.is_null() {
                return;
            }
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _observer: *mut AnyObject = msg_send![
                center,
                addObserverForName: name,
                object: nil,
                queue: nil,
                usingBlock: &*block
            ];
        }
    });
}

fn build<R: Runtime>(app: &AppHandle<R>, labels: &Labels) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "tray-show", &labels.show, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", &labels.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(&labels.tooltip)
        .menu(&menu)
        // Windows / Linux: a click shows the window, the menu is on right-click. macOS: a click
        // opens the menu, as menu bar icons do.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => show_main(app),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

/// Turns the two switches on or off. The icon is up while either is on.
#[tauri::command]
pub fn tray_configure<R: Runtime>(
    app: AppHandle<R>,
    minimize: bool,
    close: bool,
    labels: Labels,
) -> Result<TrayStatus, String> {
    let available = available();
    let want = available && (minimize || close);
    let mut current = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    if want && (!SHOWN.load(Ordering::SeqCst) || current.as_ref() != Some(&labels)) {
        let _ = app.remove_tray_by_id(TRAY_ID);
        // A tray library that loads but fails (some Linux desktops) must not take the app down.
        let made = crate::crash_hook::optional("the tray icon", || build(&app, &labels));
        match made {
            Some(Ok(())) => {
                SHOWN.store(true, Ordering::SeqCst);
                *current = Some(labels);
                #[cfg(target_os = "macos")]
                watch_app_hidden(&app);
            }
            Some(Err(e)) => {
                SHOWN.store(false, Ordering::SeqCst);
                return Err(format!("could not add the tray icon: {e}"));
            }
            None => {
                SHOWN.store(false, Ordering::SeqCst);
                return Err("could not add the tray icon".into());
            }
        }
    } else if !want && SHOWN.swap(false, Ordering::SeqCst) {
        let _ = app.remove_tray_by_id(TRAY_ID);
        *current = None;
        // Nothing to come back from: make sure the window is not left hidden.
        show_main(&app);
    }
    MINIMIZE.store(minimize, Ordering::SeqCst);
    CLOSE.store(close, Ordering::SeqCst);
    Ok(TrayStatus {
        available,
        active: SHOWN.load(Ordering::SeqCst),
    })
}

/// The main window's events: close and minimize go to the tray when asked and the icon is up.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if window.label() != "main" || !SHOWN.load(Ordering::SeqCst) {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } if CLOSE.load(Ordering::SeqCst) => {
            api.prevent_close();
            hide_main(window);
            // The page says once that a downloaded update waits for the app to be quit.
            {
                use tauri::Emitter;
                let _ = window.emit("tray-closed", ());
            }
        }
        // Minimizing shows up as a resize on Windows and Linux; on macOS it stays the Dock's.
        WindowEvent::Resized(_)
            if !cfg!(target_os = "macos")
                && MINIMIZE.load(Ordering::SeqCst)
                && window.is_minimized().unwrap_or(false) =>
        {
            hide_main(window);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::is_gnome;

    #[test]
    fn gnome_is_known_by_its_name_in_the_list() {
        for d in ["GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME"] {
            assert!(is_gnome(d), "{d}");
        }
        for d in ["", "KDE", "XFCE", "X-Cinnamon", "sway"] {
            assert!(!is_gnome(d), "{d}");
        }
    }
}
