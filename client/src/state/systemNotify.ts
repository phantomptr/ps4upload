/**
 * A system notification when a job finishes or fails while the app is in the background (the same
 * jobs that get an in-app message, state/toasts.ts). Settings › This app can turn it off; on by
 * default. Shown by lib/osNotify.ts.
 */
import type { ActivityEntry } from "../lib/activity";
import { appIsForeground, ensureOsNotifyPermission, sendOsNotification } from "../lib/osNotify";
import { onActivityFinished } from "./activity";
import { tr } from "./lang";
import { useSettings } from "./settings";
import { toastFor } from "./toasts";

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** Title and body of the notification an ended entry gets, or null for none. */
export function systemNoticeFor(
  entry: ActivityEntry,
  enabled: boolean,
  inFront: boolean,
  t: Tr,
): { title: string; body: string } | null {
  if (inFront) return null;
  const toast = toastFor(entry, enabled);
  if (!toast || !toast.kind) return null;
  const good = toast.tone === "success";
  const title = t(good ? "toast_job_done" : "toast_job_failed", { what: t(`activity_kind_${toast.kind}`) });
  const error = toast.errorKey ? t(toast.errorKey) : toast.error;
  const body = !good && error ? `${toast.label}\n${error}` : toast.label;
  return { title, body };
}

onActivityFinished((entry) => {
  const n = systemNoticeFor(entry, useSettings.getState().systemNotify, appIsForeground(), tr);
  if (n) void sendOsNotification(n.title, n.body);
});

// The system asks for permission at start (when the switch is on), not in the middle of a job.
if (useSettings.getState().systemNotify) void ensureOsNotifyPermission();
