import { create } from "zustand";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const STORAGE_KEY = "ps4upload.consoles.v1";

/** The longest name a saved PS4 keeps (the Add form's field allows the same). */
export const CONSOLE_NAME_MAX = 40;

export interface SavedConsole {
  addr: string;
  name?: string;
}

interface Stored {
  consoles: SavedConsole[];
  selected: string | null;
}

function load(): Stored {
  const raw = safeGetItem(STORAGE_KEY);
  if (!raw) return { consoles: [], selected: null };
  try {
    const parsed = JSON.parse(raw) as Partial<Stored>;
    const consoles = Array.isArray(parsed.consoles)
      ? parsed.consoles.filter((c): c is SavedConsole => !!c && typeof c.addr === "string")
      : [];
    const selected =
      typeof parsed.selected === "string" && consoles.some((c) => c.addr === parsed.selected)
        ? parsed.selected
        : (consoles[0]?.addr ?? null);
    return { consoles, selected };
  } catch {
    return { consoles: [], selected: null };
  }
}

function save(s: Stored) {
  safeSetItem(STORAGE_KEY, JSON.stringify({ consoles: s.consoles, selected: s.selected }));
}

interface ConsolesState extends Stored {
  /** Adds the console (or renames it when the address is already saved) and selects it. */
  add: (addr: string, name?: string) => void;
  remove: (addr: string) => void;
  select: (addr: string) => void;
  /** A saved PS4's name (an empty one goes back to the default "PS4"); the selection stays. */
  rename: (addr: string, name: string) => void;
  /** Moves a saved PS4 to another place in the list (the console switcher's order). */
  move: (from: number, to: number) => void;
  /** The saved PS4 at `from` answers at `to` now: same name and place, the new address, picked. */
  readdress: (from: string, to: string) => void;
  /** The list as the engine has it (state/consolesShare.ts); the selection stays if it can. */
  replaceAll: (consoles: SavedConsole[]) => void;
}

export const useConsolesStore = create<ConsolesState>((set, get) => ({
  ...load(),
  add: (addr, name) => {
    const trimmed = name?.trim() || undefined;
    const existing = get().consoles.find((c) => c.addr === addr);
    const consoles = existing
      ? get().consoles.map((c) => (c.addr === addr ? { addr, name: trimmed ?? c.name } : c))
      : [...get().consoles, { addr, name: trimmed }];
    const next = { consoles, selected: addr };
    save(next);
    set(next);
  },
  remove: (addr) => {
    const consoles = get().consoles.filter((c) => c.addr !== addr);
    const selected = get().selected === addr ? (consoles[0]?.addr ?? null) : get().selected;
    save({ consoles, selected });
    set({ consoles, selected });
  },
  select: (addr) => {
    save({ consoles: get().consoles, selected: addr });
    set({ selected: addr });
  },
  rename: (addr, name) => {
    const trimmed = name.trim().slice(0, CONSOLE_NAME_MAX) || undefined;
    if (!get().consoles.some((c) => c.addr === addr)) return;
    const consoles = get().consoles.map((c) => (c.addr === addr ? { addr, name: trimmed } : c));
    save({ consoles, selected: get().selected });
    set({ consoles });
  },
  move: (from, to) => {
    const list = [...get().consoles];
    if (from < 0 || from >= list.length || to < 0 || to >= list.length || from === to) return;
    const [item] = list.splice(from, 1);
    list.splice(to, 0, item);
    save({ consoles: list, selected: get().selected });
    set({ consoles: list });
  },
  readdress: (from, to) => {
    const list = get().consoles;
    if (!list.some((c) => c.addr === from) || list.some((c) => c.addr === to)) return;
    const consoles = list.map((c) => (c.addr === from ? { ...c, addr: to } : c));
    const next = { consoles, selected: to };
    save(next);
    set(next);
  },
  replaceAll: (consoles) => {
    const was = get().selected;
    const selected = consoles.some((c) => c.addr === was) ? was : (consoles[0]?.addr ?? null);
    save({ consoles, selected });
    set({ consoles, selected });
  },
}));
