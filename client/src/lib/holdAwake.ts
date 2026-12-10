/**
 * Keeps this device from going to sleep while there is a reason to: a job that runs, a Remote
 * Play stream, the owner's own switch (state/keepAwake.ts). By name, so one reason ending never
 * ends another's.
 *
 * The desktop app asks the system (src-tauri/src/keep_awake.rs), which works with the window
 * minimized too. A phone or a browser can only keep its screen on while the page shows
 * (lib/androidScreenWake.ts); with the Android app in the background its service does it.
 *
 * Best-effort: a job never fails because the system declined.
 */
import { invoke } from "@tauri-apps/api/core";
import { setScreenWakeReason } from "./androidScreenWake";
import { isMobile } from "./platform";
import { isTauriEnv } from "./tauriEnv";

/** The desktop app, which keeps the whole computer awake. */
export function holdsComputerAwake(): boolean {
  return isTauriEnv() && !isMobile();
}

const wanted = new Set<string>();
const told = new Set<string>();
// One at a time, in order: a release that landed before its hold would leave the hold on.
let chain: Promise<unknown> = Promise.resolve();

export function holdAwake(reason: string, on: boolean): void {
  if (wanted.has(reason) === on) return;
  if (on) wanted.add(reason);
  else wanted.delete(reason);
  if (!holdsComputerAwake()) {
    setScreenWakeReason(reason, on);
    return;
  }
  chain = chain.then(async () => {
    const now = wanted.has(reason);
    if (now === told.has(reason)) return;
    if (now) told.add(reason);
    else told.delete(reason);
    try {
      await invoke("keep_awake", { reason, on: now });
    } catch {
      // The job goes on all the same.
    }
  });
}
