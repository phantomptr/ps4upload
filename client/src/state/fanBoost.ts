/**
 * Fan boost (Game panel › Console): for half an hour, or until the stream ends, the PS4's fan
 * works to keep it as cool as its setting allows; then the setting from before is put back.
 *
 * The setting itself is the engine's (`/api/ps4/fan`), which saves what it is told. So what it was
 * is kept here, in this browser or app, before it is changed: a page closed in the middle puts it
 * back the next time it opens.
 */
import { create } from "zustand";

import { getFanThreshold, resetFanThreshold, setFanThreshold } from "../api/engine";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { useRemotePlayStore } from "./remotePlay";

export const FAN_BOOST_MS = 30 * 60_000;
const KEY = "ps4upload.fan_boost.v1";
/** A PS4 that does not answer is asked again this often. */
const RETRY_MS = 60_000;

export interface FanBoost {
  host: string;
  /** What the fan works to meanwhile. */
  c: number;
  /** The setting to put back (null: the PS4's own). */
  saved: number | null;
  /** When it ends by itself (ms). */
  until: number;
}

interface FanBoostState {
  boost: FanBoost | null;
  start: (host: string) => Promise<void>;
  stop: () => Promise<void>;
}

/** The boost a page closed in the middle left on, or null. */
export function readFanBoost(raw: string | null): FanBoost | null {
  try {
    const o = JSON.parse(raw ?? "null") as Partial<FanBoost> | null;
    const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
    if (!o || typeof o.host !== "string" || !o.host || !finite(o.c) || !finite(o.until)) return null;
    return { host: o.host, c: o.c, saved: finite(o.saved) ? o.saved : null, until: o.until };
  } catch {
    return null;
  }
}

let timer: ReturnType<typeof setTimeout> | undefined;
let retry: ReturnType<typeof setTimeout> | undefined;

/** Whether `b` is the one still to be put back (another start has not taken its place). */
const still = (b: FanBoost) => readFanBoost(safeGetItem(KEY))?.until === b.until;

/** Put the setting from before back, unless someone chose another one meanwhile. */
async function putBack(b: FanBoost): Promise<void> {
  clearTimeout(retry);
  try {
    const now = await getFanThreshold(b.host, { quiet: true });
    if (!still(b)) return;
    if (now.saved === b.c) {
      if (b.saved === null) await resetFanThreshold(b.host, { quiet: true });
      else await setFanThreshold(b.host, b.saved, { quiet: true });
    }
    if (still(b)) safeRemoveItem(KEY);
  } catch {
    // Off, or away: again in a while, and when the app opens next.
    if (still(b)) retry = setTimeout(() => void putBack(b), RETRY_MS);
  }
}

function streaming(host: string): boolean {
  const s = useRemotePlayStore.getState();
  return !!s.stream && s.target?.host === host;
}

export const useFanBoost = create<FanBoostState>((set, get) => ({
  boost: null,

  async start(host) {
    if (get().boost) return;
    const now = await getFanThreshold(host);
    // One that a page left on is still to be put back: its own "before" is the one that counts.
    const left = readFanBoost(safeGetItem(KEY));
    const saved = left?.host === host && now.saved === left.c ? left.saved : now.saved;
    const b: FanBoost = { host, c: now.min, saved, until: Date.now() + FAN_BOOST_MS };
    clearTimeout(retry);
    safeSetItem(KEY, JSON.stringify(b));
    try {
      await setFanThreshold(host, b.c);
    } catch (e) {
      safeRemoveItem(KEY);
      throw e;
    }
    set({ boost: b });
    clearTimeout(timer);
    timer = setTimeout(() => void get().stop(), FAN_BOOST_MS);
    // The stream ended while the PS4 was answering.
    if (!streaming(host)) await get().stop();
  },

  async stop() {
    const b = get().boost;
    if (!b) return;
    clearTimeout(timer);
    set({ boost: null });
    await putBack(b);
  },
}));

// The stream ended, or another PS4's began: so does the boost.
useRemotePlayStore.subscribe(() => {
  const b = useFanBoost.getState().boost;
  if (b && !streaming(b.host)) void useFanBoost.getState().stop();
});

/** At start-up: a boost that a closed page left on is put back. */
export function endLeftoverFanBoost(): void {
  const b = readFanBoost(safeGetItem(KEY));
  if (b && !useFanBoost.getState().boost) void putBack(b);
}
