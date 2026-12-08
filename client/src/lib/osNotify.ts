/**
 * System notifications (the computer's notification center, a phone's notification shade) through
 * the notification plugin. Only while the app is in the background: in front, the in-app message
 * already says it. Every call is best-effort: outside the app (a browser, tests) or without
 * permission it does nothing, and a failure never reaches the job.
 */
import { isDesktopApp } from "./desktop";

// Whether the person is looking at the app. A computer reports focus and blur, so a visible window
// in the back counts as background there. A phone's web view often never sends them (and
// document.hasFocus() can read false in front), so focus only counts once one was seen; until
// then visibility alone decides.
let focusSeen = false;
let focused = typeof document !== "undefined" && typeof document.hasFocus === "function" ? document.hasFocus() : true;
let visible = typeof document !== "undefined" ? document.visibilityState !== "hidden" : true;

if (typeof window !== "undefined") {
  window.addEventListener("focus", () => {
    focused = true;
    focusSeen = true;
  });
  window.addEventListener("blur", () => {
    focused = false;
    focusSeen = true;
  });
}
if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    visible = document.visibilityState !== "hidden";
  });
}

/** The app is shown and (where the system says so) has the focus. */
export function appIsForeground(): boolean {
  return foreground(visible, focusSeen, focused);
}

/** The rule, on its own for the tests: visible, and focused when focus is reported at all. */
export function foreground(isVisible: boolean, focusReported: boolean, isFocused: boolean): boolean {
  return isVisible && (focusReported ? isFocused : true);
}

let permission: "unknown" | "granted" | "denied" = "unknown";

/** Asks for permission once, so the system's question comes at start and not mid-upload. */
export async function ensureOsNotifyPermission(): Promise<boolean> {
  if (!isDesktopApp()) return false;
  try {
    const { isPermissionGranted, requestPermission } = await import("@tauri-apps/plugin-notification");
    if (await isPermissionGranted()) {
      permission = "granted";
      return true;
    }
    permission = (await requestPermission()) === "granted" ? "granted" : "denied";
  } catch {
    permission = "denied";
  }
  return permission === "granted";
}

/** Shows one system notification. */
export async function sendOsNotification(title: string, body?: string): Promise<void> {
  if (!isDesktopApp()) return;
  try {
    if (permission !== "granted" && !(await ensureOsNotifyPermission())) return;
    const { sendNotification } = await import("@tauri-apps/plugin-notification");
    sendNotification(body ? { title, body } : { title });
  } catch {
    // Best-effort: a notification never breaks a job.
  }
}
