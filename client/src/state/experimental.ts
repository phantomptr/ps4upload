/**
 * Settings › Experimental: features that can go wrong on the PS4, off until the owner turns them
 * on. The engine keeps the switch (`/api/settings/experimental`), so the MCP tools and the API
 * follow it too, and an agent cannot turn it on. Today: launching and closing games, which once
 * crashed the PS4's shell (it then had to be restarted by hand).
 */
import { create } from "zustand";
import { ENGINE_URL, EngineError, request } from "../api/engine";

export interface ExperimentalState {
  launchGames: boolean;
}

export function parseExperimental(v: unknown): ExperimentalState {
  const o = v && typeof v === "object" ? (v as Record<string, unknown>) : {};
  return { launchGames: o.launch_games === true };
}

export async function getExperimental(): Promise<ExperimentalState> {
  return parseExperimental(await request("/api/settings/experimental"));
}

/** A PUT, which the shared request helper does not send. */
export async function setExperimental(next: ExperimentalState, baseUrl = ENGINE_URL): Promise<ExperimentalState> {
  let res: Response;
  try {
    res = await fetch(`${baseUrl}/api/settings/experimental`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ launch_games: next.launchGames }),
    });
  } catch (e) {
    throw new EngineError("unreachable", e instanceof Error ? e.message : String(e));
  }
  const doc: unknown = await res.json().catch(() => null);
  if (!res.ok) {
    const o = (doc ?? {}) as { error?: unknown; reason?: unknown };
    throw new EngineError(
      "http",
      typeof o.error === "string" ? o.error : `HTTP ${res.status}`,
      res.status,
      typeof o.reason === "string" ? o.reason : undefined,
    );
  }
  return parseExperimental(doc);
}

interface Store {
  /** null until the engine answered (and while it can't be asked: then everything stays off). */
  launchGames: boolean | null;
  error: unknown;
  load: () => Promise<void>;
  setLaunchGames: (on: boolean) => Promise<void>;
}

export const useExperimental = create<Store>((set) => ({
  launchGames: null,
  error: null,
  load: async () => {
    try {
      const s = await getExperimental();
      set({ launchGames: s.launchGames, error: null });
    } catch (e) {
      set({ error: e });
    }
  },
  setLaunchGames: async (on) => {
    try {
      const s = await setExperimental({ launchGames: on });
      set({ launchGames: s.launchGames, error: null });
    } catch (e) {
      set({ error: e });
    }
  },
}));
