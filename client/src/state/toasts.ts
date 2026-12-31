/**
 * Short messages in a corner of the app (components/Toaster.tsx shows them): a job that ended (an
 * upload, a download, an install, a helper or payload send), or a plain answer to something the
 * person asked for. Settings can turn the job messages off. The job ones are fed by the Activity
 * history (state/activity.ts).
 *
 * Four tones, each with its own time on screen: info 4 s, success 3 s, warn 6 s, critical stays
 * until closed. At most MAX_SHOWN show at once, the newest; older ones wait behind them until
 * a shown one goes. Jobs of one kind that end well while such a message is up are counted in it. Each message's time starts when it is made, so one that waited behind newer
 * ones still goes on time instead of showing up minutes later. Errors are not messages: they are said
 * where they happened and kept in the bell (state/notifications.ts); a job that failed is a warn.
 */
import { create } from "zustand";
import type { ActivityEntry, ActivityKind } from "../lib/activity";
import { onActivityFinished } from "./activity";
import { useSettings } from "./settings";

export type ToastTone = "info" | "success" | "warn" | "critical";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface Toast {
  id: number;
  tone: ToastTone;
  /** How long it stays once shown, in ms; null stays until closed. */
  duration: number | null;
  /** The job it is about; none for a plain message (`text`). */
  kind?: ActivityKind;
  label: string;
  /** How many jobs of this kind it stands for (`label` is the newest); none: one. */
  count?: number;
  /** A message of its own instead of "<job> finished" (rest mode after the jobs, say). */
  text?: string;
  /** What went wrong, for a failed job. */
  error?: string;
  errorKey?: string;
  /** A button under the message; pressing it also closes the message. */
  action?: ToastAction;
}

export type ToastInput = Omit<Toast, "id" | "duration"> & { duration?: number | null };

/** How long each tone stays on screen (null: until closed). */
export const TONE_DURATION: Record<ToastTone, number | null> = {
  info: 4000,
  success: 3000,
  warn: 6000,
  critical: null,
};

/** At most this many show at once; newer ones wait until one goes. */
export const MAX_SHOWN = 3;

/** The jobs that get a message; the quick ones (uninstall, saves) show their result where they
 *  were started. */
const TOAST_KINDS: ReadonlySet<ActivityKind> = new Set([
  "upload",
  "extract",
  "download",
  "install",
  "install_file",
  "link_list",
  "helper",
  "payload",
  // A reminder, or a task that ran at its time: said where the person is.
  "schedule",
]);

/** The message an ended entry gets, or null for none. */
export function toastFor(entry: ActivityEntry, enabled: boolean): ToastInput | null {
  if (!enabled || !TOAST_KINDS.has(entry.kind)) return null;
  if (entry.outcome !== "done" && entry.outcome !== "failed") return null;
  return {
    tone: entry.outcome === "done" ? "success" : "warn",
    kind: entry.kind,
    label: entry.label,
    error: entry.error,
    errorKey: entry.errorKey,
  };
}

/** The messages on screen now: the newest MAX_SHOWN; older ones wait. */
export function shownToasts<T>(toasts: readonly T[]): T[] {
  return toasts.slice(-MAX_SHOWN);
}

interface ToastsState {
  /** Every message not closed yet, oldest first: the last MAX_SHOWN show, older ones wait. */
  toasts: Toast[];
  push: (t: ToastInput) => number;
  dismiss: (id: number) => void;
  dismissAll: () => void;
}

let next = 1;

/** One timer per message with a time, started when it is pushed. */
const timers = new Map<number, ReturnType<typeof setTimeout>>();

function clearTimer(id: number) {
  const t = timers.get(id);
  if (t !== undefined) {
    clearTimeout(t);
    timers.delete(id);
  }
}

export const useToasts = create<ToastsState>((set, get) => {
  /** Starts the time of each message that has none yet. */
  const startShown = () => {
    for (const t of get().toasts) {
      if (t.duration === null || timers.has(t.id)) continue;
      const id = t.id;
      timers.set(
        id,
        setTimeout(() => get().dismiss(id), t.duration),
      );
    }
  };
  return {
    toasts: [],
    push: (t) => {
      // Several of one kind that end one after another (five files sent to a folder) are one message
      // with a number: stacked, they covered the list they were about.
      const same = t.kind && t.tone === "success" && !t.text ? get().toasts.find((x) => x.kind === t.kind && x.tone === "success" && !x.text) : undefined;
      if (same) {
        clearTimer(same.id);
        set({ toasts: get().toasts.map((x) => (x.id === same.id ? { ...x, label: t.label, count: (x.count ?? 1) + 1 } : x)) });
        startShown();
        return same.id;
      }
      const id = next++;
      const duration = t.duration === undefined ? TONE_DURATION[t.tone] : t.duration;
      set({ toasts: [...get().toasts, { ...t, id, duration }] });
      startShown();
      return id;
    },
    dismiss: (id) => {
      clearTimer(id);
      set({ toasts: get().toasts.filter((t) => t.id !== id) });
      startShown();
    },
    dismissAll: () => {
      for (const id of [...timers.keys()]) clearTimer(id);
      set({ toasts: [] });
    },
  };
});

/** A plain message, shown whatever the job-message setting says (it answers something the person
 *  asked for). */
export function pushNotice(tone: ToastTone, text: string, action?: ToastAction): number {
  return useToasts.getState().push({ tone, label: "", text, action });
}

onActivityFinished((entry) => {
  const t = toastFor(entry, useSettings.getState().toasts);
  if (t) useToasts.getState().push(t);
});
