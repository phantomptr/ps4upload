/**
 * The Activity history every screen writes to (lib/activity.ts holds the pure parts): a screen
 * `start`s an entry when it begins a job and `finish`es it when the job ends, or wraps the job in
 * `track`. Engine uploads (Files, a save restore) are followed here by `followTransfers`, so their
 * entries end even when the screen that started them is closed. Kept in localStorage.
 */
import { create } from "zustand";
import { cancelTransfer, listTransfers } from "../api/engine";
import {
  addEntry,
  loadEntries,
  transfersOutcome,
  type ActivityEntry,
  type ActivityKind,
  type ActivityOutcome,
} from "../lib/activity";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const STORAGE_KEY = "ps4upload.activity.v1";
const POLL_MS = 1500;
/** Failed checks in a row (about 3 minutes) before a followed upload counts as lost. */
const MAX_POLL_FAILURES = 120;

type Extras = Partial<Pick<ActivityEntry, "detail" | "addr" | "fromAddr" | "bytes" | "totalBytes" | "transfers" | "queueItem" | "engineRun">>;
type EndExtras = Partial<Pick<ActivityEntry, "error" | "errorKey" | "bytes" | "totalBytes" | "detail">>;

/** Told about every entry that ends (state/toasts.ts turns some into a message). */
type FinishListener = (entry: ActivityEntry) => void;
const finishListeners = new Set<FinishListener>();
export function onActivityFinished(fn: FinishListener): () => void {
  finishListeners.add(fn);
  return () => finishListeners.delete(fn);
}

interface ActivityState {
  entries: ActivityEntry[];
  /** Running entries that have a Stop. */
  stoppable: Record<string, true>;
  start: (kind: ActivityKind, label: string, extras?: Extras) => string;
  /** Progress of a running entry (kept in memory; written with the next start or end). */
  update: (id: string, patch: Partial<Pick<ActivityEntry, "bytes" | "totalBytes" | "detail">>) => void;
  finish: (id: string, outcome: Exclude<ActivityOutcome, "running">, extras?: EndExtras) => void;
  /** Takes an entry off the list, without an end of its own. */
  drop: (id: string) => void;
  /** Removes finished entries (only those `which` picks, when given). Running ones stay. */
  clear: (which?: (e: ActivityEntry) => boolean) => void;
  /** Takes the running entries off the list. Their jobs go on. */
  clearRunning: () => void;
}

function persist(entries: ActivityEntry[]) {
  safeSetItem(STORAGE_KEY, JSON.stringify(entries));
}

let seq = 0;
const newId = () => `${Date.now().toString(36)}-${(seq++).toString(36)}`;

/** What Stop does, per running entry. */
const stoppers = new Map<string, () => void>();

export const useActivity = create<ActivityState>((set, get) => ({
  entries: loadEntries(safeGetItem(STORAGE_KEY), Date.now()),
  stoppable: {},
  start: (kind, label, extras) => {
    const entry: ActivityEntry = {
      id: newId(),
      kind,
      label,
      ...extras,
      startedAt: Date.now(),
      endedAt: null,
      outcome: "running",
    };
    const entries = addEntry(get().entries, entry);
    persist(entries);
    set({ entries });
    return entry.id;
  },
  update: (id, patch) =>
    set((s) => ({
      entries: s.entries.map((e) => (e.id === id && e.outcome === "running" ? { ...e, ...patch } : e)),
    })),
  finish: (id, outcome, extras) => {
    const was = get().entries.find((e) => e.id === id);
    if (!was || was.outcome !== "running") return;
    const ended: ActivityEntry = { ...was, ...extras, outcome, endedAt: Date.now() };
    const entries = get().entries.map((e) => (e.id === id ? ended : e));
    stoppers.delete(id);
    const stoppable = { ...get().stoppable };
    delete stoppable[id];
    persist(entries);
    set({ entries, stoppable });
    for (const fn of finishListeners) {
      try {
        fn(ended);
      } catch {
        // A listener's failure is never the job's.
      }
    }
  },
  drop: (id) => {
    const entries = get().entries.filter((e) => e.id !== id);
    stoppers.delete(id);
    const stoppable = { ...get().stoppable };
    delete stoppable[id];
    persist(entries);
    set({ entries, stoppable });
  },
  clear: (which) => {
    const entries = get().entries.filter((e) => e.outcome === "running" || (which ? !which(e) : false));
    persist(entries);
    set({ entries });
  },
  clearRunning: () => {
    const entries = get().entries.filter((e) => e.outcome !== "running");
    persist(entries);
    stoppers.clear();
    set({ entries, stoppable: {} });
  },
}));

/** Gives a running entry a Stop button. */
export function setStopper(id: string, stop: () => void): void {
  stoppers.set(id, stop);
  useActivity.setState((s) => ({ stoppable: { ...s.stoppable, [id]: true } }));
}

/** Presses Stop on a running entry (the job ends it). */
export function stopActivity(id: string): void {
  stoppers.get(id)?.();
}

/** The error's own words, for the history. */
export function errorWords(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** Runs `job` as an entry: done when it returns, failed when it throws (and rethrows). */
export async function track<T>(
  kind: ActivityKind,
  label: string,
  extras: Extras,
  job: () => Promise<T>,
): Promise<T> {
  const { start, finish } = useActivity.getState();
  const id = start(kind, label, extras);
  try {
    const out = await job();
    finish(id, "done");
    return out;
  } catch (e) {
    finish(id, "failed", { error: errorWords(e) });
    throw e;
  }
}

// ------------------------------------------------------------- engine uploads

/** Entry id → the engine uploads it waits for. */
const followed = new Map<string, string[]>();
let polling = false;
let wake: (() => void) | null = null;

/** Looks at the followed uploads now instead of at the next turn. */
export function pollActivityNow(): void {
  wake?.();
}

/** Ends the entry when all of these engine uploads have ended (done when every one is done),
 *  with a Stop that cancels them. */
export function followTransfers(id: string, transferIds: string[]): void {
  if (transferIds.length === 0) {
    useActivity.getState().finish(id, "done");
    return;
  }
  followed.set(id, transferIds);
  // Kept with the entry, so a reload of the page follows them again.
  const entries = useActivity
    .getState()
    .entries.map((e) => (e.id === id && e.outcome === "running" ? { ...e, transfers: transferIds } : e));
  persist(entries);
  useActivity.setState({ entries });
  setStopper(id, () => {
    for (const t of transferIds) void cancelTransfer(t).catch(() => {});
  });
  void pollLoop();
}

/** Whether an open entry already follows this engine upload. */
export function isFollowed(transferId: string): boolean {
  for (const ids of followed.values()) if (ids.includes(transferId)) return true;
  return false;
}

async function pollLoop(): Promise<void> {
  if (polling) return;
  polling = true;
  let failures = 0;
  try {
    while (followed.size > 0) {
      try {
        const items = await listTransfers({ quiet: true });
        failures = 0;
        const { update, finish } = useActivity.getState();
        for (const [id, ids] of [...followed]) {
          const r = transfersOutcome(ids, items);
          if (r.outcome === "running") {
            update(id, { bytes: r.bytes, totalBytes: r.totalBytes });
          } else {
            followed.delete(id);
            finish(id, r.outcome, { bytes: r.bytes, totalBytes: r.totalBytes, error: r.error });
          }
        }
      } catch {
        if (++failures >= MAX_POLL_FAILURES) {
          for (const id of [...followed.keys()]) {
            followed.delete(id);
            useActivity.getState().finish(id, "failed", { errorKey: "activity_lost_engine" });
          }
        }
      }
      if (followed.size > 0) {
        await new Promise<void>((r) => {
          wake = r;
          setTimeout(r, POLL_MS);
        });
        wake = null;
      }
    }
  } finally {
    polling = false;
  }
}

// Entries still running from before a reload follow their uploads again.
for (const e of useActivity.getState().entries) {
  if (e.outcome === "running" && e.transfers?.length) followTransfers(e.id, e.transfers);
}
