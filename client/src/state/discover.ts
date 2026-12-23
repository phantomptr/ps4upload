/**
 * Looking for PS4s on the network, shared by the setup steps and Connection: it starts by itself
 * when one of them opens, and again when the app comes back to the front. Bounded: never more
 * often than every SCAN_GAP_MS, and a look that finds nothing is repeated only a few times.
 */
import { useEffect } from "react";
import { create } from "zustand";
import { discoverConsoles, EngineError, type FoundConsole } from "../api/engine";
import { rememberHostIds } from "../lib/movedConsole";
import { ENGINE_STARTUP_GRACE_MS } from "../lib/shellBanners";
import { useConsolesStore } from "./consoles";

/** A look by itself is at least this long after the one before. */
export const SCAN_GAP_MS = 20_000;
/** A look that found nothing is repeated this often, at most AUTO_TRIES times. */
export const EMPTY_RETRY_MS = 15_000;
export const AUTO_TRIES = 4;
/** The engine is still starting with the app: ask again this soon. */
const ENGINE_RETRY_MS = 1500;

interface DiscoverState {
  busy: boolean;
  /** null until the first answer. */
  found: FoundConsole[] | null;
  error: unknown;
  /** The engine knows no home network to look on (it runs in Docker without its settings). */
  blind: boolean;
  /** When the last look ended. */
  at: number;
}

export const useDiscoverStore = create<DiscoverState>(() => ({ busy: false, found: null, error: null, blind: false, at: 0 }));

// One just added is known by its ID from the last look at once: it was not saved when that ended,
// and there may be no other look before the PS4 moves to another address.
useConsolesStore.subscribe((now, was) => {
  if (now.consoles === was.consoles) return;
  const { found } = useDiscoverStore.getState();
  const added = found?.filter((f) => !was.consoles.some((c) => c.addr === f.addr));
  if (added?.length) rememberHostIds(added, now.consoles.map((c) => c.addr));
});

const openedAt = Date.now();
let running: Promise<void> | null = null;

/** Looks now (or joins the look already running). */
export function scanForConsoles(): Promise<void> {
  running ??= (async () => {
    useDiscoverStore.setState({ busy: true, error: null });
    try {
      // The first look shows a PS4 already running PS4Upload as soon as it answers; the whole
      // list follows.
      if (useDiscoverStore.getState().found === null) {
        const first = await discoverConsoles({ quiet: true, quick: true }).catch(() => []);
        if (first.length) useDiscoverStore.setState({ found: first });
      }
      let blind = false;
      const found = await discoverConsoles({ quiet: true, onSwept: (n) => (blind = n === 0) });
      // Which ID each saved PS4 has, so a later move to another address is recognised.
      rememberHostIds(found, useConsolesStore.getState().consoles.map((c) => c.addr));
      useDiscoverStore.setState({ found, error: null, blind });
    } catch (error) {
      // What was found before stays on show.
      useDiscoverStore.setState({ error });
    } finally {
      useDiscoverStore.setState({ busy: false, at: Date.now() });
      running = null;
    }
  })();
  return running;
}

/** How long until the next look by itself; null for none. Pure, for its test. */
export function nextScanIn(s: {
  found: readonly FoundConsole[] | null;
  error: unknown;
  /** Looks since the screen opened or the app came back. */
  tries: number;
  /** A PS4 is already saved: there is nothing to wait for. */
  saved: boolean;
  sinceOpenMs: number;
}): number | null {
  const engineStarting =
    s.error instanceof EngineError && s.error.kind === "unreachable" && s.sinceOpenMs < ENGINE_STARTUP_GRACE_MS;
  if (engineStarting) return ENGINE_RETRY_MS;
  if (s.saved || s.tries >= AUTO_TRIES) return null;
  return s.error || !s.found?.length ? EMPTY_RETRY_MS : null;
}

/** While mounted (and `on`): looks at once, when the app comes back to the front, and a few more
 *  times while nothing is found. */
export function useAutoScan(on: boolean): void {
  useEffect(() => {
    if (!on) return;
    let stopped = false;
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = async () => {
      clearTimeout(timer);
      if (stopped || document.visibilityState === "hidden") return;
      tries += 1;
      await scanForConsoles();
      if (stopped) return;
      const { found, error } = useDiscoverStore.getState();
      const wait = nextScanIn({
        found,
        error,
        tries,
        saved: useConsolesStore.getState().consoles.length > 0,
        sinceOpenMs: Date.now() - openedAt,
      });
      // The engine starting is not a look spent.
      if (wait === ENGINE_RETRY_MS) tries -= 1;
      if (wait !== null) timer = setTimeout(() => void look(), wait);
    };
    const front = () => {
      if (document.visibilityState === "hidden") return;
      if (Date.now() - useDiscoverStore.getState().at < SCAN_GAP_MS) return;
      tries = 0;
      void look();
    };
    front();
    document.addEventListener("visibilitychange", front);
    window.addEventListener("focus", front);
    return () => {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", front);
      window.removeEventListener("focus", front);
    };
  }, [on]);
}

/** Whether the engine is still starting with the app, so a failed look is not worth saying yet. */
export function engineStillStarting(error: unknown): boolean {
  return error instanceof EngineError && error.kind === "unreachable" && Date.now() - openedAt < ENGINE_STARTUP_GRACE_MS;
}

/** The one PS4 to offer first: the only one found whose helper already runs. */
export function soleRunning(found: readonly FoundConsole[] | null, saved: readonly string[]): FoundConsole | null {
  const running = (found ?? []).filter((f) => f.helperRunning && !saved.includes(f.addr));
  return running.length === 1 ? running[0] : null;
}
