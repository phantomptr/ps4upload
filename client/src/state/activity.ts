/**
 * The Activity history every screen writes to (lib/activity.ts holds the pure parts): a screen
 * `start`s an entry when it begins a job and `finish`es it when the job ends, or wraps the job in
 * `track`. Engine uploads (Files, a save restore) are followed here by `followTransfers`, jobs on the
 * PS4 (a copy, a move, an unzip) by `followJob` and a copy of a whole PS4 by `followConsoleBackup`,
 * so their entries end even when the screen that started them is closed: a hidden screen runs no
 * effects, and an entry that never ends keeps this device and the PS4 awake. Kept in localStorage.
 */
import { create } from "zustand";
import {
  cancelConsoleBackup,
  cancelJob,
  cancelTransfer,
  consoleBackupStatus,
  EngineError,
  listTransfers,
  pathGone,
  waitForJob,
  type ConsoleBackupStatus,
} from "../api/engine";
import {
  addEntry,
  loadEntries,
  transfersOutcome,
  type ActivityEntry,
  type ActivityKind,
  type ActivityOutcome,
  type Ps4JobRef,
} from "../lib/activity";
import { engineWords, explainError, plainText } from "../lib/errorText";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { tr } from "./lang";

const STORAGE_KEY = "ps4upload.activity.v1";
const POLL_MS = 1500;
/** While every followed upload is paused: they wait for a person. */
const PAUSED_POLL_MS = 15_000;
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
  update: (id: string, patch: Partial<Pick<ActivityEntry, "label" | "bytes" | "totalBytes" | "detail">>) => void;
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

const rawWords = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** An error for the history: in the app's language where we know it, with its own words as details. */
export function errorWords(e: unknown): string {
  const p = explainError(e);
  return p.key === "err_request_failed" ? rawWords(e) : plainText(tr, p);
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
/** Asked for a look while one was under way: that one may have read the list just before. */
let lookAgain = false;

/** Looks at the followed uploads now instead of at the next turn. */
export function pollActivityNow(): void {
  lookAgain = true;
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
    for (const t of transferIds) void cancelTransfer(t).then(pollActivityNow, () => {});
  });
  pollActivityNow();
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
      let paused = false;
      lookAgain = false;
      try {
        const items = await listTransfers({ quiet: true });
        failures = 0;
        paused = true;
        const { update, finish } = useActivity.getState();
        for (const [id, ids] of [...followed]) {
          const r = transfersOutcome(ids, items);
          if (r.outcome === "running") {
            if (!r.paused) paused = false;
            update(id, { bytes: r.bytes, totalBytes: r.totalBytes });
          } else {
            followed.delete(id);
            finish(id, r.outcome, { bytes: r.bytes, totalBytes: r.totalBytes, ...(r.outcome === "failed" ? { error: engineWords(tr, r.reason, r.error) } : {}) });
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
          setTimeout(r, paused && !lookAgain ? PAUSED_POLL_MS : POLL_MS);
        });
        wake = null;
      }
    }
  } finally {
    polling = false;
  }
}

/** Keeps what a running entry follows with it, so a reload of the page follows it again. */
function keepWith(id: string, patch: Pick<ActivityEntry, "job"> | Pick<ActivityEntry, "backup">): void {
  const entries = useActivity
    .getState()
    .entries.map((e) => (e.id === id && e.outcome === "running" ? { ...e, ...patch } : e));
  persist(entries);
  useActivity.setState({ entries });
}

// ------------------------------------------------------------- jobs on the PS4

const JOB_POLL_MS = 700;

/** How far a followed job on the PS4 is and, once it is over, how it ended. */
export interface Ps4JobLook {
  done: number;
  total: number;
  end?: { outcome: "done" | "failed" | "stopped"; error?: string; errorKey?: string };
}

/** By entry id, for the screen that started the job (Files): it only shows this. */
export const usePs4Jobs = create<{ byAct: Record<string, Ps4JobLook> }>(() => ({ byAct: {} }));

/** What the PS4 no longer lists: only a move's own two paths can say that it was finished. */
async function endUnlisted(job: Ps4JobRef): Promise<NonNullable<Ps4JobLook["end"]>> {
  if (job.move) {
    try {
      if ((await pathGone(job.addr, job.move.from)) && !(await pathGone(job.addr, job.move.to))) return { outcome: "done" };
    } catch {
      // The PS4 doesn't say.
    }
  }
  return { outcome: "failed", errorKey: "err_job_unknown" };
}

/** Follows a job on the PS4 to its end, with a Stop that cancels it there. */
export async function followJob(id: string, job: Ps4JobRef): Promise<void> {
  const put = (p: Partial<Ps4JobLook>) =>
    usePs4Jobs.setState((s) => ({ byAct: { ...s.byAct, [id]: { ...(s.byAct[id] ?? { done: 0, total: 0 }), ...p } } }));
  put({ done: 0, total: 0 });
  keepWith(id, { job });
  setStopper(id, () => void cancelJob(job.addr, job.id).catch(() => {}));
  let end: NonNullable<Ps4JobLook["end"]>;
  let bytes: EndExtras = {};
  try {
    const last = await waitForJob(job.addr, job.id, {
      pollMs: JOB_POLL_MS,
      onLook: (j) => {
        bytes = { bytes: j.done, totalBytes: j.total };
        put({ done: j.done, total: j.total });
        useActivity.getState().update(id, bytes);
      },
    });
    if (last === "gone") end = await endUnlisted(job);
    else if (last.state === "done") end = { outcome: "done" };
    else if (last.state === "cancelled" || last.error === "cancelled") end = { outcome: "stopped" };
    else end = { outcome: "failed", error: last.error };
  } catch (e) {
    end = { outcome: "failed", error: rawWords(e) };
  }
  const { outcome, ...why } = end;
  // `end` keeps the raw text: the screen that shows it puts it in its own sentence.
  const words = why.error ? { error: engineWords(tr, undefined, why.error) } : {};
  useActivity.getState().finish(id, outcome, { ...bytes, ...why, ...words });
  put({ end });
}

// ------------------------------------------------------------- a copy of a whole PS4

const BACKUP_POLL_MS = 1000;

/** By entry id, for the screen that shows it. */
export const useConsoleBackups = create<{ byAct: Record<string, ConsoleBackupStatus> }>(() => ({ byAct: {} }));

/** Follows the engine's copy of a whole PS4 (`first`: what starting it answered) to its end. */
export async function followConsoleBackup(id: string, backup: string, first?: ConsoleBackupStatus): Promise<void> {
  keepWith(id, { backup });
  setStopper(id, () => void cancelConsoleBackup(backup).catch(() => {}));
  const put = (s: ConsoleBackupStatus) => useConsoleBackups.setState((x) => ({ byAct: { ...x.byAct, [id]: s } }));
  const { finish } = useActivity.getState();
  let s = first;
  let failures = 0;
  for (;;) {
    if (s) {
      put(s);
      if (s.state === "done") return finish(id, "done", { bytes: s.bytes, totalBytes: s.bytes });
      if (s.state === "cancelled") return finish(id, "stopped");
      if (s.state === "failed") return finish(id, "failed", { error: engineWords(tr, undefined, s.error) });
    }
    await new Promise<void>((r) => setTimeout(r, BACKUP_POLL_MS));
    try {
      s = await consoleBackupStatus(backup, { quiet: true });
      failures = 0;
    } catch (e) {
      // The engine started again meanwhile: the backup ended with the one that ran it. Any other
      // missed answer is asked again.
      const forgotten = e instanceof EngineError && e.status === 404;
      if (!forgotten && ++failures < MAX_POLL_FAILURES) continue;
      if (s) put({ ...s, state: "failed", error: rawWords(e) });
      return finish(id, "failed", forgotten ? { error: errorWords(e) } : { errorKey: "activity_lost_engine" });
    }
  }
}

// Entries still running from before a reload follow their work again.
for (const e of useActivity.getState().entries) {
  if (e.outcome !== "running") continue;
  if (e.transfers?.length) followTransfers(e.id, e.transfers);
  else if (e.job) void followJob(e.id, e.job);
  else if (e.backup) void followConsoleBackup(e.id, e.backup);
}
