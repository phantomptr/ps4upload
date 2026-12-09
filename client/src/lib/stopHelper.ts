/**
 * "Stop helper": turn a PS4's helper off when you are done with it. Asks first, and refuses while
 * this app is doing something on that PS4 (an upload, an install, a backup...). Pure, with its
 * parts passed in (lib/stopHelper.test.ts).
 */
import type { ActivityEntry } from "./activity";

export type StopHelperOutcome =
  | { kind: "cancelled" }
  | { kind: "stopped" }
  | { kind: "busy" }
  | { kind: "failed"; error: unknown };

export interface StopHelperDeps {
  /** Asks the person; true to go on. */
  confirm: () => Promise<boolean>;
  /** Something of this app's is running on this PS4. */
  busy: (addr: string) => boolean;
  stop: (addr: string) => Promise<void>;
}

export async function stopHelperFlow(addr: string, deps: StopHelperDeps): Promise<StopHelperOutcome> {
  const target = addr.trim();
  if (!target) return { kind: "cancelled" };
  if (!(await deps.confirm())) return { kind: "cancelled" };
  // Checked after the question too: something may have started while it was open.
  if (deps.busy(target)) return { kind: "busy" };
  try {
    await deps.stop(target);
    return { kind: "stopped" };
  } catch (error) {
    return { kind: "failed", error };
  }
}

/** Whether a running entry of the activity list is on this PS4. */
export function busyOn(entries: ActivityEntry[], addr: string): boolean {
  return entries.some((e) => e.endedAt === null && e.addr === addr);
}
