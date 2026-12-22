/**
 * What the engine does on its own timers (automatic save backups, scheduled tasks), written to
 * Activity while the app runs: each backup pass that backed something up or failed, and each run
 * of a scheduled task, becomes an entry. A run from before the app opened is not repeated (the
 * last one seen is kept).
 */
import { getAutoBackup, listSchedules, type AutoBackupState, type ScheduledTask } from "../api/engine";
import { passWords } from "../lib/autoBackup";
import { actionKey, runWords } from "../lib/schedules";
import { plainText } from "../lib/errorText";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useActivity } from "./activity";
import { tr } from "./lang";

const POLL_MS = 30_000;
const SEEN_KEY = "ps4upload.autoBackupSeen.v1";
const TASKS_SEEN_KEY = "ps4upload.schedulesSeen.v1";

function seen(key = SEEN_KEY): Record<string, number> {
  try {
    const v: unknown = JSON.parse(safeGetItem(key) ?? "{}");
    return v && typeof v === "object" ? (v as Record<string, number>) : {};
  } catch {
    return {};
  }
}

/** The games each PS4's last pass could not back up: said once, not with every pass. */
const failing = new Map<string, string>();

/** New passes since the last look, as Activity entries. Exported for tests. */
export function notePasses(state: AutoBackupState, before: Record<string, number>, first: boolean): Record<string, number> {
  const after = { ...before };
  for (const c of state.consoles) {
    const last = c.last;
    if (!last) continue;
    const was = before[c.addr];
    after[c.addr] = last.atMs;
    // The first look after the app opened only learns where things are.
    if (was === undefined && first) continue;
    if (was !== undefined && last.atMs <= was) continue;
    const failed = last.waiting
      .filter((w) => w.why !== "game_open")
      .map((w) => `${w.titleId}:${w.why}`)
      .sort()
      .join(",");
    const news = failed !== "" && failed !== failing.get(c.addr);
    if (!last.error) failing.set(c.addr, failed);
    if (!last.error && !news && last.backedUp.length === 0) continue;
    const { start, finish } = useActivity.getState();
    const id = start("save_backup", tr("auto_backup_activity"), { addr: c.addr });
    const words = passWords(last)
      .map((w) => plainText(tr, w))
      .join("\n");
    if (last.error || news) finish(id, "failed", { error: words });
    else finish(id, "done", { detail: words });
  }
  return after;
}

/** New runs of scheduled tasks since the last look, as Activity entries. Exported for tests. */
export function noteRuns(tasks: ScheduledTask[], before: Record<string, number>, first: boolean): Record<string, number> {
  const after: Record<string, number> = {};
  for (const t of tasks) {
    const last = t.last;
    if (!last) continue;
    const was = before[t.id];
    after[t.id] = last.atMs;
    if (was === undefined && first) continue;
    if (was !== undefined && last.atMs <= was) continue;
    const { start, finish } = useActivity.getState();
    const id = start("schedule", t.action === "reminder" ? t.label : tr(actionKey(t.action)), {
      addr: t.addr,
    });
    const words = plainText(tr, runWords(t.action, t.label, last));
    if (last.ok) finish(id, "done", { detail: words });
    else finish(id, "failed", { error: words });
  }
  return after;
}

let started = false;

/** Looks at the engine's timers every 30 s while the app runs (called once at start). */
export function startEngineTimersWatch(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  let first = true;
  const loop = async () => {
    try {
      const state = await getAutoBackup({ quiet: true });
      safeSetItem(SEEN_KEY, JSON.stringify(notePasses(state, seen(), first)));
      const tasks = await listSchedules({ quiet: true });
      safeSetItem(TASKS_SEEN_KEY, JSON.stringify(noteRuns(tasks, seen(TASKS_SEEN_KEY), first)));
      first = false;
    } catch {
      // The engine is not there yet; try again later.
    }
    setTimeout(() => void loop(), POLL_MS);
  };
  void loop();
}
