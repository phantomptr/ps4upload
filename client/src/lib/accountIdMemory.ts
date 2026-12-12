// The account IDs this app set, per console and user, kept on this device.
//
// An account ID set here can be gone after the PS4 restarts. Kept here, Play › Set up can say so
// and put the same ID back in one press: the same ID matters, saves made under it are tied to it.

import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.account_ids.v1";

export interface KeptAccountId {
  /** 16 hex digits, as written. */
  id: string;
  /** The user's name when it was written (said back to the user). */
  name: string;
}

type Kept = Record<string, KeptAccountId>;

const keyOf = (addr: string, uid: number) => `${addr.trim()}|${uid >>> 0}`;
const isId = (id: unknown): id is string => typeof id === "string" && /^[0-9a-f]{16}$/i.test(id) && !/^0+$/.test(id);

function load(): Kept {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    if (!v || typeof v !== "object") return {};
    const out: Kept = {};
    for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
      const e = x as Partial<KeptAccountId> | null;
      if (e && isId(e.id)) out[k] = { id: e.id, name: typeof e.name === "string" ? e.name : "" };
    }
    return out;
  } catch {
    return {};
  }
}

/** Remember the account ID just written for this console's user. */
export function keepAccountId(addr: string, uid: number, id: string, name: string): void {
  if (!addr.trim() || !uid || !isId(id)) return;
  const all = load();
  all[keyOf(addr, uid)] = { id, name };
  safeSetItem(KEY, JSON.stringify(all));
}

/** The account ID this app last set for this console's user, or null. */
export function keptAccountId(addr: string, uid: number): KeptAccountId | null {
  return uid ? (load()[keyOf(addr, uid)] ?? null) : null;
}

export interface KeptUser extends KeptAccountId {
  uid: number;
}

/** The users this app set an account ID for on this console that the console no longer lists.
 *  An empty or unread list says nothing, so nobody is called gone on it. */
export function keptUsersGone(addr: string, knownUids: readonly number[]): KeptUser[] {
  if (!addr.trim() || knownUids.length === 0) return [];
  const known = new Set(knownUids.map((u) => u >>> 0));
  const prefix = `${addr.trim()}|`;
  const out: KeptUser[] = [];
  for (const [k, v] of Object.entries(load())) {
    if (!k.startsWith(prefix)) continue;
    const uid = Number(k.slice(prefix.length));
    if (!Number.isInteger(uid) || uid <= 0 || known.has(uid >>> 0)) continue;
    out.push({ uid: uid >>> 0, ...v });
  }
  return out.sort((a, b) => a.uid - b.uid);
}

/** Forget it: it was undone, or the user was deleted, on purpose. */
export function forgetAccountId(addr: string, uid: number): void {
  const all = load();
  if (!(keyOf(addr, uid) in all)) return;
  delete all[keyOf(addr, uid)];
  safeSetItem(KEY, JSON.stringify(all));
}

/** The ID this app set for the user is no longer on the console: the PS4 reads another one, or
 *  none. */
export function keptIdLost(kept: KeptAccountId | null, current: string | null): boolean {
  return !!kept && kept.id.toLowerCase() !== (current ?? "").toLowerCase();
}
