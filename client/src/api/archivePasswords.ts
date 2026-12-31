/** The archive passwords the engine keeps and tries before one is asked for. It never gives one
 *  out: only how many there are, when each was saved and the last archive it opened. */
import { request, type RequestOptions } from "./engine";

export interface SavedArchivePassword {
  id: string;
  addedAtMs: number;
  /** The last archive it opened; "" when none did yet. */
  opened: string;
}

export interface SavedArchivePasswords {
  max: number;
  passwords: SavedArchivePassword[];
}

const ROUTE = "/api/archive-passwords";

export function parseArchivePasswords(v: unknown): SavedArchivePasswords {
  const o = (v ?? {}) as { max?: unknown; passwords?: unknown };
  const rows = Array.isArray(o.passwords) ? (o.passwords as Record<string, unknown>[]) : [];
  return {
    max: typeof o.max === "number" ? o.max : 50,
    passwords: rows
      .filter((p) => p && typeof p.id === "string")
      .map((p) => ({
        id: p.id as string,
        addedAtMs: typeof p.added_at_ms === "number" ? p.added_at_ms : 0,
        opened: typeof p.opened === "string" ? p.opened : "",
      })),
  };
}

export async function getArchivePasswords(opts?: RequestOptions): Promise<SavedArchivePasswords> {
  return parseArchivePasswords(await request(ROUTE, opts));
}

/** Saves one. With `archive`, the .rar it was typed for: refused when that .rar says it is wrong. */
export async function addArchivePassword(password: string, archive?: string): Promise<SavedArchivePasswords> {
  return parseArchivePasswords(await request(ROUTE, { method: "POST", json: { password, archive }, timeoutMs: 90_000 }));
}

export async function removeArchivePassword(id: string): Promise<SavedArchivePasswords> {
  return parseArchivePasswords(await request(`${ROUTE}/${encodeURIComponent(id)}`, { method: "DELETE" }));
}
