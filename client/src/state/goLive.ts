import { create } from "zustand";
import { goLiveStatus } from "../api/goLive";
import type { StreamStatus } from "../lib/goLive";

/** Go live's state, for the stream's bar and what says a broadcast stopped wherever the app is
 *  (the Go live panel reads its own, screens/GoLive.tsx). */
interface GoLiveState {
  status: StreamStatus | null;
  refresh: () => Promise<void>;
}

export const useGoLiveStore = create<GoLiveState>((set) => ({
  status: null,
  async refresh() {
    try {
      set({ status: await goLiveStatus() });
    } catch {
      // Not now: what was known stays.
    }
  },
}));
