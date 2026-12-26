/**
 * The settings live in the engine too, so every browser that opens the self-hosted page has the
 * same set-up (screens pinned on one computer were missing on another). Each browser keeps its
 * copy in localStorage as before; this keeps a fixed list of settings the same as the engine's
 * `/api/shared/prefs` (engine shared_prefs.rs).
 *
 * What is shared describes how the household uses PS4Upload: the sidebar's pinned, hidden and
 * folded screens, the folders, the payloads, rest mode, Make package. What stays on each device:
 * theme, language, text size and the other looks, which PS4 is picked, the windows and messages,
 * Remote Play, what was dismissed, and the history. The list of saved PS4s is not here
 * (state/consolesShare).
 *
 * Each setting carries the time it was last changed; between two, the newer change wins. A change
 * here is sent half a second after it is made; others' are looked for every 10 seconds, and the
 * stores read them at once (lib/liveSettings). The desktop and phone apps mirror theirs to their
 * own engine, so `GET|PATCH /api/settings` reads and changes what they use.
 *
 * To share one more setting: add it to SHARED, and to SETTINGS in the engine's settings_api.rs.
 * Never one that holds a password, a token or what wakes a PS4 (isSecretKey).
 */
import { EngineError, request } from "../api/engine";
import { isDesktopApp } from "./desktop";
import { reloadSettings } from "./liveSettings";
import { onStorageWrite, safeGetItem, safeRemoveItem, safeSetItem, storageClosed } from "./safeStorage";

const META_KEY = "ps4upload.shared_prefs.v1";
/** How often an open page looks for changes elsewhere. */
const LOOK_MS = 10_000;
/** A change here is sent this long after the last one (a burst of them is one save). */
const PUSH_MS = 500;
/** Told after settings came from elsewhere: a component that reads storage reads it again. */
export const SHARED_EVENT = "ps4upload:shared-prefs";

const APP_SETTINGS = "ps4upload.settings.v1";

/** One shared setting. `id`: its name in the engine. `key`: where it is stored; with `field`, one
 *  field of the JSON object there (the rest of that object stays on this device). */
export interface SharedSetting {
  id: string;
  key: string;
  field?: string;
  type?: "list" | "bool" | "text" | "choice";
  /** A choice's value as the app comes: not stored. */
  off?: string;
  /** Only between the browsers of one engine, never through a PS4 to other devices: a folder on
   *  this computer means nothing on another. */
  here?: boolean;
}

export const SHARED: readonly SharedSetting[] = [
  // The sidebar: pinned, hidden and folded screens.
  { id: "nav.hidden", key: APP_SETTINGS, field: "hiddenNav", type: "list" },
  { id: "nav.pinned", key: APP_SETTINGS, field: "pinnedNav", type: "list" },
  { id: "nav.closed", key: "ps4upload.sidebar.closed.v1" },
  // Games: the titles hidden from the grid.
  { id: "games.hidden", key: "ps4upload.games.hidden.v1" },
  // Folders.
  { id: "files.start", key: APP_SETTINGS, field: "startFolder", type: "text" },
  { id: "files.folders", key: "ps4upload.files.folders.v1" },
  { id: "library.folders", key: "ps4upload.library.folders", here: true },
  { id: "library.rename_pattern", key: "ps4upload.library.rename_pattern" },
  { id: "saves.folder", key: "ps4upload.saves.backupFolder", here: true },
  // Payloads (files on the engine's computer).
  { id: "payloads.playlist", key: "ps4upload.payloads.playlist.v1", here: true },
  { id: "payloads.playlists", key: "ps4upload.payloads.playlists.v2", here: true },
  { id: "payloads", key: "ps4upload.payloads.v1", here: true },
  // Each PS4's own settings, and what one without any has (rest mode).
  { id: "consoles.settings", key: "ps4upload.console_settings.v1" },
  { id: "power.rest_after_jobs", key: APP_SETTINGS, field: "restAfterJobs", type: "bool" },
  { id: "power.keep_ps4_awake", key: APP_SETTINGS, field: "keepPs4Awake", type: "choice", off: "off" },
  // Make package.
  { id: "package.output_dir", key: "ps4upload.package.output_dir", here: true },
  { id: "package.work_dir", key: "ps4upload.package.work_dir", here: true },
  { id: "package.keep_both", key: "ps4upload.package.keep_both" },
  { id: "package.gentle", key: "ps4upload.package.gentle" },
  { id: "notifications.keep_days", key: "ps4upload.notif_prune_days.v1" },
  // Settings › Uploads and Files & saves.
  { id: "uploads.always_overwrite", key: "ps4upload.always_overwrite" },
  { id: "uploads.show_files", key: "ps4upload.show_transfer_files" },
  { id: "files.system_read", key: "ps4upload.system_file_read" },
];

/** The ones every device that uses a PS4 shares through it (lib/meshShare). */
export const MESH_SHARED: readonly SharedSetting[] = SHARED.filter((s) => !s.here);

const BY_ID = new Map(SHARED.map((s) => [s.id, s]));
const KEYS: ReadonlySet<string> = new Set(SHARED.map((s) => s.key));

/** Whether a key in storage is (or holds) a shared setting. */
export function isSharedKey(key: string): boolean {
  return KEYS.has(key);
}

/** A key whose name says it holds a password, a token, what wakes a PS4 or what lets a remembered
 *  device in to play as this person (join/selfCode): never shared, written
 *  to the settings file or kept in a backup (the engine's shared_prefs.rs has the same words). */
export function isSecretKey(key: string): boolean {
  return /token|password|passcode|passes|secret|credential|regist|pairing|rp_?key(?!map)|wake_|pad\.rt\.|upload\.self\./i.test(key);
}

function storedObject(key: string): Record<string, unknown> {
  try {
    const v: unknown = JSON.parse(safeGetItem(key) ?? "null");
    if (v && typeof v === "object" && !Array.isArray(v)) return v as Record<string, unknown>;
  } catch {
    // Unreadable: the app uses its defaults too.
  }
  return {};
}

/** A shared setting's value here, as text; null when it is as the app comes. */
export function readShared(s: SharedSetting): string | null {
  if (!s.field) return safeGetItem(s.key);
  const v = storedObject(s.key)[s.field];
  if (s.type === "list") return Array.isArray(v) && v.length ? JSON.stringify(v) : null;
  if (s.type === "bool") return v === true ? "true" : null;
  return typeof v === "string" && v !== "" && v !== s.off ? v : null;
}

/** Puts a value in place (null: as the app comes). The store that owns it is not told. */
export function writeShared(s: SharedSetting, v: string | null): void {
  if (!s.field) {
    if (v === null) safeRemoveItem(s.key);
    else safeSetItem(s.key, v);
    return;
  }
  const o = storedObject(s.key);
  let next: unknown = v;
  if (s.type === "bool") next = v === "true";
  else if (s.type === "list" && v !== null) {
    try {
      next = JSON.parse(v);
    } catch {
      next = null;
    }
  }
  if (next === null) delete o[s.field];
  else o[s.field] = next;
  safeSetItem(s.key, JSON.stringify(o));
}

/** The stores and the screens read these settings again. */
export function tellChanged(settings: readonly SharedSetting[]): void {
  if (!settings.length) return;
  reloadSettings([...new Set(settings.map((s) => s.key))]);
  if (typeof window !== "undefined") window.dispatchEvent(new Event(SHARED_EVENT));
}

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
function look(now: number): Entries {
  const meta = loadMeta();
  const stamp = Math.max(now, 1 + Math.max(0, ...Object.values(meta).map((e) => e.at)));
  const out: Entries = {};
  for (const s of SHARED) {
    const v = readShared(s);
    const was = meta[s.id];
    out[s.id] = !was ? { v, at: 0 } : was.v === v ? was : { v, at: stamp };
  }
  safeSetItem(META_KEY, JSON.stringify(out));
  return out;
}

/** Set while settings from elsewhere are written here: those writes are not changes made here. */
let applying = false;

/** Makes this browser and the engine the same, once. */
export async function syncPrefs(api: PrefsApi = engineApi, now: () => number = Date.now): Promise<void> {
  for (let tries = 0; tries < 4; tries++) {
    const doc = await api.get();
    // Read after the wait: a change made meanwhile counts.
    const mine = look(now());
    const send: Entries = {};
    const took: SharedSetting[] = [];
    applying = true;
    try {
      for (const id of Object.keys(mine)) {
        const s = BY_ID.get(id)!;
        const here = mine[id];
        const there = doc.keys[id];
        if (there && there.at > here.at) {
          if (there.v !== here.v) {
            writeShared(s, there.v);
            took.push(s);
          }
          mine[id] = { v: readShared(s), at: there.at };
        } else if (there ? here.at > there.at : here.v !== null) {
          send[id] = { v: here.v, at: here.at || now() };
        }
      }
      safeSetItem(META_KEY, JSON.stringify(mine));
      tellChanged(took);
    } finally {
      applying = false;
    }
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

/** Keeps this browser (or app) and the engine the same while it runs; returns a stop. Resolves
 *  `first` once the first look is over. */
export function startSharedPrefs(api: PrefsApi = engineApi): { stop: () => void; first: Promise<void> } {
  let running = false;
  let again = false;
  const go = async (): Promise<void> => {
    if (storageClosed()) return;
    if (running) {
      again = true;
      return;
    }
    running = true;
    try {
      await syncPrefs(api);
    } catch {
      // The engine does not answer, or is too old for this: this browser has its own.
    }
    running = false;
    if (again) {
      again = false;
      void go();
    }
  };
  // What is here now is from before: a change from here on is stamped when it is made.
  look(Date.now());
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stopWrites = onStorageWrite((key) => {
    if (applying || !isSharedKey(key)) return;
    look(Date.now());
    clearTimeout(timer);
    timer = setTimeout(() => void go(), PUSH_MS);
  });
  const pull = () => {
    if (document.visibilityState === "visible") void go();
  };
  const every = setInterval(pull, LOOK_MS);
  document.addEventListener("visibilitychange", pull);
  window.addEventListener("focus", pull);
  return {
    first: go(),
    stop: () => {
      stopWrites();
      clearTimeout(timer);
      clearInterval(every);
      document.removeEventListener("visibilitychange", pull);
      window.removeEventListener("focus", pull);
    },
  };
}

/** Before the app shows: in a browser the engine's settings are taken first (waiting a moment at
 *  most, so a slow engine does not hold the page up). An app's own engine may still be starting:
 *  it shows at once, with the settings it has. */
export async function openSharedPrefs(): Promise<void> {
  const { first } = startSharedPrefs();
  if (isDesktopApp()) return;
  await Promise.race([first, new Promise((r) => setTimeout(r, 1500))]);
}
