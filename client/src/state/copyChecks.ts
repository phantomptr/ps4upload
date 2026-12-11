/**
 * Checks of the copies on this computer (the engine's /api/collection/check): started from the
 * Games grid or a game's page, asked about only while one is waiting or running.
 */
import { create } from "zustand";
import { cancelChecks, getChecks, startChecks, type CopyCheck } from "../api/collection";
import { errorText } from "../lib/errorText";
import { tr } from "./lang";
import { pushNotice } from "./toasts";

const POLL_MS = 1000;
const RETRY_AFTER_ERROR_MS = 5000;

export const useCopyChecks = create<{ byPath: Record<string, CopyCheck> }>(() => ({ byPath: {} }));

let timer: ReturnType<typeof setTimeout> | null = null;

const active = (c: CopyCheck) => c.state === "queued" || c.state === "running";

function again(ms: number) {
  if (timer || !Object.values(useCopyChecks.getState().byPath).some(active)) return;
  timer = setTimeout(() => {
    timer = null;
    void refreshCopyChecks();
  }, ms);
}

function put(checks: CopyCheck[]) {
  useCopyChecks.setState({ byPath: Object.fromEntries(checks.map((c) => [c.path, c])) });
  again(POLL_MS);
}

export async function refreshCopyChecks(): Promise<void> {
  try {
    put(await getChecks({ quiet: true }));
  } catch {
    // One that was running may still be: keep looking.
    again(RETRY_AFTER_ERROR_MS);
  }
}

/** Checks these copies, one after another on the engine's computer. False: it was refused. */
export async function startCopyChecks(paths: string[]): Promise<boolean> {
  if (paths.length === 0) return false;
  try {
    put(await startChecks(paths));
    return true;
  } catch (e) {
    pushNotice("critical", errorText(tr, e));
    return false;
  }
}

/** Stops one copy's check, or every check. */
export async function cancelCopyChecks(path?: string): Promise<void> {
  try {
    put(await cancelChecks(path, { quiet: true }));
  } catch (e) {
    pushNotice("critical", errorText(tr, e));
  }
}

export function useCopyCheck(path: string): CopyCheck | undefined {
  return useCopyChecks((s) => s.byPath[path]);
}

/** Percent through a running check, or null when its size is not known yet. Never 100: one that
 *  still runs has something left to do. */
export function checkPercent(c: Pick<CopyCheck, "bytesDone" | "bytesTotal">): number | null {
  if (!c.bytesTotal) return null;
  return Math.min(99, Math.floor((c.bytesDone / c.bytesTotal) * 100));
}
