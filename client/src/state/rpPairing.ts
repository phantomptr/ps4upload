// Each PS4's Remote Play pairing, as the engine last said: paired or not, and as which users
// (lib/rpUsers.ts). One copy for every place that shows it (Play, Set up, Home, a game's page), so
// pairing in one ticks it in all.

import { useEffect } from "react";
import { create } from "zustand";

import { rpChooseUser, rpForget, rpStatus, type RpStatus, type RpUser } from "../api/remotePlay";
import { chosenRpUser, rpUserName } from "../lib/rpUsers";
import type { RpTarget } from "./remotePlay";

interface PairingState {
  /** The last status read, by the PS4's address. */
  byAddr: Record<string, RpStatus>;
  /** Why the last read failed; cleared by one that works. */
  errors: Record<string, unknown>;
  /** Reads a PS4's status again. Never throws: what went wrong is in `errors`. */
  refresh: (addr: string) => Promise<void>;
  /** Start, Wake and Wake & sign in as this user from now on. */
  choose: (addr: string, id: string) => Promise<void>;
  /** Forget one user's pairing, or the PS4's every one. */
  forget: (addr: string, id?: string) => Promise<void>;
}

/** The newest read of each PS4: an older answer that lands after it is dropped. */
const reads = new Map<string, number>();

export const useRpPairingStore = create<PairingState>((set, get) => ({
  byAddr: {},
  errors: {},
  async refresh(addr) {
    const mine = (reads.get(addr) ?? 0) + 1;
    reads.set(addr, mine);
    try {
      const s = await rpStatus(addr, { quiet: true });
      if (reads.get(addr) !== mine) return;
      const { [addr]: _gone, ...errors } = get().errors;
      void _gone;
      set((st) => ({ byAddr: { ...st.byAddr, [addr]: s }, errors }));
    } catch (e) {
      if (reads.get(addr) === mine) set((st) => ({ errors: { ...st.errors, [addr]: e } }));
    }
  },
  async choose(addr, id) {
    // Shown at once; the engine's answer (or a read after its refusal) settles it.
    const was = get().byAddr[addr];
    if (was) set((st) => ({ byAddr: { ...st.byAddr, [addr]: { ...was, users: was.users.map((u) => ({ ...u, chosen: u.id === id })) } } }));
    try {
      await rpChooseUser(addr, id);
    } finally {
      await get().refresh(addr);
    }
  },
  async forget(addr, id) {
    try {
      await rpForget(addr, id);
    } finally {
      await get().refresh(addr);
    }
  },
}));

const NO_USERS: RpUser[] = [];

/** What a page shows of one PS4's pairing. */
export interface RpPairing {
  /** null until read. */
  paired: boolean | null;
  users: RpUser[];
  /** The one Start plays as. */
  chosen: RpUser | null;
  /** The engine pairs by itself (no number to type). */
  autoPair: boolean;
  nickname: string | null;
  error: unknown;
  refresh: () => Promise<void>;
}

/** One PS4's pairing, read when it shows (and again for another PS4). */
export function useRpPairing(addr: string | null | undefined): RpPairing {
  const status = useRpPairingStore((s) => (addr ? s.byAddr[addr] : undefined));
  const error = useRpPairingStore((s) => (addr ? s.errors[addr] : undefined));
  useEffect(() => {
    if (addr) void useRpPairingStore.getState().refresh(addr);
  }, [addr]);
  const users = status?.users ?? NO_USERS;
  return {
    paired: status ? status.registered : null,
    users,
    chosen: chosenRpUser(users),
    autoPair: status?.autoPair ?? false,
    nickname: status?.nickname ?? null,
    error: error ?? null,
    refresh: () => (addr ? useRpPairingStore.getState().refresh(addr) : Promise.resolve()),
  };
}

/** What a stream's start carries about its user: which pairing to play as, only where there are
 *  several (one engine, one choice: another window may have changed it since), and the name for
 *  the end message. */
export function streamUserTarget(addr: string): Pick<RpTarget, "user" | "userName"> {
  const users = useRpPairingStore.getState().byAddr[addr]?.users ?? NO_USERS;
  const u = chosenRpUser(users);
  const userName = rpUserName(u);
  return { ...(u && users.length > 1 ? { user: u.id } : {}), ...(userName ? { userName } : {}) };
}
