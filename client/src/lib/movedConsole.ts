// A saved PS4 that answers at a new address (the router gave it another one). Each PS4 says its
// own ID when it is looked for on the network (the "host-id" of its answer, from its network
// card), so the app remembers which ID each saved address had. When the PS4 on show stops
// answering, a look on the network finds whether the same ID now answers somewhere else, and the
// shell offers to switch to it (layout/MovedConsoleBanner).

import type { FoundConsole } from "../api/engine";
import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.console_ids.v1";
/** How long after a look a PS4 that is still down is looked for again. */
export const LOOK_EVERY_MS = 3 * 60_000;

type Ids = Record<string, string>;

function load(): Ids {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Ids) : {};
  } catch {
    return {};
  }
}

/** The ID a saved address had when it was last found, or undefined. */
export function hostIdOf(addr: string): string | undefined {
  return load()[addr];
}

/** Remembers the ID of every found PS4 that is saved (`saved` addresses), so a later move can be
 *  told from another PS4. Nothing is kept about PS4s that are not saved. */
export function rememberHostIds(found: readonly FoundConsole[], saved: readonly string[]): void {
  const ids = load();
  let changed = false;
  for (const f of found) {
    if (!f.hostId || !saved.includes(f.addr) || ids[f.addr] === f.hostId) continue;
    ids[f.addr] = f.hostId;
    changed = true;
  }
  for (const addr of Object.keys(ids)) {
    if (!saved.includes(addr)) {
      delete ids[addr];
      changed = true;
    }
  }
  if (changed) safeSetItem(KEY, JSON.stringify(ids));
}

/** Moves a remembered ID along with its PS4 (after Switch). */
export function moveHostId(from: string, to: string): void {
  const ids = load();
  if (!ids[from]) return;
  ids[to] = ids[from];
  delete ids[from];
  safeSetItem(KEY, JSON.stringify(ids));
}

/** Where the PS4 that was at `from` (with ID `hostId`) answers now, or null: the same ID at
 *  another address that is not saved as another PS4. Nothing without a known ID: two PS4s are
 *  never told apart by their names. */
export function findMovedConsole(
  from: string,
  hostId: string | undefined,
  found: readonly FoundConsole[],
  saved: readonly string[],
): string | null {
  if (!hostId) return null;
  // Still answering where it was: not moved (its helper may just not run).
  if (found.some((f) => f.addr === from)) return null;
  const match = found.find((f) => f.hostId === hostId && f.addr !== from && !saved.includes(f.addr));
  return match?.addr ?? null;
}

/** The saved PS4 that `f` is, answering at a new address: the same ID, and nothing found any more
 *  where it was. Null for one that is not saved, or was never found before. */
export function savedElsewhere(f: FoundConsole, found: readonly FoundConsole[], saved: readonly string[]): string | null {
  if (!f.hostId || saved.includes(f.addr)) return null;
  return saved.find((a) => hostIdOf(a) === f.hostId && !found.some((x) => x.addr === a)) ?? null;
}

/** Whether to look for the PS4 now: it is down, and it was not looked for in the last few
 *  minutes. */
export function shouldLook(light: string, lastLookAt: number | undefined, now: number): boolean {
  if (light !== "down") return false;
  return lastLookAt === undefined || now - lastLookAt >= LOOK_EVERY_MS;
}
