/**
 * Settings › Back up and restore: the app's settings as one file, to keep or to move to another
 * computer. Only settings and the saved PS4s: no Activity history, no file lists.
 *
 * And the backups the app keeps by itself (below): a copy of every setting each day and before a
 * sync or a restore, in two places so either can bring a device back. The engine keeps the newest
 * 14 (`/api/settings-backup`, in its data folder: a server's volume for the web page). A PS4
 * nobody else uses (state/ownConsoles) keeps every app's latest, trimmed to fit: an index document
 * ("backups") hands out a fixed set of slots, keyed by each app's own sync id.
 */

import { meshDocGet, meshDocPut } from "../api/mesh";
import { request } from "../api/engine";
import { safeGetItem, safeRemoveItem, safeSetItem } from "./safeStorage";
import { isSecretKey } from "./sharedPrefs";

export const BACKUP_APP = "ps4upload-settings";
/** 2 and 3: the file carries every setting it knows of, so one that was at its default when the
 *  file was made goes back to its default on restore. 3 knows Play's settings as they are kept
 *  now. A format 1 file (0.0.7 and before) knew fewer settings and only ever sets what it holds. */
export const BACKUP_FORMAT = 3;

/** What a format 1 file carried. */
const FORMAT_1_KEYS: readonly string[] = [
  "ps4upload.settings.v1",
  "ps4upload.lang",
  "ps4upload.consoles.v1",
  "ps4upload.payloads.v1",
  "ps4upload.library.folders",
  "ps4upload.saves.backupFolder",
  "ps4upload.tray.v1",
  "ps4upload.accessibility.v1",
];

/** What a format 2 file carried besides. */
const FORMAT_2_KEYS: readonly string[] = [
  ...FORMAT_1_KEYS,
  // Updates: which versions, whether to look, whether to install on quit.
  "ps4upload.update.channel",
  "ps4upload.update.autoCheck",
  "ps4upload.update.installOnQuit",
  "ps4upload.update.autoInstall",
  // The payload playlist, TV mode, how long notifications are kept, the name shown when sharing.
  "ps4upload.payloads.playlist.v1",
  "ps4upload.tv_mode.v1",
  "ps4upload.notif_prune_days.v1",
  "ps4upload.share_name.v1",
  // How lists are shown.
  "ps4upload.files.sort",
  "ps4upload.files.folders.v1",
  "ps4upload.files.twoPane.v1",
  "ps4upload.collection.view.v1",
  "ps4upload.sidebar.collapsed.v1",
];

/** Remote Play as 0.0.12 and before kept it: the app carries these over into rp_prefs and
 *  rp_controls where there are none yet. */
const OLD_PLAY_KEYS: readonly string[] = [
  "ps4upload.rp.controller.v1",
  "ps4upload.rp.picture.v1",
  "ps4upload.rp.quality.v1",
  "ps4upload.rp.mic.v1",
  "ps4upload.rp.volume.v1",
  "ps4upload.rp.mini.v1",
  "ps4upload.rp.replay.v1",
];
/** What those are carried over into. */
const PLAY_PREFS: readonly string[] = ["ps4upload.rp_prefs.v1", "ps4upload.rp_controls.v1"];

/** Play's settings. A new one of them joins backups and the desktop app's settings file here. */
export const PLAY_KEYS: readonly string[] = [
  ...PLAY_PREFS,
  "ps4upload.rp_pad_profiles.v1",
  "ps4upload.rp_pad_deadzones.v1",
  "ps4upload.rp.capture.v1",
  "ps4upload.rp.keymap.v1",
  "ps4upload.rp.mini_corner.v1",
  "ps4upload.room.voiceHow",
  "ps4upload.rooms.sort",
  "ps4upload.rooms.tab",
  "ps4upload.pt_network",
];

/**
 * The localStorage keys a backup file carries: what a person set and would expect back. Not
 * carried: history and lists (Activity, notifications, play time, rooms played), what was seen or
 * dismissed, where each screen was left, a version skipped, and room passwords (nothing secret
 * goes in a file).
 */
const FORMAT_3_KEYS: readonly string[] = [
  ...FORMAT_2_KEYS,
  ...PLAY_KEYS,
  ...OLD_PLAY_KEYS,
  "ps4upload.sidebar.closed.v1",
  "ps4upload.library.rename_pattern",
  "ps4upload.package.output_dir",
  "ps4upload.package.work_dir",
  "ps4upload.package.keep_both",
  "ps4upload.package.gentle",
];

export const BACKUP_KEYS: readonly string[] = [
  ...FORMAT_3_KEYS,
  // Since 0.0.16: a file made before does not know them, so one without them says nothing.
  "ps4upload.console_settings.v1",
  "ps4upload.payloads.playlists.v2",
  // Since 14.0.18, the same.
  "ps4upload.update.source",
];

/** What a file of `format` knew of: not in it, at its default when it was made. */
function knownBy(format: number): readonly string[] {
  if (format >= 3) return FORMAT_3_KEYS;
  return format === 2 ? [...FORMAT_2_KEYS, ...OLD_PLAY_KEYS, "ps4upload.rp.keymap.v1"] : [];
}

/** Settings from a file that holds Play's as they were kept before: the app carries them over
 *  again at its next start, which it only does while it has no newer ones. */
function carryPlayOver(items: Record<string, string>): string[] {
  const old = OLD_PLAY_KEYS.some((k) => k in items);
  return old && !PLAY_PREFS.some((k) => k in items) ? [...PLAY_PREFS] : [];
}

export interface SettingsBackup {
  app: typeof BACKUP_APP;
  format: number;
  version: string;
  exportedAt: string;
  items: Record<string, string>;
}

export function makeBackup(get: (key: string) => string | null, version: string, now: Date): SettingsBackup {
  const items: Record<string, string> = {};
  for (const k of BACKUP_KEYS) {
    const v = get(k);
    if (v !== null) items[k] = v;
  }
  return { app: BACKUP_APP, format: BACKUP_FORMAT, version, exportedAt: now.toISOString(), items };
}

/** A file name with the day in it: ps4upload-settings-2026-12-08.json. */
export function backupFileName(now: Date): string {
  return `${BACKUP_APP}-${now.toISOString().slice(0, 10)}.json`;
}

export type ReadBackup =
  /** `reset`: settings the file knows of and does not hold (they were at their default). */
  | { ok: true; items: Record<string, string>; reset: string[] }
  | { ok: false; reason: "not_json" | "not_backup" | "newer" | "empty" };

/** A backup file's settings, or why it can't be used. Keys it should not carry are dropped. */
export function readBackup(text: string): ReadBackup {
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch {
    return { ok: false, reason: "not_json" };
  }
  if (!v || typeof v !== "object") return { ok: false, reason: "not_backup" };
  const o = v as Record<string, unknown>;
  if (o.app !== BACKUP_APP || typeof o.format !== "number") return { ok: false, reason: "not_backup" };
  if (o.format > BACKUP_FORMAT) return { ok: false, reason: "newer" };
  if (!o.items || typeof o.items !== "object") return { ok: false, reason: "not_backup" };
  const items: Record<string, string> = {};
  for (const [k, val] of Object.entries(o.items as Record<string, unknown>)) {
    if (BACKUP_KEYS.includes(k) && typeof val === "string") items[k] = val;
  }
  if (Object.keys(items).length === 0) return { ok: false, reason: "empty" };
  const reset = new Set([...knownBy(o.format).filter((k) => !(k in items)), ...carryPlayOver(items)]);
  return { ok: true, items, reset: [...reset] };
}

/** Puts a read backup in place: every setting it holds is set, and (a format 2 file) every other
 *  setting it knows of goes back to its default. Anything else stored is left alone. */
export function applyBackup(
  backup: { items: Record<string, string>; reset: string[] },
  set: (key: string, value: string) => void,
  remove: (key: string) => void,
): void {
  for (const [k, v] of Object.entries(backup.items)) set(k, v);
  for (const k of backup.reset) remove(k);
}

// ------------------------------------------------------------------ the backups the app keeps

const NS_PREFIX = "ps4upload.";
/** When the last automatic backup was taken (never itself backed up or restored). */
const LAST_AUTO_KEY = "ps4upload.settings_backup.last_auto.v1";
/** Per PS4: when this device's copy there was last written ({addr: ms}). */
const LAST_CONSOLE_KEY = "ps4upload.settings_backup.last_console.v1";
/** Set by a restore, for the start that follows it (state/userConfig.ts): the settings it wrote
 *  are the ones asked for, and the desktop app's settings file, which still holds the ones from
 *  before, must not be applied over them. */
export const RESTORED_KEY = "ps4upload.settings_backup.restored.v1";
/** Keys that describe this app or its work rather than its set-up: never backed up, never
 *  restored (another device's sync id would make two devices one; an old history would replace
 *  the live one). */
const OWN_KEYS = new Set([
  LAST_AUTO_KEY,
  LAST_CONSOLE_KEY,
  RESTORED_KEY,
  "ps4upload.mesh_state.v1",
  "ps4upload.mesh_taken_back.v1",
  "ps4upload.mesh_shared_ids.v1",
  // Only a press on this device says that nobody else uses a PS4.
  "ps4upload.own_consoles.v1",
  "ps4upload.shared_prefs.v1",
  "ps4upload.consoles.shared.v1",
  "ps4upload.console_ids.v1",
  "ps4upload.join.device",
  "ps4upload.join.console",
  "ps4upload.join.last",
  "ps4upload.pad.device",
  "ps4upload.mcp.savedUrl",
  "ps4upload.activity.v1",
  "ps4upload.notifications.v1",
  "ps4upload.notifications.helper.v1",
  "ps4upload.transfers.cleared.v1",
  "ps4upload.playTime.v1",
  "ps4upload.rooms.art",
  "ps4upload.rooms.played",
  "ps4upload.bugReportDraft.v1",
  "ps4upload.chunk-reload-at",
  "ps4upload.update-check",
]);
/** What a PS4 keeps: only the settings a backup file carries. Everything else (account IDs with
 *  their users' names, where each screen was left) stays in the engine's copies. */
const ON_A_PS4: ReadonlySet<string> = new Set(BACKUP_KEYS);
const isOwnKey = (k: string) => !k.startsWith(NS_PREFIX) || OWN_KEYS.has(k) || isSecretKey(k);
const DAY_MS = 24 * 60 * 60 * 1000;
/** Before-sync backups at most this often (a busy sync must not rotate the daily ones out). */
const BEFORE_SYNC_EVERY_MS = 60 * 60 * 1000;
/** The PS4's copy as written, JSON and all, stays under this: one request to the PS4 carries at
 *  most 56 KiB, and the copy is sent in one. */
export const CONSOLE_BUDGET = 48 * 1024;

export type BackupReason = "manual" | "daily" | "before-sync" | "before-restore";

export interface Bundle {
  meta: {
    generated_at_ms: number;
    schema: 1;
    reason?: string;
    device?: string;
    /** Keys left out to fit on a PS4. */
    dropped?: string[];
  };
  local_storage: Record<string, string>;
}

/** Every setting of this app, as it is now. */
export function buildBundle(reason: BackupReason = "manual", device = ""): Bundle {
  const local_storage: Record<string, string> = {};
  try {
    for (let i = 0; i < window.localStorage.length; i++) {
      const k = window.localStorage.key(i);
      const v = k && !isOwnKey(k) ? safeGetItem(k) : null;
      if (k && v !== null) local_storage[k] = v;
    }
  } catch {
    // Storage blocked: an empty bundle, which nothing restores from.
  }
  return { meta: { generated_at_ms: Date.now(), schema: 1, reason, device }, local_storage };
}

/** Puts a bundle's settings in place; a setting it does not hold goes back to its default, unless
 *  the bundle says it was left out. Throws on what is no bundle, before anything is written. */
export function applyBundle(parsed: unknown): void {
  const b = parsed as Partial<Bundle> | null;
  const ls = b?.local_storage;
  if (!ls || typeof ls !== "object") throw new Error("not a PS4Upload settings backup");
  const items = Object.entries(ls).filter((e): e is [string, string] => !isOwnKey(e[0]) && typeof e[1] === "string");
  if (!items.length) throw new Error("no settings in this backup");
  const held = new Set([...items.map(([k]) => k), ...(b.meta?.dropped ?? [])]);
  const reset = [...BACKUP_KEYS.filter((k) => !held.has(k)), ...carryPlayOver(Object.fromEntries(items))];
  for (const [k, v] of items) safeSetItem(k, v);
  for (const k of reset) safeRemoveItem(k);
  safeSetItem(RESTORED_KEY, "1");
}

/** The bundle cut to `budget` bytes for a PS4: the largest values (histories, caches) go
 *  first, and are listed in `meta.dropped`. */
export function trimBundle(b: Bundle, budget = CONSOLE_BUDGET): Bundle {
  // Sizes as written: a stored value is JSON text, and every quote in it is escaped again.
  const cost = (k: string, v: string) => JSON.stringify(k).length + JSON.stringify(v).length + 2;
  const entries = Object.entries(b.local_storage)
    .filter(([k]) => ON_A_PS4.has(k))
    .sort((x, y) => cost(x[0], x[1]) - cost(y[0], y[1]));
  const kept: Record<string, string> = {};
  const dropped: string[] = [];
  let size = 512;
  for (const [k, v] of entries) {
    const add = cost(k, v);
    if (size + add > budget) dropped.push(k);
    else {
      kept[k] = v;
      size += add;
    }
  }
  const out = (): Bundle => ({ meta: { ...b.meta, dropped }, local_storage: kept });
  // The list of dropped names counts too: the largest kept values go until the whole fits.
  const byCost = Object.keys(kept).sort((x, y) => cost(y, kept[y]) - cost(x, kept[x]));
  while (JSON.stringify(out()).length > budget && byCost.length > 0) {
    const k = byCost.shift() as string;
    delete kept[k];
    dropped.push(k);
  }
  return out();
}

// ---- the engine's copies ----

export interface BackupEntry {
  id: string;
  at: number;
  reason: string;
  device: string;
  keys: number;
  bytes: number;
}

export async function listEngineBackups(): Promise<BackupEntry[]> {
  const b = await request<{ backups?: BackupEntry[] }>("/api/settings-backup", { quiet: true });
  return Array.isArray(b.backups) ? b.backups : [];
}

export function getEngineBackup(id: string): Promise<Bundle> {
  return request<Bundle>(`/api/settings-backup/get?id=${encodeURIComponent(id)}`, { quiet: true });
}

export async function saveEngineBackup(bundle: Bundle): Promise<void> {
  await request("/api/settings-backup", { method: "POST", json: { reason: bundle.meta.reason ?? "manual", bundle }, quiet: true });
}

// ---- the copies on a PS4 ----

const INDEX_DOC = "backups";
const SLOTS = 16;

interface IndexEntry {
  slot: number;
  /** The app's sync id (lib/meshShare's device). */
  app: string;
  name: string;
  at: number;
  keys: number;
}

export interface ConsoleBackup extends IndexEntry {
  bundle: Bundle;
}

const slotDoc = (slot: number) => `backup-${String(slot).padStart(2, "0")}`;

function readIndex(doc: Record<string, unknown> | null): IndexEntry[] {
  const list = doc && Array.isArray(doc.list) ? (doc.list as Partial<IndexEntry>[]) : [];
  return list.filter(
    (e): e is IndexEntry =>
      typeof e?.slot === "number" &&
      e.slot >= 1 &&
      e.slot <= SLOTS &&
      typeof e.app === "string" &&
      typeof e.at === "number",
  );
}

/** Which slot `app` writes: its own, a free one, or the one written longest ago. */
export function pickSlot(list: readonly IndexEntry[], app: string): number {
  const mine = list.find((e) => e.app === app);
  if (mine) return mine.slot;
  for (let s = 1; s <= SLOTS; s++) if (!list.some((e) => e.slot === s)) return s;
  return [...list].sort((a, b) => a.at - b.at)[0].slot;
}

/** Writes this app's copy to the PS4. False when it keeps no documents, or when it is no longer
 *  `wanted` there (the switch went off meanwhile): then nothing of it stays. */
export async function saveConsoleBackup(
  addr: string,
  app: string,
  name: string,
  bundle: Bundle,
  wanted: () => boolean = () => true,
): Promise<boolean> {
  const doc = trimBundle(bundle);
  // Claim the slot first (the index's revision makes two apps' claims one after the other), then
  // fill it.
  let slot = 0;
  for (let i = 0; i < 4 && !slot; i++) {
    const cur = await meshDocGet(addr, INDEX_DOC);
    if (!cur.supported) return false;
    const list = readIndex(cur.doc);
    const s = pickSlot(list, app);
    const entry: IndexEntry = {
      slot: s,
      app,
      name,
      at: doc.meta.generated_at_ms,
      keys: Object.keys(doc.local_storage).length,
    };
    const next = [...list.filter((e) => e.slot !== s && e.app !== app), entry];
    const put = await meshDocPut(addr, INDEX_DOC, cur.rev, { v: 1, list: next });
    if (!put.supported) return false;
    if (put.saved) slot = s;
  }
  if (!slot) return false;
  for (let i = 0; i < 3 && wanted(); i++) {
    const cur = await meshDocGet(addr, slotDoc(slot));
    if (!cur.supported) return false;
    const put = await meshDocPut(addr, slotDoc(slot), cur.rev, { app, ...doc } as unknown as Record<string, unknown>);
    if (!put.supported) return false;
    if (put.saved && wanted()) return true;
    if (put.saved) break;
  }
  if (!wanted()) {
    // The index may no longer name it: the copy itself first.
    await clearSlot(addr, slot, app);
    await removeConsoleBackup(addr, app);
  }
  return false;
}

/** Empties `slot` when `app`'s copy is in it. False when that did not go through. */
async function clearSlot(addr: string, slot: number, app: string): Promise<boolean> {
  for (let i = 0; i < 4; i++) {
    const at = await meshDocGet(addr, slotDoc(slot), { quiet: true });
    if (!at.supported) return false;
    if (at.doc?.app !== app) return true;
    const put = await meshDocPut(addr, slotDoc(slot), at.rev, {}, { quiet: true });
    if (!put.supported) return false;
    if (put.saved) return true;
  }
  return false;
}

/** Forgets when the copy on this PS4 was written: with sharing on again the next one is due. */
function forgetConsoleTime(addr: string) {
  const { [addr]: was, ...rest } = consoleTimes();
  if (was !== undefined) safeSetItem(LAST_CONSOLE_KEY, JSON.stringify(rest));
}

function consoleTimes(): Record<string, number> {
  try {
    return (JSON.parse(safeGetItem(LAST_CONSOLE_KEY) ?? "{}") as Record<string, number> | null) ?? {};
  } catch {
    return {};
  }
}

/** Takes `app`'s copy off the PS4. True once none is there. */
export async function removeConsoleBackup(addr: string, app: string): Promise<boolean> {
  forgetConsoleTime(addr);
  for (let i = 0; i < 4; i++) {
    const cur = await meshDocGet(addr, INDEX_DOC, { quiet: true });
    if (!cur.supported) return false;
    const list = readIndex(cur.doc);
    const mine = list.find((e) => e.app === app);
    if (!mine) return true;
    // The copy first: an index that no longer names it would leave it there for good.
    if (!(await clearSlot(addr, mine.slot, app))) return false;
    const put = await meshDocPut(addr, INDEX_DOC, cur.rev, { v: 1, list: list.filter((e) => e.app !== app) }, { quiet: true });
    if (!put.supported) return false;
    if (put.saved) return true;
  }
  return false;
}

/** Every app's copy on this PS4, newest first. A slot whose document belongs to another app
 *  (it was handed on) is left out. */
export async function listConsoleBackups(addr: string): Promise<ConsoleBackup[]> {
  const idx = await meshDocGet(addr, INDEX_DOC);
  if (!idx.supported) return [];
  const out = await Promise.all(
    readIndex(idx.doc).map(async (e) => {
      const got = await meshDocGet(addr, slotDoc(e.slot)).catch(() => null);
      const b = got && got.supported ? (got.doc as (Bundle & { app?: string }) | null) : null;
      if (!b || b.app !== e.app || !b.local_storage || typeof b.local_storage !== "object") return null;
      return { ...e, bundle: { meta: b.meta, local_storage: b.local_storage } };
    }),
  );
  return out.filter((x): x is ConsoleBackup => !!x).sort((a, b) => b.at - a.at);
}

// ---- automatic ----

let lastBeforeSync = 0;

/** A copy taken now, before a sync or a restore writes several settings: kept by the engine.
 *  Before a sync it never throws (the sync goes on); before a restore it does, so the restore can
 *  ask whether to go on without one. */
export function backupBeforeChange(reason: "before-sync" | "before-restore", device = ""): Promise<void> {
  if (reason === "before-sync") {
    if (Date.now() - lastBeforeSync < BEFORE_SYNC_EVERY_MS) return Promise.resolve();
    lastBeforeSync = Date.now();
  }
  // Built now (synchronously), so it holds the settings from before the change.
  const saved = saveEngineBackup(buildBundle(reason, device));
  return reason === "before-restore"
    ? saved
    : saved.catch((e: unknown) => console.warn("[settings-backup]", e instanceof Error ? e.message : e));
}

/** The daily copy: to the engine, and to the PS4 on show (`addr`, with this app's sync id) when
 *  it keeps documents. Never throws. */
export async function dailyBackup(addr: string | null, app: string, device = "", wanted: () => boolean = () => true): Promise<void> {
  const now = Date.now();
  const due = (at: unknown) => !(typeof at === "number" && now - at < DAY_MS && at <= now);
  const consoles = consoleTimes();
  const engineDue = due(Number(safeGetItem(LAST_AUTO_KEY) ?? 0));
  const consoleDue = !!addr && due(consoles[addr]);
  if (!engineDue && !consoleDue) return;
  const b = buildBundle("daily", device);
  if (!Object.keys(b.local_storage).length) return;
  if (engineDue) {
    try {
      await saveEngineBackup(b);
      safeSetItem(LAST_AUTO_KEY, String(now));
    } catch (e) {
      console.warn("[settings-backup]", e instanceof Error ? e.message : e);
    }
  }
  if (consoleDue && addr && (await saveConsoleBackup(addr, app, device, b, wanted).catch(() => false))) {
    safeSetItem(LAST_CONSOLE_KEY, JSON.stringify({ ...consoleTimes(), [addr]: now }));
  }
}
