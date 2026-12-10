/**
 * The bell's notifications, kept between starts (localStorage, the newest 64): jobs that ended, a
 * newer PS4Upload, a PS4 helper older or newer than this app. The bell (layout/NotificationInbox)
 * shows the newest few; the "This app" tab of the Notifications screen shows them all. What feeds
 * them is in state/notificationFeeds.ts.
 *
 * A notification keeps translation keys rather than words where it can, so it reads in the app's
 * language even after the language changes.
 */
import { create } from "zustand";
import type { ActivityKind } from "../lib/activity";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

export type NotificationLevel = "info" | "success" | "warning" | "error";

export interface AppNotification {
  id: string;
  /** When it came, in ms. */
  ts: number;
  level: NotificationLevel;
  /** The headline: a translation key (with `vars`), or words of its own. */
  titleKey?: string;
  title?: string;
  /** A second line: a translation key (with `vars`), or words of its own. */
  bodyKey?: string;
  body?: string;
  vars?: Record<string, string | number>;
  /** The job it is about (an Activity entry that ended). */
  kind?: ActivityKind;
  /** What went wrong. */
  error?: string;
  errorKey?: string;
  /** A screen to open from the row ("/settings", "/bug-report"). */
  link?: string;
  /** False until a list showed it. */
  read: boolean;
}

export type NotificationInput = Omit<AppNotification, "id" | "ts" | "level" | "read">;

export const NOTIFICATIONS_KEY = "ps4upload.notifications.v1";
export const MAX_NOTIFICATIONS = 64;
const LEVELS: readonly NotificationLevel[] = ["info", "success", "warning", "error"];

/** The stored list, keeping only well-formed entries. */
export function parseNotifications(raw: string | null): AppNotification[] {
  if (!raw) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  return parsed
    .filter(
      (e): e is AppNotification =>
        !!e &&
        typeof e === "object" &&
        typeof e.id === "string" &&
        typeof e.ts === "number" &&
        LEVELS.includes(e.level),
    )
    .map((e) => ({ ...e, read: e.read === true }))
    .slice(0, MAX_NOTIFICATIONS);
}

function persist(entries: AppNotification[]) {
  safeSetItem(NOTIFICATIONS_KEY, JSON.stringify(entries));
}

let seq = 0;
const newId = () => `n-${Date.now().toString(36)}-${(seq++).toString(36)}`;

interface NotificationsState {
  /** Newest first. */
  entries: AppNotification[];
  push: (level: NotificationLevel, input: NotificationInput, ts?: number) => string;
  /** Marks only these read (what a list showed). */
  markRead: (ids: readonly string[]) => void;
  remove: (id: string) => void;
  clear: () => void;
  /** Removes the ones older than `maxAgeMs`; returns how many went. */
  pruneOlderThan: (maxAgeMs: number) => number;
}

export const useNotifications = create<NotificationsState>((set, get) => {
  const save = (entries: AppNotification[]) => {
    persist(entries);
    set({ entries });
  };
  return {
    entries: parseNotifications(safeGetItem(NOTIFICATIONS_KEY)),
    push: (level, input, ts = Date.now()) => {
      const entry: AppNotification = { ...input, id: newId(), ts, level, read: false };
      const entries = [entry, ...get().entries].sort((a, b) => b.ts - a.ts).slice(0, MAX_NOTIFICATIONS);
      save(entries);
      return entry.id;
    },
    markRead: (ids) => {
      const want = new Set(ids);
      if (!get().entries.some((e) => !e.read && want.has(e.id))) return;
      save(get().entries.map((e) => (want.has(e.id) && !e.read ? { ...e, read: true } : e)));
    },
    remove: (id) => save(get().entries.filter((e) => e.id !== id)),
    clear: () => save([]),
    pruneOlderThan: (maxAgeMs) => {
      const cutoff = Date.now() - maxAgeMs;
      const before = get().entries;
      const kept = before.filter((e) => e.ts >= cutoff);
      if (kept.length === before.length) return 0;
      save(kept);
      return before.length - kept.length;
    },
  };
});

/** How many have not been shown yet. */
export function unreadOf(entries: readonly AppNotification[]): number {
  return entries.filter((e) => !e.read).length;
}

/** Adds a notification. An error that opens nothing gets a link to the bug report. */
export function pushNotification(level: NotificationLevel, input: NotificationInput, ts?: number): string {
  const withLink = level === "error" && !input.link ? { ...input, link: "/bug-report" } : input;
  return useNotifications.getState().push(level, withLink, ts);
}

// ------------------------------------------------------------- keeping them

const PRUNE_DAYS_KEY = "ps4upload.notif_prune_days.v1";
export const DEFAULT_PRUNE_DAYS = 30;
export const MAX_PRUNE_DAYS = 365;

/** A stored day count, clamped to 0–365 (0 keeps them all); 30 when unset or unreadable. */
export function parsePruneDays(raw: string | null): number {
  if (raw === null || raw.trim() === "") return DEFAULT_PRUNE_DAYS;
  const n = Number(raw);
  if (!Number.isFinite(n) || n < 0) return DEFAULT_PRUNE_DAYS;
  return Math.min(Math.floor(n), MAX_PRUNE_DAYS);
}

/** How many days notifications are kept; 0 keeps them all. */
export function getNotifPruneDays(): number {
  return parsePruneDays(safeGetItem(PRUNE_DAYS_KEY));
}

export function setNotifPruneDays(days: number): number {
  const clamped = Number.isFinite(days) ? Math.max(0, Math.min(MAX_PRUNE_DAYS, Math.floor(days))) : DEFAULT_PRUNE_DAYS;
  safeSetItem(PRUNE_DAYS_KEY, String(clamped));
  return clamped;
}

/** Removes the notifications older than the setting (at start, then every 6 hours). */
export function runNotificationAutoPrune(): number {
  const days = getNotifPruneDays();
  if (days <= 0) return 0;
  return useNotifications.getState().pruneOlderThan(days * 86_400_000);
}
