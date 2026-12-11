/**
 * Settings › Experimental: features that can go wrong on the PS4, off until the owner turns them
 * on. The engine keeps the switch (`/api/settings/experimental`), so the MCP tools and the API
 * follow it too, and an agent cannot turn it on. Today: launching and closing games, which once
 * crashed the PS4's shell (it then had to be restarted by hand), and deleting users (Users).
 */
import { useEffect } from "react";
import { create } from "zustand";
import { ENGINE_URL, EngineError, request } from "../api/engine";

export interface ExperimentalState {
  launchGames: boolean;
  deleteUsers: boolean;
}

export function parseExperimental(v: unknown): ExperimentalState {
  const o = v && typeof v === "object" ? (v as Record<string, unknown>) : {};
  return { launchGames: o.launch_games === true, deleteUsers: o.delete_users === true };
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
      body: JSON.stringify({ launch_games: next.launchGames, delete_users: next.deleteUsers }),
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
  deleteUsers: boolean | null;
  error: unknown;
  load: () => Promise<void>;
  setLaunchGames: (on: boolean) => Promise<void>;
  setDeleteUsers: (on: boolean) => Promise<void>;
}

export const useExperimental = create<Store>((set, get) => {
  const change = async (next: Partial<ExperimentalState>) => {
    try {
      const now = get();
      const s = await setExperimental({
        launchGames: next.launchGames ?? now.launchGames === true,
        deleteUsers: next.deleteUsers ?? now.deleteUsers === true,
      });
      set({ launchGames: s.launchGames, deleteUsers: s.deleteUsers, error: null });
    } catch (e) {
      set({ error: e });
    }
  };
  return {
    launchGames: null,
    deleteUsers: null,
    error: null,
    load: async () => {
      try {
        const s = await getExperimental();
        set({ launchGames: s.launchGames, deleteUsers: s.deleteUsers, error: null });
      } catch (e) {
        set({ error: e });
      }
    },
    setLaunchGames: (on) => change({ launchGames: on }),
    setDeleteUsers: (on) => change({ deleteUsers: on }),
  };
});

/** Whether the app shows what launches and closes games. They are only with Settings ›
 *  Experimental › "Launch and close games" on: a past launch crashed the PS4's shell
 *  (payload/src/apps.c). */
export function useShowLaunch(): boolean {
  const on = useExperimental((s) => s.launchGames === true);
  useEffect(() => {
    void useExperimental.getState().load();
  }, []);
  return on;
}
