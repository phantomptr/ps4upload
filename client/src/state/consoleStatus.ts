/**
 * Every saved PS4's light for the shell (console tabs, the sidebar's console card, the status
 * bar): one quiet status call per PS4 every 10 seconds while the window is visible, sooner while
 * a failure is being confirmed (lib/statusSchedule). Screens that need more (drives,
 * temperatures) keep their own calls (lib/useConsoleStatus).
 */
import { useEffect } from "react";
import { create } from "zustand";
import { EngineError, getConsoleStatus, type ConsoleStatus } from "../api/engine";
import { ENGINE_STARTUP_GRACE_MS } from "../lib/shellBanners";
import { noteConsoleLights } from "../lib/rpRefusals";
import { applyCheck, nextCheckDelay, WAKE_WINDOW_MS, type CheckAnswer, type CheckOutcome } from "../lib/statusSchedule";
import { useConsolesStore } from "./consoles";

/** up: the helper answers. pairing: it answers but has not let this device in. idle: the PS4 answers, the helper does not run. down: no answer
 *  (the PS4 is off, in rest mode, or the engine is down). unknown: not asked yet. */
export type ConsoleLight = "up" | "idle" | "pairing" | "down" | "unknown";

export interface ConsoleRuntime {
  light: ConsoleLight;
  status?: ConsoleStatus;
  /** When the last answer came. */
  at?: number;
}

interface ConsoleStatusState {
  byAddr: Record<string, ConsoleRuntime>;
  set: (addr: string, rt: ConsoleRuntime) => void;
}

export const useConsoleStatusStore = create<ConsoleStatusState>((set) => ({
  byAddr: {},
  set: (addr, rt) => set((s) => ({ byAddr: { ...s.byAddr, [addr]: rt } })),
}));

// A start the PS4 refuses right after it was away is said so (lib/rpRefusals).
useConsoleStatusStore.subscribe((s) => noteConsoleLights(s.byAddr));

/** The light a status answer gives. */
export function lightFor(s: ConsoleStatus): ConsoleLight {
  if (!s.helperUp) return "idle";
  return s.paired === false ? "pairing" : "up";
}

export const UNKNOWN: ConsoleRuntime = { light: "unknown" };

/** One PS4's light (unknown until the first answer). */
export function useConsoleRuntime(addr: string | null | undefined): ConsoleRuntime {
  return useConsoleStatusStore((s) => (addr ? (s.byAddr[addr] ?? UNKNOWN) : UNKNOWN));
}

/** The colour of a light, as a CSS colour. */
export function lightColor(light: ConsoleLight): string {
  switch (light) {
    case "up":
      return "var(--color-good)";
    case "idle":
    case "pairing":
      return "var(--color-warn)";
    case "down":
      return "var(--color-bad)";
    default:
      return "var(--color-muted)";
  }
}

/** The i18n key that says a light in words. */
export function lightKey(light: ConsoleLight): string {
  switch (light) {
    case "up":
      return "helper_running";
    case "idle":
      return "helper_not_running";
    case "pairing":
      return "pair_title";
    case "down":
      return "console_no_answer";
    default:
      return "checking";
  }
}

/** Failures in a row, per PS4. */
const misses = new Map<string, number>();
/** The engine answered a status call at least once since the app opened. */
let engineSeen = false;
const openedAt = Date.now();

/** Whether a failed status call says nothing about the PS4: the engine itself did not answer. */
export function isBlind(e: unknown): boolean {
  return e instanceof EngineError && (e.kind === "unreachable" || e.kind === "bad_response");
}

async function readOne(addr: string): Promise<CheckOutcome> {
  let answer: CheckAnswer;
  try {
    const status = await getConsoleStatus(addr, { quiet: true });
    answer = { status, light: lightFor(status) };
    engineSeen = true;
  } catch (e) {
    answer = isBlind(e) ? "blind" : "unreachable";
    if (answer !== "blind") engineSeen = true;
  }
  const store = useConsoleStatusStore.getState();
  const prev = store.byAddr[addr] ?? UNKNOWN;
  const next = applyCheck(prev, misses.get(addr) ?? 0, answer, Date.now());
  misses.set(addr, next.misses);
  if (next.runtime !== prev) store.set(addr, next.runtime);
  return next.outcome;
}

/** Ask every saved PS4 again now (Refresh in the top bar). */
export async function recheckConsoles(): Promise<void> {
  await Promise.all(useConsolesStore.getState().consoles.map((c) => readOne(c.addr)));
}

/** The shell's poller, while it runs. */
let poller: { recheck: (only: string | undefined, wake: boolean, minGapMs: number) => void } | null = null;

/** Ask this PS4 (or every one) often for the next minute: it was just woken, its helper was just
 *  sent, or this device was just let in. */
export function recheckSoon(addr?: string): void {
  poller?.recheck(addr, true, 0);
}

/** How soon after a check coming back to the window asks again. */
const FOCUS_GAP_MS = 3000;

/** Asks every address in `addrs` on its own timer until stopped. */
function startPolling(addrs: readonly string[]): () => void {
  let stopped = false;
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  const running = new Set<string>();
  const again = new Set<string>();
  const blind = new Map<string, number>();
  const lastRun = new Map<string, number>();
  const wakeUntil = new Map<string, number>();
  const hidden = () => document.visibilityState === "hidden";
  const run = async (addr: string): Promise<void> => {
    clearTimeout(timers.get(addr));
    // Nothing is asked in the background; coming back asks at once.
    if (stopped || hidden()) return;
    if (running.has(addr)) {
      again.add(addr);
      return;
    }
    running.add(addr);
    lastRun.set(addr, Date.now());
    const outcome = await readOne(addr);
    running.delete(addr);
    if (stopped) return;
    blind.set(addr, outcome === "blind" ? (blind.get(addr) ?? 0) + 1 : 0);
    const now = Date.now();
    const delay = again.delete(addr)
      ? 0
      : nextCheckDelay({
          outcome,
          light: (useConsoleStatusStore.getState().byAddr[addr] ?? UNKNOWN).light,
          streak: outcome === "blind" ? (blind.get(addr) ?? 1) : (misses.get(addr) ?? 0),
          engineStarting: !engineSeen && now - openedAt < ENGINE_STARTUP_GRACE_MS,
          wakeUntil: wakeUntil.get(addr),
          selected: useConsolesStore.getState().selected === addr,
          now,
        });
    timers.set(
      addr,
      setTimeout(() => void run(addr), delay),
    );
  };
  const recheck = (only: string | undefined, wake: boolean, minGapMs: number) => {
    const now = Date.now();
    for (const a of addrs) {
      if (only && a !== only) continue;
      if (wake) wakeUntil.set(a, now + WAKE_WINDOW_MS);
      if (now - (lastRun.get(a) ?? 0) < minGapMs) {
        // Asked a moment ago, but the timer may have been dropped while hidden: keep it going.
        clearTimeout(timers.get(a));
        timers.set(
          a,
          setTimeout(() => void run(a), minGapMs),
        );
        continue;
      }
      void run(a);
    }
  };
  for (const a of addrs) void run(a);
  const mine = { recheck };
  poller = mine;
  const onFront = () => {
    if (!hidden()) recheck(undefined, false, FOCUS_GAP_MS);
  };
  // Wi-Fi back, a computer out of sleep: every PS4, often, for a while.
  const onOnline = () => recheck(undefined, true, 0);
  document.addEventListener("visibilitychange", onFront);
  window.addEventListener("focus", onFront);
  window.addEventListener("online", onOnline);
  return () => {
    stopped = true;
    if (poller === mine) poller = null;
    for (const t of timers.values()) clearTimeout(t);
    document.removeEventListener("visibilitychange", onFront);
    window.removeEventListener("focus", onFront);
    window.removeEventListener("online", onOnline);
  };
}

/** Mounted once by the shell: keeps every saved PS4's light current. */
export function useConsoleStatusPolling(): void {
  const key = useConsolesStore((s) => s.consoles.map((c) => c.addr).join("|"));
  useEffect(() => {
    const addrs = key ? key.split("|") : [];
    if (addrs.length === 0) return;
    return startPolling(addrs);
  }, [key]);
}
