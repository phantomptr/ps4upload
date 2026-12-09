/**
 * The Processes screen's list: what is shown, in what order, and what a stop asks first. Pure
 * (lib/processes.test.ts).
 */
import type { Ps4Process } from "../api/engine";

export type ProcessSort = "name" | "memory" | "pid";

/** Games and payloads first by default; system processes only when asked for. */
export function visibleProcesses(
  all: Ps4Process[],
  opts: { showSystem: boolean; filter: string; sort: ProcessSort },
): Ps4Process[] {
  const needle = opts.filter.trim().toLowerCase();
  const shown = all.filter((p) => {
    if (!opts.showSystem && p.kind === "system" && !p.isSelf) return false;
    if (!needle) return true;
    return (
      p.name.toLowerCase().includes(needle) || p.titleId.toLowerCase().includes(needle) || String(p.pid) === needle
    );
  });
  const by: Record<ProcessSort, (a: Ps4Process, b: Ps4Process) => number> = {
    name: (a, b) => a.name.localeCompare(b.name) || a.pid - b.pid,
    memory: (a, b) => b.memoryMib - a.memoryMib || a.pid - b.pid,
    pid: (a, b) => a.pid - b.pid,
  };
  return [...shown].sort(by[opts.sort]);
}

/** The i18n key of the reason a process cannot be stopped, or null when it can: only games, apps
 *  and homebrew payloads can (the helper refuses everything else too). */
export function guardKey(p: Ps4Process): string | null {
  if (p.isSelf || p.protected === "helper") return "proc_guard_helper";
  if (p.protected === "kernel") return "proc_guard_kernel";
  if (p.protected === "system" || p.kind === "system") return "proc_guard_core";
  return null;
}

/** The warning a stop shows before it asks (only games, apps and payloads are ever stopped). */
export function stopWarningKey(p: Ps4Process): string {
  return p.kind === "app" ? "proc_stop_warn_app" : "proc_stop_warn_payload";
}

/** How a stop ended: stopped, already gone (what was asked for), or failed with its error. */
export type StopOutcome = { kind: "stopped" } | { kind: "gone" } | { kind: "failed"; error: unknown };

/**
 * Stops a process, then reloads the list, and only then answers how the stop went. The list's
 * reload clears its own error; an outcome applied after it is the last word, so a failed stop
 * stays on screen.
 */
export async function stopThenReload(
  kill: () => Promise<unknown>,
  reload: () => Promise<unknown>,
  isGone: (e: unknown) => boolean,
): Promise<StopOutcome> {
  let outcome: StopOutcome;
  try {
    await kill();
    outcome = { kind: "stopped" };
  } catch (e) {
    outcome = isGone(e) ? { kind: "gone" } : { kind: "failed", error: e };
  }
  try {
    await reload();
  } catch {
    // The reload shows its own error.
  }
  return outcome;
}
