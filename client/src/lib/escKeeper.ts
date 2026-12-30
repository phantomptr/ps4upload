// The Windows app: Esc is the game's while the picture fills the screen and holds the mouse. The web
// view ends the pointer lock on every Esc it sees, so the app takes the key before it
// (src-tauri esc_keeper.rs) and hands it here as an event, which goes to the picture like any key.
// The app is told again and again: when this page hangs, Esc is the web view's once more.

import { isTauriEnv } from "./tauriEnv";

const TELL_EVERY_MS = 200;

let to: Element | null = null;
let listening = false;

const onWindows = () => isTauriEnv() && /windows/i.test(navigator.userAgent);

function tell(on: boolean): void {
  void import("@tauri-apps/api/core").then(({ invoke }) => invoke("esc_keep", { on })).catch(() => {});
}

/** From now on a quick or held Esc goes to `picture`; returns the undo. */
export function keepEscFor(picture: Element): () => void {
  if (!onWindows()) return () => {};
  // Kept after the undo too: a key-up that went nowhere would leave Esc held there.
  to = picture;
  if (!listening) {
    listening = true;
    void import("@tauri-apps/api/event")
      .then(({ listen }) =>
        listen<{ down: boolean; repeat: boolean }>("esc-kept", ({ payload: { down, repeat } }) => {
          to?.dispatchEvent(
            new KeyboardEvent(down ? "keydown" : "keyup", { key: "Escape", code: "Escape", repeat, bubbles: true, cancelable: true }),
          );
        }),
      )
      .catch(() => void (listening = false));
  }
  tell(true);
  const timer = setInterval(() => tell(true), TELL_EVERY_MS);
  return () => {
    clearInterval(timer);
    tell(false);
  };
}
