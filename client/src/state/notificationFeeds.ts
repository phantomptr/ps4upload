/**
 * What goes into the bell (state/notifications.ts): every job that ends (Activity), a newer
 * PS4Upload once per version, and a PS4 helper older or newer than this app once per PS4 and
 * helper version. Started once (main.tsx).
 */
import type { ActivityEntry } from "../lib/activity";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { compareVersions } from "../lib/version";
import { onActivityFinished, useActivity } from "./activity";
import { updateWaiting, useAppUpdates } from "./appUpdates";
import {
  NOTIFICATIONS_KEY,
  pushNotification,
  runNotificationAutoPrune,
  useNotifications,
  type NotificationInput,
  type NotificationLevel,
} from "./notifications";

/** The notification an ended job gets. A failed one opens the bug report; the others Activity. */
export function jobNotification(entry: ActivityEntry): { level: NotificationLevel; input: NotificationInput } | null {
  if (entry.outcome === "running") return null;
  const failed = entry.outcome === "failed";
  return {
    level: entry.outcome === "done" ? "success" : failed ? "error" : "info",
    input: {
      kind: entry.kind,
      title: entry.label || undefined,
      error: failed ? entry.error : undefined,
      errorKey: failed ? entry.errorKey : undefined,
      link: failed ? undefined : "/activity",
    },
  };
}

/** The bell used to list the last ended jobs straight from Activity: the first start with the
 *  kept list takes those in (what was seen there stays read), so nothing it showed is lost. */
export function takeInOldBell(entries: readonly ActivityEntry[]): void {
  if (safeGetItem(NOTIFICATIONS_KEY) !== null) return;
  safeSetItem(NOTIFICATIONS_KEY, "[]");
  const seenAt = Number(safeGetItem("ps4upload.inbox.seen.v1")) || 0;
  const ended = entries
    .filter((e) => e.outcome !== "running" && e.endedAt)
    .sort((a, b) => (a.endedAt ?? 0) - (b.endedAt ?? 0))
    .slice(-20);
  for (const e of ended) {
    const n = jobNotification(e);
    if (n) pushNotification(n.level, n.input, e.endedAt ?? Date.now());
  }
  const st = useNotifications.getState();
  st.markRead(st.entries.filter((n) => n.ts <= seenAt).map((n) => n.id));
}

const UPDATE_INBOXED_KEY = "ps4upload.update.inboxed";

/** A newer release waiting (not skipped): one notification per version. */
export function noteUpdateWaiting(version: string | null): void {
  if (!version || safeGetItem(UPDATE_INBOXED_KEY) === version) return;
  safeSetItem(UPDATE_INBOXED_KEY, version);
  pushNotification("info", { titleKey: "update_available_button", vars: { version }, link: "/settings" });
}

const HELPER_NOTED_KEY = "ps4upload.notifications.helper.v1";

/** Which way a PS4's helper is off from this app (they ship together), or null when they match. */
export function helperSkew(helper: string | undefined, app: string | undefined): "older" | "newer" | null {
  if (!helper || !app) return null;
  const c = compareVersions(helper, app);
  if (c === null || c === 0) return null;
  return c < 0 ? "older" : "newer";
}

/** A PS4's helper is older or newer than this app: one notification per PS4, helper version and
 *  app version. */
export function noteHelperVersion(addr: string, name: string, helper: string | undefined, app: string | undefined): void {
  const skew = helperSkew(helper, app);
  if (!skew || !helper || !app) return;
  let noted: Record<string, string> = {};
  try {
    const v: unknown = JSON.parse(safeGetItem(HELPER_NOTED_KEY) ?? "{}");
    if (v && typeof v === "object") noted = v as Record<string, string>;
  } catch {
    // Unreadable: start over.
  }
  const mark = `${helper}|${app}`;
  if (noted[addr] === mark) return;
  safeSetItem(HELPER_NOTED_KEY, JSON.stringify({ ...noted, [addr]: mark }));
  const vars = { helper, app, name: name || addr };
  if (skew === "older") {
    pushNotification("warning", { titleKey: "helper_update_title", bodyKey: "helper_update_body", vars, link: "/connection" });
  } else {
    pushNotification("warning", { titleKey: "notif_helper_newer_title", bodyKey: "helper_newer_than_app", vars, link: "/settings" });
  }
}

const PRUNE_EVERY_MS = 6 * 3_600_000;
let started = false;

/** Feeds the bell for as long as the app runs. */
export function startNotificationFeeds(): void {
  if (started) return;
  started = true;
  takeInOldBell(useActivity.getState().entries);
  runNotificationAutoPrune();
  setInterval(runNotificationAutoPrune, PRUNE_EVERY_MS);
  onActivityFinished((entry) => {
    const n = jobNotification(entry);
    if (n) pushNotification(n.level, n.input);
  });
  noteUpdateWaiting(updateWaiting(useAppUpdates.getState()));
  useAppUpdates.subscribe((s) => noteUpdateWaiting(updateWaiting(s)));
}
