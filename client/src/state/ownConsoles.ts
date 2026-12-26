/**
 * The PS4s only this person uses (Settings › This PS4). Every device that uses a PS4 can read what
 * the apps keep on it, so the list of PS4s and the settings go onto one, and are taken from one,
 * only where this is on (lib/meshShare, lib/settingsBackup). A friend's PS4 gets nothing.
 *
 * Off until it is turned on here, for each PS4 and on each device: it is never shared, backed up
 * or restored, so nothing but a press here can turn it on.
 */
import { create } from "zustand";
import { hostIdOf } from "../lib/movedConsole";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

export const OWN_CONSOLES_KEY = "ps4upload.own_consoles.v1";

/** Address → the ID the PS4 there had when it was turned on ("" when it was not known). */
type Own = Record<string, string>;

function load(): Own {
  try {
    const v: unknown = JSON.parse(safeGetItem(OWN_CONSOLES_KEY) ?? "null");
    if (!v || typeof v !== "object" || Array.isArray(v)) return {};
    return Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => typeof e[1] === "string"));
  } catch {
    return {};
  }
}

interface State {
  own: Own;
  set: (addr: string, on: boolean) => void;
  /** The same PS4 answers at a new address. One whose ID was never known may be another: it is
   *  turned on again by the person. */
  move: (from: string, to: string) => void;
  /** Notes the ID of each PS4 that was turned on before its ID was known. */
  learnIds: () => void;
}

export const useOwnConsoles = create<State>((set, get) => {
  const keep = (own: Own) => {
    safeSetItem(OWN_CONSOLES_KEY, JSON.stringify(own));
    set({ own });
  };
  return {
    own: load(),
    set: (addr, on) => {
      const { [addr]: _was, ...rest } = get().own;
      keep(on ? { ...rest, [addr]: hostIdOf(addr) ?? "" } : rest);
    },
    move: (from, to) => {
      const { [from]: was, ...rest } = get().own;
      if (was !== undefined && from !== to) keep(was ? { ...rest, [to]: was } : rest);
    },
    learnIds: () => {
      const { own } = get();
      const known = Object.entries(own).flatMap(([addr, id]) => (id ? [] : [[addr, hostIdOf(addr) ?? ""] as const])).filter(([, id]) => id);
      if (known.length) keep({ ...own, ...Object.fromEntries(known) });
    },
  };
});

/** Whether `own` says so of the PS4 at `addr`. Another PS4 that answers at that address now (the
 *  router gave it away) is not the one it was turned on for. */
export function ownIn(own: Own, addr: string | null | undefined): boolean {
  if (!addr || own[addr] === undefined) return false;
  const id = hostIdOf(addr);
  return !own[addr] || !id || own[addr] === id;
}

export const isOwnConsole = (addr: string | null | undefined) => ownIn(useOwnConsoles.getState().own, addr);
