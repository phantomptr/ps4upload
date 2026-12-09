/**
 * Every saved PS4's light for the shell (console tabs, the sidebar's console card, the status
 * bar): one quiet status call per PS4 every 15 seconds while the window is visible. Screens that
 * need more (drives, temperatures) keep their own calls (lib/useConsoleStatus).
 */
import { useEffect } from "react";
import { create } from "zustand";
import { getConsoleStatus, type ConsoleStatus } from "../api/engine";
import { useConsolesStore } from "./consoles";

/** up: the helper answers. idle: the PS4 answers, the helper does not run. down: no answer
 *  (the PS4 is off, in rest mode, or the engine is down). unknown: not asked yet. */
export type ConsoleLight = "up" | "idle" | "pairing" | "down" | "unknown";

export interface ConsoleRuntime {
  light: ConsoleLight;
  status?: ConsoleStatus;
  /** When the last answer came. */
  at?: number;
}

const EVERY_MS = 15000;

interface ConsoleStatusState {
  byAddr: Record<string, ConsoleRuntime>;
  set: (addr: string, rt: ConsoleRuntime) => void;
}

export const useConsoleStatusStore = create<ConsoleStatusState>((set) => ({
  byAddr: {},
  set: (addr, rt) => set((s) => ({ byAddr: { ...s.byAddr, [addr]: rt } })),
}));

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

async function readOne(addr: string): Promise<void> {
  const store = useConsoleStatusStore.getState();
  try {
    const status = await getConsoleStatus(addr, { quiet: true });
    store.set(addr, { light: lightFor(status), status, at: Date.now() });
  } catch {
    const was = useConsoleStatusStore.getState().byAddr[addr];
    store.set(addr, { light: "down", status: was?.status, at: was?.at });
  }
}

/** Ask every saved PS4 again now (Refresh in the top bar). */
export async function recheckConsoles(): Promise<void> {
  await Promise.all(useConsolesStore.getState().consoles.map((c) => readOne(c.addr)));
}

/** Mounted once by the shell: keeps every saved PS4's light current. */
export function useConsoleStatusPolling(): void {
  const key = useConsolesStore((s) => s.consoles.map((c) => c.addr).join("|"));
  useEffect(() => {
    const addrs = key ? key.split("|") : [];
    if (addrs.length === 0) return;
    let stopped = false;
    const tick = () => {
      if (stopped || document.visibilityState === "hidden") return;
      for (const a of addrs) void readOne(a);
    };
    tick();
    const timer = setInterval(tick, EVERY_MS);
    const onVisible = () => {
      if (document.visibilityState === "visible") tick();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      stopped = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [key]);
}
