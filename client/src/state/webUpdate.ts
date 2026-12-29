/**
 * The web UI's update (a browser using an engine in Docker or on another computer): the page can't
 * install anything, so the engine says whether a newer release is out (`GET /api/update/check`).
 * Read once per page load; shared by the Settings row, the Settings dot and the bell.
 */
import { create } from "zustand";
import { checkForUpdate, type EngineUpdate } from "../api/engine";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { pushNotification } from "./notifications";

const DISMISSED_KEY = "ps4upload.webUpdate.dismissed";
const NOTIFIED_KEY = "ps4upload.webUpdate.notified";

interface WebUpdateState {
  update: EngineUpdate | null;
  state: "idle" | "checking" | "done" | "error";
  dismissed: string | null;
  /** Once per page; `again` asks now. */
  load: (again?: boolean) => Promise<void>;
  dismiss: (version: string) => void;
}

export const useWebUpdateStore = create<WebUpdateState>((set, get) => ({
  update: null,
  state: "idle",
  dismissed: safeGetItem(DISMISSED_KEY),
  async load(again = false) {
    if (get().state === "checking" || (get().update && !again)) return;
    set({ state: "checking" });
    try {
      const u = await checkForUpdate(again, { quiet: !again });
      set({ update: u, state: "done" });
      if (u.newer && u.latest && safeGetItem(NOTIFIED_KEY) !== u.latest) {
        safeSetItem(NOTIFIED_KEY, u.latest);
        pushNotification("info", { titleKey: "update_available_button", vars: { version: u.latest }, link: "/settings#updates" });
      }
    } catch {
      set({ state: "error" });
    }
  },
  dismiss(version) {
    safeSetItem(DISMISSED_KEY, version);
    set({ dismissed: version });
  },
}));

/** The update the web UI shows now, or null. */
export function webUpdateWaiting(s: Pick<WebUpdateState, "update" | "dismissed">): string | null {
  const u = s.update;
  return u?.newer && u.latest && u.latest !== s.dismissed ? u.latest : null;
}
