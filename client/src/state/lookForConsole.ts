/**
 * "Look for it": a saved PS4 that does not answer is looked for on the network, now, because
 * somebody pressed. What it finds: the PS4 itself where it was, the same PS4 (by its ID) at another
 * address, one PS4 nobody saved that may be it, or nothing. Nothing is sent to a PS4.
 */
import { findMovedConsole, hostIdOf } from "../lib/movedConsole";
import { getNetWay, type FoundConsole, type NetWay } from "../api/engine";
import { hostOf } from "../lib/addr";
import { useConsolesStore } from "./consoles";
import { recheckSoon } from "./consoleStatus";
import { scanForConsoles, useDiscoverStore } from "./discover";

export type LookResult =
  | { kind: "there"; resting: boolean }
  /** The same PS4, by its ID, answers at `to`. */
  | { kind: "moved"; to: string }
  /** Its ID is not known, and one PS4 that is not on the list answers at `to`. */
  | { kind: "maybe"; to: string }
  /** `why`: the one thing on this device's side that explains it, when there is one. */
  | { kind: "none"; why?: Why };

/** What keeps this device from a PS4 that nothing found: words and what goes in them. */
export type Why = { key: "why_vpn"; params: { name: string } } | { key: "why_other_network"; params: { ps4: string; own: string } };

/** The reason this device's way to `addr` gives, or undefined. Only what is known is said. */
export function whyNotFound(addr: string, way: NetWay): Why | undefined {
  if (way.vpn) return { key: "why_vpn", params: { name: way.vpn } };
  if (way.sameNetwork === false && way.own) return { key: "why_other_network", params: { ps4: hostOf(addr), own: way.own } };
  return undefined;
}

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
  if (r.kind !== "none") return r;
  // An older engine does not know the way: then it was not found, and that is all.
  const way = await getNetWay(addr).catch(() => null);
  return way ? { ...r, why: whyNotFound(addr, way) } : r;
}
