/**
 * "Look for it": a saved PS4 that does not answer is looked for on the network, now, because
 * somebody pressed. What it finds: the PS4 itself where it was, the same PS4 (by its ID) at another
 * address, one PS4 nobody saved that may be it, or nothing. Nothing is sent to a PS4.
 */
import { findMovedConsole, hostIdOf } from "../lib/movedConsole";
import type { FoundConsole } from "../api/engine";
import { useConsolesStore } from "./consoles";
import { recheckSoon } from "./consoleStatus";
import { scanForConsoles, useDiscoverStore } from "./discover";

export type LookResult =
  | { kind: "there"; resting: boolean }
  /** The same PS4, by its ID, answers at `to`. */
  | { kind: "moved"; to: string }
  /** Its ID is not known, and one PS4 that is not on the list answers at `to`. */
  | { kind: "maybe"; to: string }
  | { kind: "none" };

/** What a look found for the PS4 at `addr`. Pure, for its test. */
export function lookResult(addr: string, hostId: string | undefined, found: readonly FoundConsole[], saved: readonly string[]): LookResult {
  const there = found.find((f) => f.addr === addr);
  if (there) return { kind: "there", resting: there.resting === true };
  const to = findMovedConsole(addr, hostId, found, saved);
  if (to) return { kind: "moved", to };
  const others = found.filter((f) => !saved.includes(f.addr));
  // Two PS4s are never told apart by a guess: only asked about, and only when its ID is not known.
  return !hostId && others.length === 1 ? { kind: "maybe", to: others[0].addr } : { kind: "none" };
}

export async function lookForConsole(addr: string): Promise<LookResult> {
  // The ID as it was before: the look itself may learn another PS4's.
  const hostId = hostIdOf(addr);
  await scanForConsoles();
  const { found, error } = useDiscoverStore.getState();
  if (error) throw error;
  const r = lookResult(
    addr,
    hostId,
    found ?? [],
    useConsolesStore.getState().consoles.map((c) => c.addr),
  );
  if (r.kind === "there") recheckSoon(addr);
  return r;
}
