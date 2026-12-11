import { create } from "zustand";
import { useEffect } from "react";
import { appTailnetOp, appTailnetStatus, bareHost, type AppTailnetOp, type AppTailnetOpts, type AppTailnetStatus } from "../api/tailnet";

/** How often a screen that shows Tailscale re-reads it (the local engine; a cheap read). */
export const TAILNET_READ_MS = 10_000;

interface TailnetStore {
  /** null: not read yet, or an engine without Tailscale. */
  status: AppTailnetStatus | null;
  read: () => Promise<void>;
  run: (op: AppTailnetOp, opts?: AppTailnetOpts) => Promise<AppTailnetStatus>;
}

export const useTailnetStore = create<TailnetStore>((set) => ({
  status: null,
  read: async () => {
    try {
      set({ status: await appTailnetStatus() });
    } catch {
      set({ status: null });
    }
  },
  run: async (op, opts) => {
    const status = await appTailnetOp(op, opts);
    set({ status });
    return status;
  },
}));

// One reader however many screens show it.
let watchers = 0;
let timer: ReturnType<typeof setInterval> | null = null;

/** This device's Tailscale, as the engine says it, kept fresh while anything shows it. */
export function useTailnet(): AppTailnetStatus | null {
  const status = useTailnetStore((s) => s.status);
  useEffect(() => {
    watchers += 1;
    if (watchers === 1) {
      void useTailnetStore.getState().read();
      // Foreground only: a phone in the background asks nothing.
      timer = setInterval(() => {
        if (!document.hidden) void useTailnetStore.getState().read();
      }, TAILNET_READ_MS);
    }
    return () => {
      watchers -= 1;
      if (watchers === 0 && timer !== null) {
        clearInterval(timer);
        timer = null;
      }
    };
  }, []);
  return status;
}

/** This device's own place on Tailscale. */
export function selfTailnet(st: AppTailnetStatus | null): "on" | "paused" | "connecting" | "system" | "none" {
  if (!st) return "none";
  // The Tailscale app carries this device (PS4Upload's own is not set up).
  if (!st.enabled && !st.signed_in && st.backend === "system") return "system";
  if (st.enabled) return st.state === "running" ? "on" : "connecting";
  // Off with a sign-in kept: paused (on again needs no sign-in).
  return st.signed_in ? "paused" : "none";
}

/** One PS4 as the engine knows it on Tailscale. */
export interface ConsoleOnTailnet {
  /** Its Tailscale address (100.x.y.z). */
  ip: string;
  /** How the engine reaches it now: the home network first, Tailscale only when home does not
   *  answer ("system": through the Tailscale app on this device). */
  via: "lan" | "direct" | "relayed" | "system";
  latencyMs: number;
}

/** The PS4 at `addr` on Tailscale, from the engine's status; null when it is not. */
export function consoleOnTailnet(st: AppTailnetStatus | null, addr: string | null | undefined): ConsoleOnTailnet | null {
  if (!st || !addr) return null;
  const want = bareHost(addr);
  const c = (st.consoles ?? []).find((k) => bareHost(k.host) === want);
  if (!c?.ip) return null;
  const via = c.via === "direct" || c.via === "relayed" || c.via === "system" ? c.via : "lan";
  return { ip: c.ip, via, latencyMs: typeof c.latency_ms === "number" ? c.latency_ms : -1 };
}

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** "via Tailscale (direct, 12 ms)" while a PS4 is reached that way; "" at home. */
export function viaText(tr: Tr, c: ConsoleOnTailnet | null): string {
  if (!c || c.via === "lan") return "";
  if (c.via === "system") return tr("tn_via_system");
  if (c.via === "relayed") return tr("tn_via_relayed");
  return tr("tn_via_direct", { ms: c.latencyMs >= 0 ? Math.max(1, Math.round(c.latencyMs)) : "?" });
}
