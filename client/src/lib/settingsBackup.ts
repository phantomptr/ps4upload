/**
 * Settings › Back up and restore: the app's settings as one file, to keep or to move to another
 * computer. Only settings and the saved PS4s: no Activity history, no file lists.
 */

export const BACKUP_APP = "ps4upload-settings";
export const BACKUP_FORMAT = 1;

/** The localStorage keys a backup carries. */
export const BACKUP_KEYS: readonly string[] = [
  "ps4upload.settings.v1",
  "ps4upload.lang",
  "ps4upload.consoles.v1",
  "ps4upload.payloads.v1",
  "ps4upload.library.folders",
  "ps4upload.saves.backupFolder",
  "ps4upload.tray.v1",
  "ps4upload.accessibility.v1",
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
  | { ok: true; items: Record<string, string> }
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
  return { ok: true, items };
}
