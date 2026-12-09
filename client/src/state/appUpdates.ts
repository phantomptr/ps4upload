import { create } from "zustand";
import { checkForUpdate, type UpdateChannel, type UpdateCheck } from "../api/engine";
import { installUpdate, type InstallProgress } from "../lib/appUpdate";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useActivity } from "./activity";

type Check = { state: "idle" | "checking" | "error" } | { state: "done"; result: UpdateCheck };
type Install = { state: "idle" | "none" | "failed" | "busy" } | InstallProgress;
const CHANNEL_KEY = "ps4upload.update.channel";
let request = 0;

interface AppUpdates {
  check: Check;
  install: Install;
  channel: UpdateChannel;
  setChannel: (channel: UpdateChannel) => void;
  checkNow: (refresh?: boolean) => Promise<void>;
  installNow: () => Promise<void>;
}

export function installingUpdate(install: Install): boolean {
  return install.state === "checking" || install.state === "downloading" || install.state === "restarting";
}

export const useAppUpdates = create<AppUpdates>((set, get) => ({
  check: { state: "idle" },
  install: { state: "idle" },
  channel: safeGetItem(CHANNEL_KEY) === "prerelease" ? "prerelease" : "stable",
  setChannel: (channel) => {
    if (channel === get().channel || installingUpdate(get().install)) return;
    safeSetItem(CHANNEL_KEY, channel);
    set({ channel, check: { state: "idle" }, install: { state: "idle" } });
    void get().checkNow();
  },
  checkNow: async (refresh = false) => {
    const { channel, check, install } = get();
    if (check.state === "checking" || installingUpdate(install)) return;
    if (!refresh && check.state === "done") return;
    const id = ++request;
    set({ check: { state: "checking" }, install: { state: "idle" } });
    try {
      const result = await checkForUpdate(refresh, { quiet: !refresh }, channel);
      if (id === request) set({ check: { state: "done", result } });
    } catch {
      if (id === request) set({ check: { state: "error" } });
    }
  },
  installNow: async () => {
    const { check, install } = get();
    if (check.state !== "done" || !check.result.newer || !check.result.latest || installingUpdate(install)) return;
    const idle = () => !useActivity.getState().entries.some((entry) => entry.outcome === "running");
    if (!idle()) {
      set({ install: { state: "busy" } });
      return;
    }
    set({ install: { state: "checking" } });
    try {
      const result = await installUpdate((progress) => set({ install: progress }), undefined, {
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
