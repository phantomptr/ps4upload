/**
 * Installing an update from inside the app, on a computer. Tauri's updater plugin reads
 * https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json (only a release
 * marked as the latest is there, never a test version still being tried) and installs only a file
 * signed with PS4Upload's key (plugins.updater.pubkey in tauri.conf.json). The engine's check
 * (What's new) says whether a newer version exists; this is what installs it.
 *
 * Phones and the browser page have no updater: `canInstallUpdates()` is false there and the page
 * links to the release instead.
 */
import { isDesktopApp } from "./desktop";
import { isPhoneApp } from "./pickedFiles";

/** Where an install is. `percent` is null while the size is not known. */
export type InstallProgress =
  | { state: "checking" }
  | { state: "downloading"; percent: number | null }
  | { state: "restarting" };

/** The outcome of `installUpdate`: "none" when latest.json offers no newer version (the newer
 *  release is a test version, or this copy has no file in it). */
export type InstallResult = "none" | "installed";

type DownloadEvent =
  | { event: "Started"; data: { contentLength?: number } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

interface FoundUpdate {
  version: string;
  downloadAndInstall(onEvent?: (e: DownloadEvent) => void): Promise<void>;
}

export interface UpdateDeps {
  check(): Promise<FoundUpdate | null>;
  relaunch(): Promise<void>;
}

const tauriDeps: UpdateDeps = {
  check: async () => (await import("@tauri-apps/plugin-updater")).check({ timeout: 30000 }),
  relaunch: async () => (await import("@tauri-apps/api/core")).invoke("app_relaunch"),
};

/** True in the app on a computer: the only place the updater plugin runs. */
export function canInstallUpdates(): boolean {
  return isDesktopApp() && !isPhoneApp();
}

/** Turns the plugin's download events into a percentage (null while the size is unknown). */
export function progressTracker(report: (p: InstallProgress) => void): (e: DownloadEvent) => void {
  let total = 0;
  let done = 0;
  let last = -1;
  return (e) => {
    if (e.event === "Started") {
      total = e.data.contentLength ?? 0;
      done = 0;
      last = total > 0 ? 0 : -1;
      report({ state: "downloading", percent: total > 0 ? 0 : null });
    } else if (e.event === "Progress") {
      done += e.data.chunkLength;
      if (total <= 0) return;
      const percent = Math.min(100, Math.floor((done * 100) / total));
      if (percent !== last) {
        last = percent;
        report({ state: "downloading", percent });
      }
    } else {
      report({ state: "downloading", percent: 100 });
    }
  };
}

/** Checks latest.json, downloads and installs the update, then restarts the app. Throws when the
 *  check, the download, the signature or the install fails. On Windows the installer closes the
 *  app itself, so this may not return there. */
export async function installUpdate(
  report: (p: InstallProgress) => void,
  deps: UpdateDeps = tauriDeps,
): Promise<InstallResult> {
  report({ state: "checking" });
  const update = await deps.check();
  if (!update) return "none";
  await update.downloadAndInstall(progressTracker(report));
  report({ state: "restarting" });
  await deps.relaunch();
  return "installed";
}
