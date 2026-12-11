/**
 * Settings › Back up and restore: the app's settings as one file, to keep or to move to another
 * computer. Only settings and the saved PS4s: no Activity history, no file lists.
 */

export const BACKUP_APP = "ps4upload-settings";
/** 2: the file carries every setting it knows of, so one that was at its default when the file
 *  was made goes back to its default on restore. A format 1 file (0.0.7 and before) knew fewer
 *  settings and only ever sets what it holds. */
export const BACKUP_FORMAT = 2;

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

/**
 * The localStorage keys a backup carries: what a person set and would expect back. Not carried:
 * history and lists (Activity, notifications, play time, rooms played), what was seen or dismissed,
 * where each screen was left, a version skipped, and room passwords (nothing secret goes in a file).
 */
export const BACKUP_KEYS: readonly string[] = [
  ...FORMAT_1_KEYS,
  // Remote Play: the controller (dead zone, button map, mouse, on-screen controller), the keyboard's
  // keys, the picture tools, the quality, the microphone and sound level, instant replay.
  "ps4upload.rp.controller.v1",
  "ps4upload.rp.keymap.v1",
  "ps4upload.rp.picture.v1",
  "ps4upload.rp.quality.v1",
  "ps4upload.rp.mic.v1",
  "ps4upload.rp.volume.v1",
  "ps4upload.rp.mini.v1",
  "ps4upload.rp.replay.v1",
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
  const known = o.format >= 2 ? BACKUP_KEYS : [];
  return { ok: true, items, reset: known.filter((k) => !(k in items)) };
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
