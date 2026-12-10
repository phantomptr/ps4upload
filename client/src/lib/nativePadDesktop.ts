// The Linux desktop app's controllers, for a WebKitGTK built without libmanette: its Gamepad API
// never sees a controller, so the app reads them from the kernel (src-tauri/src/pad_native.rs)
// and sends each change as a `pad-native` event, which goes into the same bridge the Android app
// uses (lib/nativePad.ts). There they are preferred: a WebKitGTK that sees a pad may misread it.

import { logAction } from "./appLog";
import { preferNativePads } from "./nativePad";
import { isLinuxDesktop } from "./platform";
import { isTauriEnv } from "./tauriEnv";

interface NativePadEvent {
  slot: number;
  id: string;
  connected: boolean;
  buttons: number[];
  axes: number[];
}

let started = false;

/** On Linux: listen for the app's controllers, then ask it to read them (it sends each one
 *  again, so a reloaded page has them at once). Elsewhere nothing: the Gamepad API is used. */
export async function startNativePads(): Promise<void> {
  if (started || !isTauriEnv() || !isLinuxDesktop()) return;
  started = true;
  preferNativePads();
  try {
    const [{ invoke }, { listen }] = await Promise.all([import("@tauri-apps/api/core"), import("@tauri-apps/api/event")]);
    // Which reader a controller goes through, for a bug report.
    const seen = new Set<number>();
    await listen<NativePadEvent>("pad-native", (e) => {
      const { slot, id, connected } = e.payload;
      if (!connected) seen.delete(slot);
      else if (!seen.has(slot)) {
        seen.add(slot);
        logAction(`controller read by the app: ${id}`);
      }
      window.__ps4uNativePad?.(e.payload);
    });
    await invoke("pad_native_start");
  } catch {
    // Best effort: the keyboard and the on-screen controller play the same without it.
  }
}
