// What the Play setup checklist can't read from the console (screens/Play/setup): the user's
// ticks for Remote Play and the rest-mode settings, whether a picture ever came through, and a
// pairing the PS4 no longer recognised, per console; and whether Home shows its Play card. Kept on
// this device.

import { create } from "zustand";

import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useRemotePlayStore } from "./remotePlay";

const KEY = "ps4upload.play_setup.v1";

/** The tick of 0.0.12 and before ("Remote Play is on"), read once. */
const OLD_ON_KEY = "ps4upload.rpEnabledByHand";

interface Marks {
  /** Remote Play is turned on in the PS4's settings, ticked by hand. */
  on: Record<string, true>;
  rest: Record<string, true>;
  played: Record<string, true>;
  /** A pairing the PS4 said it no longer recognises, per console: the engine's id for it (a
   *  fingerprint of its key, never the key). A new pairing has another, so it is not stale. */
  stale: Record<string, string>;
  /** Home's Play card is hidden (Play › Set up shows it again). */
  homeHidden: boolean;
}

function load(): Marks {
  try {
    const raw = safeGetItem(KEY);
    const v = JSON.parse(raw ?? "{}") as Partial<Marks>;
    const on: unknown = raw === null ? JSON.parse(safeGetItem(OLD_ON_KEY) ?? "{}") : v.on;
    const ticks = (o: unknown): Record<string, true> =>
      Object.fromEntries(
        Object.entries(o && typeof o === "object" ? o : {}).filter(([k, x]) => k && x === true),
      ) as Record<string, true>;
    const stale = Object.fromEntries(
      Object.entries(v.stale && typeof v.stale === "object" ? v.stale : {}).filter(
        ([k, x]) => k && typeof x === "string" && x,
      ),
    ) as Record<string, string>;
    return { on: ticks(on), rest: ticks(v.rest), played: ticks(v.played), stale, homeHidden: v.homeHidden === true };
  } catch {
    return { on: {}, rest: {}, played: {}, stale: {}, homeHidden: false };
  }
}

/** The console's pairing (its id) is the one the PS4 said it no longer knows. */
export function pairingStale(
  stale: Record<string, string>,
  host: string,
  pairing: string | null | undefined,
): boolean {
  const h = host.trim();
  return !!h && !!pairing && stale[h] === pairing;
}

interface State extends Marks {
  setOn: (host: string, on: boolean) => void;
  setRest: (host: string, on: boolean) => void;
  setPlayed: (host: string) => void;
  /** The PS4 no longer recognises this pairing: Set up asks to pair again. Keys are kept. */
  markPairingStale: (host: string, pairing: string) => void;
  setHomeHidden: (hidden: boolean) => void;
}

export const usePlaySetupMarks = create<State>((set, get) => {
  const save = (m: Marks) =>
    safeSetItem(
      KEY,
      JSON.stringify({ on: m.on, rest: m.rest, played: m.played, stale: m.stale, homeHidden: m.homeHidden }),
    );
  return {
    ...load(),
    setOn(host, v) {
      const h = host.trim();
      if (!h) return;
      const on = { ...get().on };
      if (v) on[h] = true;
      else delete on[h];
      set({ on });
      save({ ...get(), on });
    },
    setRest(host, on) {
      const h = host.trim();
      if (!h) return;
      const rest = { ...get().rest };
      if (on) rest[h] = true;
      else delete rest[h];
      set({ rest });
      save({ ...get(), rest });
    },
    setPlayed(host) {
      const h = host.trim();
      if (!h || get().played[h]) return;
      const played = { ...get().played, [h]: true as const };
      set({ played });
      save({ ...get(), played });
    },
    markPairingStale(host, pairing) {
      const h = host.trim();
      if (!h || !pairing) return;
      const stale = { ...get().stale, [h]: pairing };
      set({ stale });
      save({ ...get(), stale });
    },
    setHomeHidden(homeHidden) {
      set({ homeHidden });
      save({ ...get(), homeHidden });
    },
  };
});

// The first picture from a console ticks its last step.
useRemotePlayStore.subscribe((s, prev) => {
  if (s.phase === "playing" && prev.phase !== "playing" && s.target?.host) {
    usePlaySetupMarks.getState().setPlayed(s.target.host);
  }
});
