/**
 * Installing an update from inside the app, on a computer. Tauri's updater plugin reads
 * the manifest of GitHub's Latest release or the selected preview tag. The same plugin verifies
 * the package with PS4Upload's key (plugins.updater.pubkey in tauri.conf.json) on both channels.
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
  | { state: "restarting" }
  | { state: "android-confirm" };

/** The outcome of `installUpdate`: "none" when latest.json offers no newer version (the newer
 *  release is a test version, or this copy has no file in it). */
export type InstallResult = "none" | "busy" | "installed";

type DownloadEvent =
  | { event: "Started"; data: { contentLength?: number } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

interface FoundUpdate {
  version: string;
  download(onEvent?: (e: DownloadEvent) => void): Promise<void>;
  install(): Promise<void>;
  close(): Promise<void>;
}

export interface UpdateDeps {
  check(preview?: string): Promise<FoundUpdate | null>;
  relaunch(): Promise<void>;
}

const tauriDeps: UpdateDeps = {
  check: async (preview) => {
    const { check, Update } = await import("@tauri-apps/plugin-updater");
    if (!preview) return check({ timeout: 30000 });
    const { invoke } = await import("@tauri-apps/api/core");
    const metadata = await invoke<ConstructorParameters<typeof Update>[0] | null>("check_preview", { version: preview });
    return metadata ? new Update(metadata) : null;
  },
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
      if (last !== 100 && total > 0) report({ state: "downloading", percent: 100 });
    }
  };
}

/** Checks latest.json, downloads and installs the update, then restarts the app. Throws when the
 *  check, the download, the signature or the install fails. On Windows the installer closes the
 *  app itself, so this may not return there. */
export async function installUpdate(
  report: (p: InstallProgress) => void,
  deps: UpdateDeps = tauriDeps,
  release?: { version: string; prerelease: boolean; idle: () => boolean | Promise<boolean> },
): Promise<InstallResult> {
  report({ state: "checking" });
  const update = await deps.check(release?.prerelease ? release.version : undefined);
  if (!update) return "none";
  try {
    if (release && update.version !== release.version) return "none";
    await update.download(progressTracker(report));
    if (release && !(await release.idle())) return "busy";
    await update.install();
  } finally {
    await update.close().catch(() => {});
  }
  report({ state: "restarting" });
  await deps.relaunch();
  return "installed";
}
