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

// "Keep Minion off on consoles I add": a PS4 this computer has not met yet gets Minion turned off
// once, when its helper first answers. Once: a PS4 is remembered as handled, so someone who turns
// Minion back on for it keeps it on. Changing the switch on a PS4 by hand counts as handled too.
const OFF_FOR_NEW_KEY = "ps4upload.minion_off_for_new";
const HANDLED_KEY = "ps4upload.minionDefaultDone";

function readHandled(): string[] {
  try {
    const v = JSON.parse(safeGetItem(HANDLED_KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function minionOffForNew(): boolean {
  return safeGetItem(OFF_FOR_NEW_KEY) === "true";
}

/** Turning it on leaves the PS4s already saved (`known`) as they are: it is for PS4s added from
 *  now on. */
export function setMinionOffForNew(on: boolean, known: readonly string[] = []): void {
  if (on) for (const a of known) markMinionHandled(a);
  safeSetItem(OFF_FOR_NEW_KEY, on ? "true" : "false");
}

/** This PS4 has had the default applied, or someone chose for it by hand. */
export function markMinionHandled(addr: string): void {
  const k = key(addr);
  if (!k) return;
  const all = readHandled();
  if (!all.includes(k)) safeSetItem(HANDLED_KEY, JSON.stringify([...all, k]));
}

export function minionHandled(addr: string): boolean {
  return readHandled().includes(key(addr));
}

/** Whether a PS4's first answer should turn Minion off: the setting is on, the PS4 is new here,
 *  and its helper has the switch and says Minion is on. */
export function minionDefaultApplies(offForNew: boolean, handled: boolean, state: Ps4Minion): boolean {
  return offForNew && !handled && state.supported && state.enabled;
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
    // A PS4 new here, with "Keep Minion off on consoles I add" on: off, once.
    if (!minionRememberedOff(addr) && !minionHandled(addr)) {
      if (minionDefaultApplies(minionOffForNew(), false, s)) {
        s = await api.set(addr, { enabled: false });
        rememberMinion(addr, true);
        log.info("minion", `${k} is a new PS4 here; turned Minion off as set in Settings`);
      }
      if (minionOffForNew()) markMinionHandled(addr);
      if (!s.supported || !s.enabled) return s;
    }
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
