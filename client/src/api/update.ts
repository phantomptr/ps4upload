/**
 * The app's own updates (src-tauri/src/commands/updates.rs and its neighbours):
 *
 *   updateCheck()    reads the release's latest.json: is there a newer version, its notes, the file
 *                    for this system
 *   updateDownload() saves that file in the app's updates folder (one that is installed by hand: in
 *                    Downloads, which then opens) and checks it
 *   updateInstall()  installs it and starts the new version
 */
import { updateSource } from "../lib/updateSource";

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export type UpdateChannel = "stable" | "prerelease";

export interface UpdateCheck {
  available: boolean;
  current_version: string;
  latest_version: string;
  notes: string;
  pub_date: string;
  /** Empty when the release has no file for this system. */
  download_url: string;
  download_filename: string;
  /** Lowercase hex SHA-256 the release publishes for the file. */
  sha256?: string;
  /** The place that answered: "github" or a mirror's id (`updateMirrors`). Absent in a result
   *  cached by an older build. */
  source?: string;
}

export interface UpdateDownload {
  path: string;
  bytes: number;
  /** A packaged Linux install: the command that installs the download. */
  install_command?: string;
  /** This copy can install the download and restart into it. */
  can_install?: boolean;
  /** That install asks for the user's password: never done on quit or by itself. */
  needs_password?: boolean;
  verified?: boolean;
}

export const UPDATE_DOWNLOAD_PROGRESS_EVENT = "update-download-progress";

/** How far an update download is, in bytes (`total` 0 until the server says). */
export interface UpdateDownloadProgress {
  /** Where the bytes come from now, as in `UpdateCheck.source`. */
  source?: string;
  received: number;
  total: number;
}

/** What the last install came to, judged on this launch. */
export interface LastInstall {
  version: string;
  /** That version (or a newer one) is running: it worked. */
  installed: boolean;
  /** Why it failed; empty when not known. */
  message: string;
  /** Not reported before: say so once. */
  new: boolean;
  /** The installer is still working: nothing is judged yet. */
  pending?: boolean;
}

export const updateCheck = (channel: UpdateChannel) => call<UpdateCheck>("update_check", { channel, source: updateSource() });

/** The mirrors this app can update from besides GitHub ("Update from" in Settings). */
export const updateMirrors = () => call<string[]>("update_mirrors");

export const updateDownload = (url: string, filename: string, sha256?: string) =>
  call<UpdateDownload>("update_download", { url, filename, sha256: sha256 || null, source: updateSource() });

/** Stops the running download, which then rejects with `update_cancelled`. */
export const updateDownloadCancel = () => call<boolean>("update_download_cancel");

/** Android: the APK into the app's cache, checked (progress on `update-apk-progress`). */
export const updateDownloadApk = (url: string, filename: string, sha256?: string) =>
  call<{ path: string; bytes: number; verified: boolean }>("update_download_apk", {
    url,
    filename,
    sha256: sha256 || null,
    source: updateSource(),
  });

/** Installs a downloaded update and restarts into it; a rejection means nothing changed. */
export const updateInstall = (path: string, version?: string) =>
  call<void>("update_install", { path, version: version ?? null });

/** Arms (a path) or disarms (null) installing when the app quits. Resolves whether it is armed. */
export const updateInstallOnQuit = (path: string | null, version?: string | null) =>
  call<boolean>("update_install_on_quit", { path, version: version ?? null });

/** Quits so the app can be replaced by hand. */
export const updateQuitForManualInstall = () => call<void>("update_quit_for_manual_install");

export const updateLastInstall = () => call<LastInstall | null>("update_last_install");

/** Waits for an install still working. "relaunch": the app quits and starts as the new version;
 *  "report": it ended and this copy is unchanged; "keep-running": still working, carry on. */
export const updateWaitForInstall = () => call<"relaunch" | "report" | "keep-running">("update_wait_for_install");

export const updateForgetFailure = () => call<void>("update_forget_failure");
export const updateOldDownloads = () => call<{ count: number; bytes: number }>("update_old_downloads");
export const updateRemoveOldDownloads = () => call<number>("update_remove_old_downloads");

/** Whether this copy installs the release file by itself, without a password. */
export const updateCanSelfInstall = (filename: string) => call<boolean>("update_can_self_install", { filename });

/** Opens the updater's log; false when there is none yet. */
export const updateOpenLog = () => call<boolean>("update_open_log");
