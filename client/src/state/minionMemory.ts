// Which PS4s this computer turned Minion off on. The PS4's own settings file (minion.json, kept by
// the helper) is the truth; this only matters when that file is gone (its /data/ps4upload folder
// was wiped): the helper then starts with the defaults, Minion on, and the next connection from
// here turns it off again once instead of letting it come back. Turning it on by hand here forgets.
//
// The same connection keeps the pages' language in step with the app's while Minion is on.

import { useEffect } from "react";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useConsoleRuntime } from "./consoleStatus";
import { useConsolesStore } from "./consoles";
import { useLangStore } from "./lang";
import { log } from "./logs";
import { getPs4Minion, setPs4Minion, type Ps4Minion, type Ps4MinionChange } from "./minion";

const KEY = "ps4upload.minionOff";

/** A PS4's address as remembered: trimmed, lower case. */
function key(addr: string): string {
  return addr.trim().toLowerCase();
}

function read(): string[] {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** Remember the choice made for `addr` from this computer: off, or on again (forgotten). */
export function rememberMinion(addr: string, off: boolean): void {
  const k = key(addr);
  if (!k) return;
  const rest = read().filter((x) => x !== k);
  safeSetItem(KEY, JSON.stringify(off ? [...rest, k] : rest));
}

export function minionRememberedOff(addr: string): boolean {
  const k = key(addr);
  return k !== "" && read().includes(k);
}

/** Turn Minion off again: this computer turned it off, and the PS4's helper says it is on. */
export function minionNeedsReapply(rememberedOff: boolean, state: Ps4Minion): boolean {
  return rememberedOff && state.supported && state.enabled;
}

/** The pages' language should follow the app's: Minion is on and says another one. */
export function minionLangChange(state: Ps4Minion, lang: string): Ps4MinionChange | null {
  return state.supported && state.enabled && state.lang !== lang ? { lang } : null;
}

/** The PS4s already looked at during this run of the app, with the app's language then (once per
 *  helper connection, and again when the language changes). */
const tended = new Map<string, string>();

/** Test hook: forget what was looked at. */
export function resetMinionTending(): void {
  tended.clear();
}

export interface MinionApi {
  get: (addr: string) => Promise<Ps4Minion>;
  set: (addr: string, change: Ps4MinionChange) => Promise<Ps4Minion>;
}

const ENGINE: MinionApi = { get: getPs4Minion, set: setPs4Minion };

/**
 * Once per connection of `addr`'s helper (and again when the app's language changes): turn Minion
 * off again when it came back on by itself, and keep its language the app's. Returns what the PS4 says after (null when it could not be read).
 */
export async function tendPs4Minion(addr: string, lang: string, api: MinionApi = ENGINE): Promise<Ps4Minion | null> {
  const k = key(addr);
  if (!k || tended.get(k) === lang) return null;
  tended.set(k, lang);
  try {
    let s = await api.get(addr);
    if (!s.supported) return s;
    if (minionNeedsReapply(minionRememberedOff(addr), s)) {
      s = await api.set(addr, { enabled: false });
      log.info("minion", `${k} lost its Minion settings; turned Minion off again as chosen here`);
      return s;
    }
    const change = minionLangChange(s, lang);
    if (change) s = await api.set(addr, change);
    return s;
  } catch (e) {
    log.warn("minion", `could not check Minion on ${k}: ${e instanceof Error ? e.message : String(e)}`);
    return null;
  }
}

/** AppShell: tend the selected PS4 each time its helper comes up. */
export function useTendPs4Minion(): void {
  const addr = useConsolesStore((s) => s.selected);
  const up = useConsoleRuntime(addr).light === "up";
  const lang = useLangStore((s) => s.lang);
  useEffect(() => {
    if (!addr) return;
    if (!up) {
      // Looked at again on the next connection.
      tended.delete(key(addr));
      return;
    }
    void tendPs4Minion(addr, lang);
  }, [addr, up, lang]);
}
