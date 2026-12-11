/**
 * The self-hosted web UI's settings live in the engine too, so every browser that opens the page
 * has the same set-up (screens pinned on one computer were missing on another): the sidebar, the
 * folder Files opens in, the folders Library looks in, and the payload list with each PS4's loader
 * port. Each browser keeps its own copy as before, and its own look: theme, sizes, language, which
 * PS4 is picked. The list of saved PS4s is not here.
 *
 * Each setting carries the time it was last changed; between two, the newer change wins.
 */
import { EngineError, request } from "../api/engine";
import { cleanHidden, cleanPinned } from "../layout/navItems";
import { isDesktopApp } from "../lib/desktop";
import { parseStored, PAYLOADS_STORAGE_KEY, usePayloadsStore } from "../lib/payloads";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { SAVED_FOLDERS_KEY } from "../lib/savedFolders";
import { cleanNavList, cleanStartFolder, useSettings } from "./settings";

const META_KEY = "ps4upload.shared_prefs.v1";
/** How often an open page looks for changes, here and elsewhere. */
const LOOK_MS = 10_000;
/** Told after settings came from another browser: what reads localStorage reads it again. */
export const SHARED_EVENT = "ps4upload:shared-prefs";

export interface Entry {
  v: string | null;
  /** When it was changed (ms); 0: before it was ever shared. */
  at: number;
}
export type Entries = Record<string, Entry>;
export interface Doc {
  rev: number;
  keys: Entries;
}

/** One shared setting: its value here (null: as it comes), and how to take another's. */
interface Item {
  get: () => string | null;
  set: (v: string | null) => void;
}
export type Items = Record<string, Item>;

const list = (v: string | null): string[] => {
  try {
    return cleanNavList(JSON.parse(v ?? "[]"));
  } catch {
    return [];
  }
};
const orNull = (l: string[]) => (l.length ? JSON.stringify(l) : null);
const stored = (key: string): Item => ({
  get: () => safeGetItem(key),
  set: (v) => (v === null ? safeRemoveItem(key) : safeSetItem(key, v)),
});

const ITEMS: Items = {
  "nav.hidden": {
    get: () => orNull(useSettings.getState().hiddenNav),
    set: (v) => useSettings.getState().set({ hiddenNav: cleanHidden(list(v)) }),
  },
  "nav.pinned": {
    get: () => orNull(useSettings.getState().pinnedNav),
    set: (v) => useSettings.getState().set({ pinnedNav: cleanPinned(list(v)) }),
  },
  "nav.closed": stored("ps4upload.sidebar.closed.v1"),
  "files.start": {
    get: () => useSettings.getState().startFolder || null,
    set: (v) => useSettings.getState().set({ startFolder: cleanStartFolder(v ?? "") }),
  },
  "files.folders": stored(SAVED_FOLDERS_KEY),
  "library.folders": stored("ps4upload.library.folders"),
  "payloads.playlist": stored("ps4upload.payloads.playlist.v1"),
  payloads: {
    get: () => safeGetItem(PAYLOADS_STORAGE_KEY),
    set: (v) => {
      const p = parseStored(v);
      safeSetItem(PAYLOADS_STORAGE_KEY, JSON.stringify(p));
      usePayloadsStore.setState(p);
    },
  },
};

/** The engine's answer, checked: a misread one must never change a setting. */
export function asDoc(raw: unknown): Doc {
  const d = raw as { rev?: unknown; keys?: unknown } | null;
  if (!d || !Number.isInteger(d.rev) || !d.keys || typeof d.keys !== "object") throw new Error("this engine shares no settings");
  const keys: Entries = {};
  for (const [k, e] of Object.entries(d.keys as Record<string, Partial<Entry> | null>)) {
    if (!e || typeof e.at !== "number" || !Number.isFinite(e.at)) continue;
    if (e.v === null || typeof e.v === "string") keys[k] = { v: e.v, at: e.at };
  }
  return { rev: d.rev as number, keys };
}

/** The engine's side (tests bring their own). */
export interface PrefsApi {
  get: () => Promise<Doc>;
  /** False when another browser saved since. */
  put: (baseRev: number, keys: Entries) => Promise<boolean>;
}
const engineApi: PrefsApi = {
  get: async () => asDoc(await request("/api/shared/prefs", { quiet: true })),
  put: async (base_rev, keys) => {
    try {
      await request("/api/shared/prefs", { method: "PUT", json: { base_rev, keys }, quiet: true });
      return true;
    } catch (e) {
      if (e instanceof EngineError && e.status === 409) return false;
      throw e;
    }
  },
};

function loadMeta(): Entries {
  try {
    return asDoc({ rev: 0, keys: JSON.parse(safeGetItem(META_KEY) ?? "{}") }).keys;
  } catch {
    return {};
  }
}

/** What this browser has, with what it changed since the last look stamped now. The stamp is later
 *  than any seen, so a clock that runs ahead elsewhere does not win over a later change here. */
function look(items: Items, now: number): Entries {
  const meta = loadMeta();
  const stamp = Math.max(now, 1 + Math.max(0, ...Object.values(meta).map((e) => e.at)));
  const out: Entries = {};
  for (const [k, item] of Object.entries(items)) {
    const v = item.get();
    const was = meta[k];
    out[k] = !was ? { v, at: 0 } : was.v === v ? was : { v, at: stamp };
  }
  safeSetItem(META_KEY, JSON.stringify(out));
  return out;
}

/** Makes this browser and the engine the same, once. */
export async function syncPrefs(items: Items = ITEMS, api: PrefsApi = engineApi, now: () => number = Date.now): Promise<void> {
  for (let tries = 0; tries < 4; tries++) {
    const doc = await api.get();
    // Read after the wait: a change made meanwhile counts.
    const mine = look(items, now());
    const send: Entries = {};
    let took = false;
    for (const [k, item] of Object.entries(items)) {
      const here = mine[k];
      const there = doc.keys[k];
      if (there && there.at > here.at) {
        if (there.v !== here.v) {
          item.set(there.v);
          took = true;
        }
        mine[k] = { v: item.get(), at: there.at };
      } else if (there ? here.at > there.at : here.v !== null) {
        send[k] = { v: here.v, at: here.at || now() };
      }
    }
    safeSetItem(META_KEY, JSON.stringify(mine));
    if (took && typeof window !== "undefined") window.dispatchEvent(new Event(SHARED_EVENT));
    if (Object.keys(send).length === 0) return;
    // Every key goes back: one this version does not know is another's.
    if (await api.put(doc.rev, { ...doc.keys, ...send })) {
      const after = loadMeta();
      // One changed again while the save was out keeps its own time.
      for (const [k, e] of Object.entries(send)) if (after[k]?.at === mine[k].at) after[k] = e;
      safeSetItem(META_KEY, JSON.stringify(after));
      return;
    }
  }
}

/** In a browser only: takes the engine's settings (waiting a moment at most, so a slow engine does
 *  not hold the page up), then keeps them the same while the page is open. */
export async function startSharedPrefs(): Promise<void> {
  if (isDesktopApp()) return;
  let running = false;
  const go = async () => {
    if (running || document.visibilityState !== "visible") return;
    running = true;
    try {
      await syncPrefs();
    } catch {
      // The engine does not answer, or is too old for this: this browser has its own.
    }
    running = false;
  };
  setInterval(() => void go(), LOOK_MS);
  document.addEventListener("visibilitychange", () => void go());
  useSettings.subscribe(() => void go());
  await Promise.race([go(), new Promise((r) => setTimeout(r, 1500))]);
}
