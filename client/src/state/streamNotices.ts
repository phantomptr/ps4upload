// What the Play Together and stream code ported from PS5Upload tells the user (a decoder that
// failed, a capture with no sound…): shown as this app's toasts (state/toasts.ts). The
// bell (state/notifications.ts) keeps jobs and updates; these are about the moment, so they don't go
// in it.
import { pushNotice } from "./toasts";

export type NotificationLevel = "info" | "success" | "warning" | "error";

export interface NotificationExtras {
  body?: string;
  jobOutcome?: boolean;
  link?: string;
}

/** Shows `title` (and its body) as a toast; the id is for callers that keep one. */
export function pushNotification(level: NotificationLevel, title: string, extras?: NotificationExtras): string {
  pushNotice(level === "warning" ? "warn" : level === "error" ? "critical" : level, extras?.body ? `${title} ${extras.body}` : title);
  return "";
}
