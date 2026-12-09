/**
 * Stop an accidental reload of the app window from taking running work off the screen.
 *
 * The desktop app's web view has a right-click menu (Back, Reload, Inspect) and the usual reload
 * keys (Ctrl/Cmd+R, F5). A reload restarts the app: the progress of an upload or install leaves
 * the window and reads as "it stopped everything". The right-click menu is turned off outside
 * text fields (they keep copy and paste), and the reload keys do nothing in a release build
 * (development keeps them). The top bar's Reload button is the way to reload; it asks first while
 * something runs. Desktop app only: a browser tab keeps its own controls.
 */
import { isDesktopApp } from "./desktop";

/** Whether a key press is a reload shortcut. */
export function isReloadKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey">): boolean {
  const k = e.key.toLowerCase();
  return k === "f5" || ((e.ctrlKey || e.metaKey) && k === "r");
}

export function installAccidentalReloadGuard(): void {
  if (typeof document === "undefined" || !isDesktopApp()) return;
  document.addEventListener(
    "contextmenu",
    (e) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.isContentEditable || t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
      e.preventDefault();
    },
    { capture: true },
  );
  if (import.meta.env?.DEV) return;
  document.addEventListener(
    "keydown",
    (e) => {
      // The press still reaches the page (a Remote Play stream gets its keys); only the reload goes.
      if (isReloadKey(e)) e.preventDefault();
    },
    { capture: true },
  );
}
