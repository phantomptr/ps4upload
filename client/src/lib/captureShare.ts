/** A PS4 screenshot or clip handed to the phone's share sheet from the Android app
 *  (lib/captureShare.test.ts). The app makes a place for the copy in its own cache
 *  (src-tauri share_sheet.rs), the capture is downloaded there like any other download, and Android
 *  asks which app gets it. The app removes the copy afterwards. */
import { safeFileName } from "./captures";
import { downloadToPath } from "./desktop";
import { isPhoneApp } from "./pickedFiles";
import { isAndroid } from "./platform";

/** Only the Android app: a browser on a plain http address has no share sheet, and the iPhone
 *  app's has not been built and tried yet. */
export function canShareCaptures(): boolean {
  return isPhoneApp() && isAndroid();
}

/** Resolves once the app is in front: Android opens no share sheet for an app behind another. */
function inFront(signal: AbortSignal): Promise<void> {
  if (document.visibilityState === "visible") return Promise.resolve();
  return new Promise((resolve, reject) => {
    const look = () => {
      if (!signal.aborted && document.visibilityState !== "visible") return;
      document.removeEventListener("visibilitychange", look);
      signal.removeEventListener("abort", look);
      if (signal.aborted) reject(signal.reason);
      else resolve();
    };
    document.addEventListener("visibilitychange", look);
    signal.addEventListener("abort", look);
  });
}

/** Copies the capture at `url` into the app and opens the share sheet for it. Throws when that did
 *  not work or `signal` stopped it; no copy is left then. */
export async function shareCapture(
  url: string,
  name: string,
  onProgress: (done: number) => void,
  signal: AbortSignal,
): Promise<void> {
  const { invoke } = await import("@tauri-apps/api/core");
  const path = await invoke<string>("share_sheet_new", { name: safeFileName(name) });
  try {
    if (signal.aborted) throw signal.reason;
    await downloadToPath(url, path, onProgress, signal);
    await inFront(signal);
    if (signal.aborted) throw signal.reason;
    await invoke("share_sheet_open", { path });
  } catch (e) {
    void invoke("share_sheet_discard", { path }).catch(() => undefined);
    throw e;
  }
}
