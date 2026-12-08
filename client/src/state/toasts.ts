/**
 * Short messages in a corner of the app when a job ends: an upload, a download, an install, a
 * helper or payload send (done or failed). Settings can turn them off. They are fed by the
 * Activity history (state/activity.ts) and shown by components/Toaster.tsx.
 */
import { create } from "zustand";
import type { ActivityEntry, ActivityKind } from "../lib/activity";
import { onActivityFinished } from "./activity";
import { useSettings } from "./settings";

export interface Toast {
  id: number;
  tone: "good" | "bad";
  /** The job it is about; none for a plain message (`text`). */
  kind?: ActivityKind;
  label: string;
  /** A message of its own instead of "<job> finished" (rest mode after the jobs, say). */
  text?: string;
  /** What went wrong, for a failed job. */
  error?: string;
  errorKey?: string;
}

/** The jobs that get a message; the quick ones (uninstall, saves) show their result where they
 *  were started. */
const TOAST_KINDS: ReadonlySet<ActivityKind> = new Set([
  "upload",
  "extract",
  "download",
  "install",
  "install_file",
  "helper",
  "payload",
  // A reminder, or a task that ran at its time: said where the person is.
  "schedule",
]);

/** How long a message stays (a failure a little longer). */
const SHOW_MS = 6000;
const SHOW_BAD_MS = 10000;
/** At most this many at once; the oldest goes. */
const MAX_SHOWN = 4;

/** The message an ended entry gets, or null for none. */
export function toastFor(entry: ActivityEntry, enabled: boolean): Omit<Toast, "id"> | null {
  if (!enabled || !TOAST_KINDS.has(entry.kind)) return null;
  if (entry.outcome !== "done" && entry.outcome !== "failed") return null;
  return {
    tone: entry.outcome === "done" ? "good" : "bad",
    kind: entry.kind,
    label: entry.label,
    error: entry.error,
    errorKey: entry.errorKey,
  };
}

interface ToastsState {
  toasts: Toast[];
  push: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
}

let next = 1;

export const useToasts = create<ToastsState>((set, get) => ({
  toasts: [],
  push: (t) => {
    const id = next++;
    set({ toasts: [...get().toasts, { ...t, id }].slice(-MAX_SHOWN) });
    setTimeout(() => get().dismiss(id), t.tone === "bad" ? SHOW_BAD_MS : SHOW_MS);
  },
  dismiss: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
}));

/** A plain message, shown whatever the job-message setting says (it answers something the person
 *  asked for). */
export function pushNotice(tone: Toast["tone"], text: string): void {
  useToasts.getState().push({ tone, label: "", text });
}

onActivityFinished((entry) => {
  const t = toastFor(entry, useSettings.getState().toasts);
  if (t) useToasts.getState().push(t);
});
