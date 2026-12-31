import { request, type RequestOptions } from "./engine";

/** The game running on the PS4, and whether its cheats can be switched. */
export interface CheatsStatus {
  supported: boolean;
  /** What is on is applied when its game starts. */
  enabled: boolean;
  /** The game in front; null when none is. */
  titleId: string | null;
  /** That game's cheats are held back: it closed right after they were applied, twice. */
  held: boolean;
}

/** How a cheat that is on went in the running game. */
export type CheatApplied = "applied" | "waiting" | "failed" | "changed";

/** A cheat in one of a game's cheat files. */
export interface Cheat {
  id: string;
  /** The file it is from. */
  file: string;
  name: string;
  desc: string;
  /** Pressed rather than switched. */
  button: boolean;
  on: boolean;
  /** It is for another version than the one installed: it can't be switched on. */
  otherVersion: boolean;
  /** Something in its file is missing: it can't be switched on. */
  broken: boolean;
  applied: CheatApplied | null;
  /** Why, for "failed" (the engine's reason). */
  reason: string | null;
}

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});
const text = (v: unknown): string => (typeof v === "string" ? v : "");
const APPLIED: readonly unknown[] = ["applied", "waiting", "failed", "changed"];

export async function cheatsStatus(addr: string, opts?: RequestOptions): Promise<CheatsStatus> {
  const j = obj(await request(`/api/ps4/cheats/status?addr=${encodeURIComponent(addr)}`, opts));
  return {
    supported: j.supported === true,
    enabled: j.enabled === true,
    titleId: j.game_running === true ? text(j.game_title_id) || null : null,
    held: j.held === true,
  };
}

/** A game's cheats, from its cheat files on the PS4. */
export async function gameCheats(addr: string, titleId: string, opts?: RequestOptions): Promise<Cheat[]> {
  const j = obj(
    await request(`/api/ps4/cheats/get?addr=${encodeURIComponent(addr)}&title_id=${encodeURIComponent(titleId)}`, {
      timeoutMs: 30000,
      ...opts,
    }),
  );
  const out: Cheat[] = [];
  for (const item of Array.isArray(j.mods) ? j.mods : []) {
    const m = obj(item);
    const id = text(m.id);
    if (!id) continue;
    out.push({
      id,
      file: text(m.file),
      name: text(m.name),
      desc: text(m.desc),
      button: m.type === "button",
      on: m.on === true,
      otherVersion: m.other_version === true,
      broken: !!m.error,
      applied: APPLIED.includes(m.applied) ? (m.applied as CheatApplied) : null,
      reason: text(m.applied_reason) || null,
    });
  }
  return out;
}

/** Switches a cheat in the running game. */
export async function switchCheat(addr: string, titleId: string, id: string, on: boolean): Promise<void> {
  await request("/api/ps4/cheats/toggle", {
    method: "POST",
    json: { addr, title_id: titleId, id, on },
    timeoutMs: 60000,
    // The screen says why it did not work.
    quiet: true,
  });
}

/** Whether what is on is applied when its game starts. */
export async function setCheatsEnabled(addr: string, enabled: boolean): Promise<void> {
  await request("/api/ps4/cheats/engine-set", { method: "POST", json: { addr, enabled } });
}
