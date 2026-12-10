/**
 * Being let in by a helper that runs but does not know this device yet (components/PairingDialog).
 * The dialog opens by itself when the PS4 on show is in that state, once per PS4 until the app
 * restarts, and from any Pair button. It tells four cases apart (the status' `why`): a code on
 * the TV, a helper that takes no new device, waiting for another device's Allow, and blocked.
 * A helper this app sends lets it in by itself.
 */
import { create } from "zustand";
import { getConsoleStatus, pairConsole, type NotPairedWhy } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { recheckSoon } from "./consoleStatus";
import { tr } from "./lang";

interface PairingState {
  /** The PS4 the dialog is about; null while it is closed. */
  addr: string | null;
  /** null while it is asked, and after an error. */
  why: NotPairedWhy | null;
  busy: boolean;
  error: string | null;
  /** The person said the TV shows no code: the explanation stays instead of the code field. */
  codeless: boolean;
  /** Closed by the person: not opened by itself again for these. */
  quiet: Record<string, true>;
  openFor: (addr: string) => Promise<void>;
  /** `openFor`, unless it is open or was closed for this PS4 before. */
  openByItself: (addr: string) => void;
  /** Asks the PS4 again. */
  retry: () => Promise<void>;
  confirm: (code: string) => Promise<void>;
  /** Asks every `gapMs` until this device is in, the dialog closes, or the answer changes. */
  wait: (tries?: number, gapMs?: number, sleep?: (ms: number) => Promise<void>) => Promise<void>;
  /** The TV shows no code after all: explain the helper that takes no new device. */
  noCode: () => void;
  dismiss: () => void;
}

/** Waiting to be allowed: every 4 s for 10 minutes, the time a PS4 keeps the question open. */
const WAIT_TRIES = 150;
const WAIT_GAP_MS = 4000;
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
/** The PS4s a wait runs for: one at a time each. */
const waiting = new Set<string>();

export const usePairing = create<PairingState>((set, get) => {
  /** Only the newest request counts: a late answer about another PS4 (or a closed dialog) does not. */
  let seq = 0;

  const load = async (addr: string, quietly = false) => {
    const mine = ++seq;
    if (!quietly) set({ busy: true, error: null });
    try {
      const s = await getConsoleStatus(addr, { quiet: true });
      if (mine !== seq || get().addr !== addr) return;
      if (s.helperUp && s.paired !== false) {
        logAction("paired");
        set({ addr: null, why: null, busy: false, error: null });
        recheckSoon(addr);
        return;
      }
      if (!s.helperUp) {
        if (!quietly) set({ busy: false, why: null, error: tr("helper_not_running") });
        return;
      }
      const why = s.why === "code" && get().codeless ? "closed" : (s.why ?? "code");
      set({ busy: false, why, ...(quietly ? {} : { error: null }) });
    } catch (e) {
      // While waiting, one read that failed is asked again.
      if (mine !== seq || get().addr !== addr || quietly) return;
      set({ busy: false, why: null, error: errorText(tr, e) });
    }
  };

  return {
    addr: null,
    why: null,
    busy: false,
    error: null,
    codeless: false,
    quiet: {},
    openFor: async (addr) => {
      set({ addr, codeless: false, why: null, error: null, busy: true });
      await load(addr);
    },
    openByItself: (addr) => {
      if (get().addr || get().quiet[addr]) return;
      void get().openFor(addr);
    },
    retry: async () => {
      const { addr } = get();
      set({ codeless: false });
      if (addr) await load(addr);
    },
    confirm: async (code) => {
      const { addr } = get();
      if (!addr) return;
      const mine = ++seq;
      set({ busy: true, error: null });
      try {
        await pairConsole(addr, code);
      } catch (e) {
        if (mine !== seq || get().addr !== addr) return;
        set({ busy: false, error: errorText(tr, e) });
        // Too many wrong codes close it: say so instead of asking for another.
        await load(addr, true);
        return;
      }
      if (mine === seq && get().addr === addr) await load(addr);
    },
    wait: async (tries = WAIT_TRIES, gapMs = WAIT_GAP_MS, sleep = pause) => {
      const { addr, why } = get();
      if (!addr || waiting.has(addr)) return;
      waiting.add(addr);
      try {
        for (let i = 0; i < tries; i++) {
          await sleep(gapMs);
          if (get().addr !== addr || get().why !== why) return;
          if (get().busy || (typeof document !== "undefined" && document.visibilityState === "hidden")) continue;
          await load(addr, true);
        }
      } finally {
        waiting.delete(addr);
      }
    },
    noCode: () => set({ codeless: true, why: "closed", error: null }),
    dismiss: () => {
      const { addr, quiet } = get();
      seq += 1;
      set({ addr: null, why: null, error: null, busy: false, quiet: addr ? { ...quiet, [addr]: true } : quiet });
    },
  };
});
