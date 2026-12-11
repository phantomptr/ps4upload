// The engine the Play Together and Rooms code talks to: the one the rest of the app uses
// (api/engine.ts ENGINE_URL; the page's own engine when the engine serves the page).
import { ENGINE_URL } from "../api/engine";

export function getEngineUrl(): string {
  return ENGINE_URL;
}

/** Whether `url` is this device's own. */
export function isLoopbackUrl(url: string): boolean {
  try {
    const h = new URL(url).hostname;
    return h === "localhost" || h === "[::1]" || /^127\./.test(h);
  } catch {
    return false;
  }
}

/** Whether the engine runs on this device (the desktop app's own, or a page it serves here). */
export function engineIsOnThisDevice(): boolean {
  try {
    const h = new URL(getEngineUrl()).hostname;
    return h === "127.0.0.1" || h === "localhost" || h === "[::1]" || (typeof location !== "undefined" && h === location.hostname);
  } catch {
    return true;
  }
}
