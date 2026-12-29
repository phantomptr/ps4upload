//! Esc for the game while the stream's picture fills the screen and holds the mouse (Windows).
//!
//! A web view ends its pointer lock on every Esc it sees, before the page. In the browser a page can
//! keep Esc with its own full screen and the keyboard lock; the app fills the screen with its window,
//! so a quick Esc meant for the game never arrived and took the mouse away. WebView2 asks its host
//! about Esc first (`AcceleratorKeyPressed`, always raised for Esc, before the web view's own
//! handling, which a key marked handled never reaches). So Esc is taken there and handed to the
//! page as [`ESC_EVENT`]; the page sends it to the game, or leaves full screen when it is held.
//!
//! Only while the page says so, again and again (`lib/escKeeper.ts`): one that stopped answering gets
//! no key kept from the web view, whose Esc then gives the mouse back. Elsewhere: nothing to do.

/// The event the page gets for an Esc taken from the web view.
#[cfg(windows)]
const ESC_EVENT: &str = "esc-kept";

/// The page holds the mouse in full screen (`on`, sent again every 200 ms), or no longer does.
#[tauri::command]
pub fn esc_keep(window: tauri::WebviewWindow, on: bool) {
    #[cfg(windows)]
    esc::keep(&window, on);
    #[cfg(not(windows))]
    let _ = (window, on);
}

/// Which Esc is taken from the web view: decided when the key goes down, and followed to its key-up,
/// so the page never gets half a press.
#[cfg(any(windows, test))]
#[derive(Debug, Default)]
struct EscKeeper {
    taken: bool,
}

#[cfg(any(windows, test))]
impl EscKeeper {
    /// An Esc on its way to the web view; true when it is taken. `keep`: the page asked for it;
    /// `repeat`: the key was already down.
    fn key(&mut self, down: bool, repeat: bool, keep: bool) -> bool {
        if down && !repeat {
            self.taken = keep;
        }
        let take = self.taken;
        if !down {
            self.taken = false;
        }
        take
    }
}

#[cfg(windows)]
mod esc {
    use super::{EscKeeper, ESC_EVENT};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tauri::Emitter;
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
        COREWEBVIEW2_PHYSICAL_KEY_STATUS,
    };

    const VK_ESCAPE: u32 = 0x1B;
    /// How long the page's word counts.
    const GOOD_FOR: Duration = Duration::from_secs(1);

    #[derive(Default)]
    struct State {
        until: Option<Instant>,
        /// The windows whose Esc is watched already.
        watched: Vec<String>,
    }
    static STATE: Mutex<State> = Mutex::new(State {
        until: None,
        watched: Vec::new(),
    });

    fn state() -> std::sync::MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn keep(window: &tauri::WebviewWindow, on: bool) {
        let new = {
            let mut s = state();
            s.until = on.then(|| Instant::now() + GOOD_FOR);
            let label = window.label().to_string();
            let new = on && !s.watched.contains(&label);
            if new {
                s.watched.push(label);
            }
            new
        };
        if new {
            watch(window);
        }
    }

    /// Asks this window's web view for its Esc, for as long as the window lives.
    fn watch(window: &tauri::WebviewWindow) {
        let to = window.clone();
        let asked = window.with_webview(move |wv| {
            let keeper = Mutex::new(EscKeeper::default());
            let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut vk = 0u32;
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                // SAFETY: plain reads into locals, on the web view's own thread.
                unsafe {
                    args.VirtualKey(&mut vk)?;
                    if vk != VK_ESCAPE {
                        return Ok(());
                    }
                    args.KeyEventKind(&mut kind)?;
                    args.PhysicalKeyStatus(&mut status)?;
                }
                // Alt+Esc is the system's.
                let system = kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                let down = system || kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                let repeat = down && status.WasKeyDown.as_bool();
                let keep = !system && state().until.is_some_and(|t| Instant::now() < t);
                let taken = keeper
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .key(down, repeat, keep);
                if taken {
                    // SAFETY: as above.
                    unsafe { args.SetHandled(true)? };
                    let _ = to.emit(
                        ESC_EVENT,
                        serde_json::json!({ "down": down, "repeat": repeat }),
                    );
                }
                Ok(())
            }));
            // SAFETY: the controller is live for this call; the web view keeps the handler.
            let added = unsafe {
                let mut token = Default::default();
                wv.controller()
                    .add_AcceleratorKeyPressed(&handler, &mut token)
            };
            if let Err(e) = added {
                eprintln!("[esc] could not watch Esc before the web view: {e}");
            }
        });
        if let Err(e) = asked {
            eprintln!("[esc] could not reach the web view: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_is_taken_whole_or_not_at_all() {
        let mut e = EscKeeper::default();
        // The press, its repeats and the key-up.
        assert!(e.key(true, false, true));
        assert!(e.key(true, true, true));
        // Holding it left full screen meanwhile: the rest of that press still is.
        assert!(e.key(true, true, false));
        assert!(e.key(false, false, false));
        // Nothing captured: the web view's, also when a capture starts during the press.
        assert!(!e.key(true, false, false));
        assert!(!e.key(true, true, true));
        assert!(!e.key(false, false, true));
        // A key-up that never came (the window lost the focus) does not take the next press.
        assert!(e.key(true, false, true));
        assert!(!e.key(true, false, false));
        assert!(!e.key(false, false, false));
    }
}
