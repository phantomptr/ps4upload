/**
 * Settings › Uploads › Behavior, and Files & saves › System files.
 *
 * Kept on this device (and shared with the other devices through lib/sharedPrefs):
 * - `alwaysOverwrite`: an upload replaces what has the same name in the PS4 folder without
 *   asking (state/uploadTo). Off: asked each time (Replace, Another folder, Skip).
 * - `showTransferFiles`: an upload's files are listed under its progress bar (Transfers).
 * - `systemFileRead`: downloads may read the PS4's system files too (api/engine downloadUrl).
 *
 * Kept by the engine, for every app that uses it (`/api/transfers/settings`):
 * - `autoResume`: an upload whose PS4 stopped answering goes on by itself once it is back.
 * - `verifyWrites`: the PS4 reads large files back from its drive to check them.
 * - `queueAutoStart`: what is added starts in its turn; off, it is added paused until Start queue.
 *   The app's adds pass it on (api/engine setHoldNewWork).
 */
import { useEffect } from "react";
import { create } from "zustand";
import {
  getTransferSettings,
  setDownloadSystemFiles,
  setHoldNewWork,
  setTransferOptions,
  type TransferOptions,
} from "../api/engine";
import { registerSettingReload } from "../lib/liveSettings";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

export const KEY_ALWAYS_OVERWRITE = "ps4upload.always_overwrite";
export const KEY_SHOW_FILES = "ps4upload.show_transfer_files";
export const KEY_SYSTEM_FILE_READ = "ps4upload.system_file_read";

/** Stored as "true" only when turned on. */
const onIfSet = (key: string) => safeGetItem(key) === "true";
/** Stored as "false" only when turned off. */
const offIfSet = (key: string) => safeGetItem(key) !== "false";

export function readSystemFileRead(): boolean {
  return onIfSet(KEY_SYSTEM_FILE_READ);
}

interface UploadSettingsState {
  alwaysOverwrite: boolean;
  showTransferFiles: boolean;
  systemFileRead: boolean;
  /** The engine's; null until it answered. */
  engine: TransferOptions | null;
  /** The engine's upload speed limit, MB/s (null: none), as last read. */
  capMbps: number | null;
  /** The last change the engine refused. */
  engineError: unknown;
  setAlwaysOverwrite: (on: boolean) => void;
  setShowTransferFiles: (on: boolean) => void;
  setSystemFileRead: (on: boolean) => void;
  /** Reads the engine's (quietly: no engine, nothing to set). */
  load: () => Promise<void>;
  setEngine: (patch: Partial<TransferOptions>) => Promise<void>;
}

function local() {
  return {
    alwaysOverwrite: onIfSet(KEY_ALWAYS_OVERWRITE),
    showTransferFiles: offIfSet(KEY_SHOW_FILES),
    systemFileRead: onIfSet(KEY_SYSTEM_FILE_READ),
  };
}

export const useUploadSettings = create<UploadSettingsState>((set, get) => ({
  ...local(),
  engine: null,
  capMbps: null,
  engineError: null,
  setAlwaysOverwrite: (on) => {
    safeSetItem(KEY_ALWAYS_OVERWRITE, on ? "true" : "false");
    set({ alwaysOverwrite: on });
  },
  setShowTransferFiles: (on) => {
    safeSetItem(KEY_SHOW_FILES, on ? "true" : "false");
    set({ showTransferFiles: on });
  },
  setSystemFileRead: (on) => {
    safeSetItem(KEY_SYSTEM_FILE_READ, on ? "true" : "false");
    setDownloadSystemFiles(on);
    set({ systemFileRead: on });
  },
  load: async () => {
    try {
      const s = await getTransferSettings({ quiet: true });
      const engine = { autoResume: s.autoResume, verifyWrites: s.verifyWrites, startOnAdd: s.startOnAdd };
      setHoldNewWork(!engine.startOnAdd);
      set({ engine, capMbps: s.bandwidthCapMbps });
    } catch {
      // No engine: the switches stay greyed out.
    }
  },
  setEngine: async (patch) => {
    const before = get().engine;
    if (before) set({ engine: { ...before, ...patch }, engineError: null });
    try {
      const s = await setTransferOptions(patch);
      const engine = { autoResume: s.autoResume, verifyWrites: s.verifyWrites, startOnAdd: s.startOnAdd };
      setHoldNewWork(!engine.startOnAdd);
      set({ engine, capMbps: s.bandwidthCapMbps });
    } catch (e) {
      set({ engine: before, engineError: e });
    }
  },
}));

setDownloadSystemFiles(useUploadSettings.getState().systemFileRead);

// A change synced from another device shows at once (lib/liveSettings).
registerSettingReload([KEY_ALWAYS_OVERWRITE, KEY_SHOW_FILES, KEY_SYSTEM_FILE_READ], () => {
  const now = local();
  setDownloadSystemFiles(now.systemFileRead);
  useUploadSettings.setState(now);
});

/** Reads the engine's switches once the app starts (AppShell), so the app's adds follow them. */
export function useUploadSettingsLoad(): void {
  useEffect(() => {
    void useUploadSettings.getState().load();
  }, []);
}
