import { useEffect } from "react";
import { create } from "zustand";
import { checkForUpdate, listQueue, listTransfers, type UpdateChannel, type UpdateCheck } from "../api/engine";
import { installUpdate, type InstallProgress } from "../lib/appUpdate";
import { androidUpdater, installApkUpdate } from "../lib/apkUpdate";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useActivity } from "./activity";

type Check = { state: "idle" | "checking" | "error" } | { state: "done"; result: UpdateCheck };
type Install = { state: "idle" | "none" | "failed" | "busy" | "android-permission" | "android-signature" } | InstallProgress;
const CHANNEL_KEY = "ps4upload.update.channel";
const AUTO_CHECK_KEY = "ps4upload.update.autoCheck";
const SKIPPED_KEY = "ps4upload.update.skipped";
// Download an update in the background and install it when the app quits. On unless turned off.
const ON_QUIT_KEY = "ps4upload.update.installOnQuit";
const CHECK_INTERVAL = 24 * 60 * 60 * 1000;
const CHECK_RETRY = 5 * 60 * 1000;
let request = 0;

interface AppUpdates {
  check: Check;
  install: Install;
  channel: UpdateChannel;
  autoCheck: boolean;
  checkedAt: number;
  /** A release the person chose to skip: no row, dot or bell entry for it (Settings › Updates
   *  still shows it). */
  skipped: string | null;
  skipVersion: () => void;
  /** Takes the skip back: the skipped release is offered again. */
  unskipVersion: () => void;
  setChannel: (channel: UpdateChannel) => void;
  setAutoCheck: (enabled: boolean) => void;
  checkNow: (refresh?: boolean) => Promise<void>;
  installNow: () => Promise<void>;
  /** Install a downloaded update when the app quits (desktop, Latest releases). */
  installOnQuit: boolean;
  setInstallOnQuit: (on: boolean) => void;
  /** The version downloaded and waiting for the app to quit, or null. */
  armed: string | null;
}

/** Whether to download `latest` now to install it on quit: a newer stable release, not skipped,
 *  on a computer, with the setting on and nothing armed for it yet. */
export function wantsArming(
  s: Pick<AppUpdates, "check" | "skipped" | "installOnQuit" | "armed" | "channel">,
  canInstall: boolean,
): string | null {
  if (!canInstall || !s.installOnQuit || s.channel !== "stable") return null;
  if (s.check.state !== "done" || s.check.result.prerelease) return null;
  const v = updateWaiting(s);
  return v && v !== s.armed ? v : null;
}

export function installingUpdate(install: Install): boolean {
  return install.state === "checking" || install.state === "downloading" ||
    install.state === "restarting" || install.state === "android-confirm";
}

export const useAppUpdates = create<AppUpdates>((set, get) => ({
  check: { state: "idle" },
  install: { state: "idle" },
  channel: safeGetItem(CHANNEL_KEY) === "prerelease" ? "prerelease" : "stable",
  autoCheck: safeGetItem(AUTO_CHECK_KEY) !== "0",
  checkedAt: 0,
  skipped: safeGetItem(SKIPPED_KEY) || null,
  installOnQuit: safeGetItem(ON_QUIT_KEY) !== "0",
  armed: null,
  setInstallOnQuit: (on) => {
    safeSetItem(ON_QUIT_KEY, on ? "1" : "0");
    set({ installOnQuit: on });
    if (on) void armIfWanted();
    else void disarm();
  },
  skipVersion: () => {
    const { check } = get();
    if (check.state !== "done" || !check.result.latest) return;
    safeSetItem(SKIPPED_KEY, check.result.latest);
    set({ skipped: check.result.latest });
    // Also one still downloading, which is not `armed` yet.
    void disarm();
  },
  unskipVersion: () => {
    if (!get().skipped) return;
    safeSetItem(SKIPPED_KEY, "");
    set({ skipped: null });
    void armIfWanted();
  },
  setChannel: (channel) => {
    if (channel === get().channel || installingUpdate(get().install)) return;
    safeSetItem(CHANNEL_KEY, channel);
    set({ channel, check: { state: "idle" }, install: { state: "idle" } });
    // Latest releases only: what waits must not go over a test version installed meanwhile.
    if (channel !== "stable") void disarm();
    void get().checkNow(true);
  },
  setAutoCheck: (enabled) => {
    safeSetItem(AUTO_CHECK_KEY, enabled ? "1" : "0");
    set({ autoCheck: enabled });
    if (enabled) void get().checkNow();
  },
  checkNow: async (refresh = false) => {
    const { autoCheck, channel, check, checkedAt, install } = get();
    if (check.state === "checking" || installingUpdate(install)) return;
    const ttl = check.state === "error" ? CHECK_RETRY : CHECK_INTERVAL;
    const age = Date.now() - checkedAt;
    if (!refresh && (!autoCheck || (check.state !== "idle" && age >= 0 && age < ttl))) return;
    const id = ++request;
    set({ check: { state: "checking" }, install: { state: "idle" } });
    try {
      const result = await checkForUpdate(refresh, { quiet: !refresh }, channel);
      if (id === request) {
        set({ check: { state: "done", result }, checkedAt: Date.now() });
        void armIfWanted();
      }
    } catch {
      if (id === request) set({ check: { state: "error" }, checkedAt: Date.now() });
    }
  },
  installNow: async () => {
    const { check, install } = get();
    if (check.state !== "done" || !check.result.newer || !check.result.latest || installingUpdate(install)) return;
    const idle = async () => {
      const [transfers, queue] = await Promise.all([listTransfers({ quiet: true }), listQueue(undefined, { quiet: true })]);
      return !transfers.some(({ state }) => state === "queued" || state === "running")
        && !queue.items.some(({ status }) => status === "queued" || status === "running")
        && !useActivity.getState().entries.some((entry) => entry.outcome === "running");
    };
    set({ install: { state: "checking" } });
    const report = (progress: InstallProgress) => set({ install: progress });
    try {
      if (!(await idle())) {
        set({ install: { state: "busy" } });
        return;
      }
      const bridge = androidUpdater();
      if (bridge) {
        const state = await installApkUpdate(bridge, check.result.latest, report, idle);
        set({ install: { state } });
        return;
      }
      const result = await installUpdate(report, undefined, {
        version: check.result.latest,
        prerelease: check.result.prerelease === true,
        idle,
      });
      if (result !== "installed") set({ install: { state: result } });
    } catch {
      set({ install: { state: "failed" } });
    }
  },
}));

/** The newer release the person has not skipped, or null: what the update button, the Settings
 *  row, the dot on Settings and the bell show. */
export function updateWaiting(s: Pick<AppUpdates, "check" | "skipped">): string | null {
  if (s.check.state !== "done" || !s.check.result.newer || !s.check.result.latest) return null;
  return s.check.result.latest === s.skipped ? null : s.check.result.latest;
}

export function useUpdateWaiting(): string | null {
  return useAppUpdates((s) => updateWaiting(s));
}

/** How soon after the start, and then how often, the app looks for a newer release by itself
 *  (when Settings lets it). */
const CHECK_DELAY_MS = 5000;
const CHECK_POLL_MS = 5 * 60 * 1000;

/** Mounted once by the shell: the checks the app makes by itself. A routine update is quiet: a
 *  row at the top of Settings, a dot on Settings and the bell; no banner over every screen. */
export function useUpdateChecks(): void {
  useEffect(() => {
    const check = () => {
      if (document.visibilityState !== "hidden") void useAppUpdates.getState().checkNow();
    };
    const start = setTimeout(check, CHECK_DELAY_MS);
    const poll = setInterval(check, CHECK_POLL_MS);
    document.addEventListener("visibilitychange", check);
    return () => {
      clearTimeout(start);
      clearInterval(poll);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);
}

/** Downloads a waiting update to install on quit (the desktop shell keeps it). Quiet on failure:
 *  the row's Install and restart still works. */
async function armIfWanted(): Promise<void> {
  const { canInstallUpdates } = await import("../lib/appUpdate");
  const version = wantsArming(useAppUpdates.getState(), canInstallUpdates());
  if (!version) return;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    const ok = await invoke<boolean>("update_arm_on_quit", { version });
    if (ok) useAppUpdates.setState({ armed: version });
  } catch {
    // Offline or not signed for this copy: nothing armed.
  }
}

async function disarm(): Promise<void> {
  useAppUpdates.setState({ armed: null });
  const { canInstallUpdates } = await import("../lib/appUpdate");
  if (!canInstallUpdates()) return;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("update_disarm_on_quit");
  } catch {
    // Nothing held.
  }
  // A download that ended just before this said so after the line above.
  useAppUpdates.setState({ armed: null });
}
