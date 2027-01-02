/**
 * Activity: a history of what the app did for the person (uploads, downloads, installs, sends,
 * uninstalls, save backups and restores, deletes, packages made), kept in this browser's storage
 * so it outlasts a restart.
 * Everything here is pure (lib/activity.test.ts); the store that writes it is state/activity.ts.
 */
import type { Transfer } from "../api/engine";

/** How many entries the history keeps (the oldest go first). */
export const MAX_ENTRIES = 100;

export type ActivityKind =
  | "upload"
  /** An archive uploaded and extracted into a PS4 folder on the way. */
  | "extract"
  | "download"
  /** Stream & install: a package on this computer. */
  | "install"
  /** A package already on the PS4. */
  | "install_file"
  | "helper"
  | "payload"
  | "uninstall"
  | "save_backup"
  | "save_restore"
  /** Files deleted on the PS4 (captures, cleanup). */
  | "delete"
  /** A PS4 package made on this computer. */
  | "make_package"
  /** A file or folder copied from a network source to this computer (before its upload). */
  | "source_fetch"
  /** Install from a link: the PS4 downloads the package from the web. */
  | "install_link"
  /** A list of download links the engine works through. */
  | "link_list"
  /** A cheat file from a community repository, added to GoldHEN's folder. */
  | "cheat_download"
  /** A payload release downloaded to this computer from a payload source. */
  | "payload_download"
  /** A scheduled task the engine ran (a reminder, a backup, rest mode, a look for leftovers). */
  | "schedule"
  /** A process stopped on the PS4 (Processes). */
  | "process_kill"
  /** A file or folder copied or moved on the PS4 (Files). */
  | "copy"
  | "move"
  /** A file or folder copied to another PS4, through this computer (Files). */
  | "copy_to_ps4"
  /** A .zip on the PS4 unpacked there (Files). */
  | "unzip"
  /** Files copied into a snapshot on the PS4, or put back from one (Files). */
  | "snapshot"
  | "snapshot_restore"
  /** A user activated offline on the PS4, or its old account keys put back (Users). */
  | "account_activate"
  | "account_restore"
  /** The offline PlayStation Network sign-in sent, or undone (Users). */
  | "np_signin"
  | "np_restore"
  /** A user renamed, given a picture (or the old one put back), or deleted on the PS4 (Users). */
  | "user_rename"
  | "user_picture"
  | "user_picture_restore"
  | "user_delete"
  /** A copy of the PS4 on this computer before a reset (Users). */
  | "console_backup"
  /** An install stopped on the PS4 (Install), a USB drive ejected (Hardware). */
  | "install_cancel"
  | "eject";

export const ACTIVITY_KINDS: readonly ActivityKind[] = [
  "upload",
  "extract",
  "download",
  "install",
  "install_file",
  "helper",
  "payload",
  "uninstall",
  "save_backup",
  "save_restore",
  "delete",
  "make_package",
  "source_fetch",
  "install_link",
  "link_list",
  "cheat_download",
  "payload_download",
  "schedule",
  "process_kill",
  "copy",
  "move",
  "copy_to_ps4",
  "unzip",
  "snapshot",
  "snapshot_restore",
  "account_activate",
  "account_restore",
  "np_signin",
  "np_restore",
  "user_rename",
  "user_picture",
  "user_picture_restore",
  "user_delete",
  "console_backup",
  "install_cancel",
  "eject",
];

export type ActivityOutcome = "running" | "done" | "failed" | "stopped";

export interface ActivityEntry {
  id: string;
  kind: ActivityKind;
  /** The engine's own run this entry shows while it runs (state/backupRunning.ts,
   *  state/linkLists.ts). */
  engineRun?: string;
  /** What it was about: a file name, a game, a PS4's name. */
  label: string;
  /** A second line: a folder, a port. */
  detail?: string;
  /** The PS4's address. */
  addr?: string;
  /** A copy to another PS4: the PS4 it comes from. */
  fromAddr?: string;
  startedAt: number;
  /** null while running. */
  endedAt: number | null;
  outcome: ActivityOutcome;
  /** What went wrong, in the words of the time. */
  error?: string;
  /** An i18n key for what went wrong (shown in the current language). */
  errorKey?: string;
  bytes?: number;
  totalBytes?: number;
  /** The engine uploads this entry follows (uploads, save restores). They outlive a reload of
   *  the page, so a running entry with these is followed again instead of called stopped. */
  transfers?: string[];
  /** The engine's package build this entry follows (it outlives a reload of the page too). */
  build?: string;
  /** The engine's queue item this entry follows (an install). Like `transfers`, it outlives a
   *  reload of the page. */
  queueItem?: string;
  /** The job on the PS4 this entry follows (a copy, a move, an unzip). Like `transfers`, it
   *  outlives a reload of the page. */
  job?: Ps4JobRef;
  /** The engine's copy of a whole PS4 this entry follows (it outlives a reload of the page too). */
  backup?: string;
}

/** A job on a PS4. `move`: its two paths, which alone can say that a move the PS4 no longer lists
 *  came to its end (each file leaves the first place once its copy is safe). */
export interface Ps4JobRef {
  addr: string;
  id: string;
  move?: { from: string; to: string };
}

/** The kind filter on the Activity screen: a few kinds share one choice. */
export type KindFilter =
  | "all"
  | "upload"
  | "download"
  | "install"
  | "send"
  | "uninstall"
  | "saves"
  | "delete"
  | "packages"
  | "schedule"
  | "console"
  | "files";

export const KIND_FILTERS: readonly KindFilter[] = [
  "all",
  "upload",
  "download",
  "install",
  "send",
  "uninstall",
  "saves",
  "delete",
  "packages",
  "schedule",
  "console",
  "files",
];

const KIND_GROUP: Record<ActivityKind, Exclude<KindFilter, "all">> = {
  upload: "upload",
  extract: "upload",
  download: "download",
  install: "install",
  install_file: "install",
  helper: "send",
  payload: "send",
  uninstall: "uninstall",
  save_backup: "saves",
  save_restore: "saves",
  delete: "delete",
  make_package: "packages",
  source_fetch: "download",
  install_link: "install",
  link_list: "download",
  cheat_download: "upload",
  payload_download: "download",
  schedule: "schedule",
  process_kill: "console",
  copy: "files",
  move: "files",
  copy_to_ps4: "files",
  unzip: "files",
  snapshot: "files",
  snapshot_restore: "files",
  account_activate: "console",
  account_restore: "console",
  np_signin: "console",
  np_restore: "console",
  user_rename: "console",
  user_picture: "console",
  user_picture_restore: "console",
  user_delete: "console",
  console_backup: "saves",
  install_cancel: "install",
  eject: "console",
};

export type OutcomeFilter = "all" | "done" | "failed" | "stopped";

export const OUTCOME_FILTERS: readonly OutcomeFilter[] = ["all", "done", "failed", "stopped"];

export function matches(e: ActivityEntry, kind: KindFilter, outcome: OutcomeFilter): boolean {
  if (kind !== "all" && KIND_GROUP[e.kind] !== kind) return false;
  if (outcome !== "all" && e.outcome !== outcome) return false;
  return true;
}

const isKind = (v: unknown): v is ActivityKind =>
  typeof v === "string" && (ACTIVITY_KINDS as readonly string[]).includes(v);
const isOutcome = (v: unknown): v is ActivityOutcome =>
  v === "running" || v === "done" || v === "failed" || v === "stopped";

/** The stored history as read back: bad entries dropped, newest first, at most MAX_ENTRIES.
 *  A running entry that follows something the engine or the PS4 does (uploads, a package build, a
 *  copy on the PS4) stays running (it is followed again); any other running entry ended when the app closed. */
export function loadEntries(raw: string | null, now: number): ActivityEntry[] {
  if (!raw) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const out: ActivityEntry[] = [];
  for (const v of parsed) {
    if (!v || typeof v !== "object") continue;
    const e = v as Partial<ActivityEntry>;
    if (typeof e.id !== "string" || !isKind(e.kind) || !isOutcome(e.outcome)) continue;
    if (typeof e.startedAt !== "number") continue;
    // Shown while the engine runs it: asked for again, not remembered.
    if (e.engineRun && e.outcome === "running") continue;
    const entry: ActivityEntry = {
      ...(e as ActivityEntry),
      label: typeof e.label === "string" ? e.label : "",
      endedAt: typeof e.endedAt === "number" ? e.endedAt : null,
    };
    const followed =
      (entry.transfers && entry.transfers.length > 0) ||
      typeof entry.build === "string" ||
      !!entry.queueItem ||
      typeof entry.job?.id === "string" ||
      typeof entry.backup === "string";
    if (entry.outcome === "running" && !followed) {
      entry.outcome = "stopped";
      entry.endedAt = now;
      entry.errorKey = "activity_ended_app_closed";
    }
    out.push(entry);
  }
  return out.slice(0, MAX_ENTRIES);
}

/** Adds an entry at the top; past MAX_ENTRIES the oldest finished ones go. */
export function addEntry(entries: ActivityEntry[], entry: ActivityEntry): ActivityEntry[] {
  const next = [entry, ...entries];
  if (next.length <= MAX_ENTRIES) return next;
  // Running entries are never dropped; finished ones go from the bottom (oldest).
  const keep: ActivityEntry[] = [];
  let room = MAX_ENTRIES;
  const running = next.filter((e) => e.outcome === "running").length;
  room -= running;
  for (const e of next) {
    if (e.outcome === "running") keep.push(e);
    else if (room > 0) {
      keep.push(e);
      room--;
    }
  }
  return keep;
}

/** Where a group of engine uploads stands: still going, or how it ended. Missing ones count as
 *  stopped (the engine was restarted and forgot them). `paused`: what is open waits for a Resume. */
export function transfersOutcome(
  ids: string[],
  items: Transfer[],
): { outcome: ActivityOutcome; bytes: number; totalBytes: number; error?: string; reason?: string; paused: boolean } {
  let bytes = 0;
  let totalBytes = 0;
  let running = false;
  let moving = false;
  let failed = false;
  let stopped = false;
  let error: string | undefined;
  let reason: string | undefined;
  for (const id of ids) {
    const t = items.find((x) => x.id === id);
    if (!t) {
      stopped = true;
      continue;
    }
    bytes += t.bytesDone;
    totalBytes += t.bytesTotal;
    // A paused upload has not ended: it goes on when resumed.
    if (t.state === "queued" || t.state === "running" || t.state === "paused") {
      running = true;
      if (t.state !== "paused") moving = true;
    }
    else if (t.state === "failed") {
      if (!failed) ({ error, reason } = t);
      failed = true;
    } else if (t.state === "cancelled") stopped = true;
  }
  const outcome: ActivityOutcome = running ? "running" : failed ? "failed" : stopped ? "stopped" : "done";
  return { outcome, bytes, totalBytes, error, reason, paused: running && !moving };
}
