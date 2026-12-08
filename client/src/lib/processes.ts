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

/** The i18n key of the reason a process cannot be stopped, or null when it can. */
export function guardKey(p: Ps4Process): string | null {
  if (p.isSelf || p.protected === "helper") return "proc_guard_helper";
  if (p.protected === "kernel") return "proc_guard_kernel";
  if (p.protected === "system_core") return "proc_guard_core";
  return null;
}

/** The warning a stop shows before it asks: stronger for a system process. */
export function stopWarningKey(p: Ps4Process): string {
  if (p.kind === "app") return "proc_stop_warn_app";
  if (p.kind === "payload") return "proc_stop_warn_payload";
  return "proc_stop_warn_system";
}
