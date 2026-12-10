// lib/updateNotice wired to the stores: the update (desktop and phone app) or the engine's update
// (web UI), the selected PS4's helper, and what the person dismissed.

import { create } from "zustand";

import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { isMobile } from "../lib/platform";
import { isDesktopApp } from "../lib/desktop";
import { updateNotice, type UpdateNotice } from "../lib/updateNotice";
import { useWebUpdateStore, webUpdateWaiting } from "./webUpdate";
import { apkUpdaterAvailable, useApkUpdateStore } from "./apkUpdate";
import { useConsoleRuntime } from "./consoleStatus";
import { useSelectedAddr } from "./selectedConsole";
import { failedInstall, useUpdateStore, type UpdatePhase } from "./update";

const DISMISSED_KEY = "ps4upload.updateBanner.dismissed";
/** Enough to cover a few releases; the oldest go first. */
const KEEP_DISMISSED = 12;

function loadDismissed(): string[] {
  let list: string[] = [];
  try {
    const v = JSON.parse(safeGetItem(DISMISSED_KEY) ?? "[]") as unknown;
    if (Array.isArray(v)) list = v.filter((x): x is string => typeof x === "string");
  } catch {
    // A damaged value: start over.
  }
  return list;
}

export const useBannerDismissStore = create<{ dismissed: string[]; dismiss: (id: string) => void }>((set, get) => ({
  dismissed: loadDismissed(),
  dismiss(id) {
    const next = [...get().dismissed.filter((x) => x !== id), id].slice(-KEEP_DISMISSED);
    safeSetItem(DISMISSED_KEY, JSON.stringify(next));
    set({ dismissed: next });
  },
}));

/** An update waiting to be installed (found, downloading, downloaded, or its download failed). */
export function updateWaitingVersion(phase: UpdatePhase): string | null {
  return phase.kind === "available" ||
    phase.kind === "downloading" ||
    phase.kind === "downloaded" ||
    phase.kind === "download-failed"
    ? phase.result.latest_version
    : null;
}

/** The desktop/phone update not skipped, and whether its install failed. */
function useAppUpdate(): { waiting: string | null; failed: boolean } {
  const waiting = useUpdateStore((s) => {
    const v = updateWaitingVersion(s.phase);
    return v && v !== s.skippedVersion ? v : null;
  });
  const lastFailed = useUpdateStore((s) => failedInstall(s, updateWaitingVersion(s.phase)) != null);
  // Android refused the APK after its dialog (Play Protect, a conflict, no space).
  const apkFailed = useApkUpdateStore((s) => s.step.kind === "failed");
  const apk = isMobile() && apkUpdaterAvailable();
  return { waiting, failed: !!waiting && (lastFailed || (apk && apkFailed)) };
}

/** Everything the update surfaces show (lib/updateNotice). */
export function useUpdateNotice(): UpdateNotice {
  const tauri = isDesktopApp();
  const app = useAppUpdate();
  const webWaiting = useWebUpdateStore(webUpdateWaiting);
  // The selected PS4's helper, while it answers.
  const runtime = useConsoleRuntime(useSelectedAddr());
  const helperVersion = (runtime.light === "up" && runtime.status?.helperVersion) || null;
  const dismissed = useBannerDismissStore((s) => s.dismissed);
  return updateNotice({
    appVersion: __APP_VERSION__,
    helperVersion,
    waitingVersion: tauri ? app.waiting : webWaiting,
    installFailed: tauri ? app.failed : false,
    dismissed,
  });
}

/** The dot on Settings (sidebar row, More tab and its Settings row). */
export function useSettingsDot(): boolean {
  return useUpdateNotice().dot;
}
