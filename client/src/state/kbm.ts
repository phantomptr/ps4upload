// The stream's keyboard & mouse on this device: the release shortcut (lib/kbmShortcuts.ts), and
// whether the "how to get your keyboard & mouse back" card was shown here once.
// A PS4 has one input mode on the stream (the keyboard and mouse drive the controller), so there
// is no mode per game to keep and no "switch mode" shortcut (lib/kbmShortcuts.ts says why).

import { create } from "zustand";

import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { DEFAULT_SHORTCUTS, readShortcut, type Shortcut, type ShortcutKind, type Shortcuts } from "../lib/kbmShortcuts";

const KEY = "ps4upload.rp_kbm.v1";
/** The stream's keyboard & mouse shortcuts, on this device only. */
export const SHORTCUTS_KEY = "ps4upload.rp_kbm_keys.v1";

function loadShortcuts(): Shortcuts {
  try {
    const raw = JSON.parse(safeGetItem(SHORTCUTS_KEY) ?? "{}") as Partial<Record<ShortcutKind, unknown>>;
    return { release: readShortcut(raw.release) ?? { ...DEFAULT_SHORTCUTS.release } };
  } catch {
    return { release: { ...DEFAULT_SHORTCUTS.release } };
  }
}

interface Saved {
  /** The first capture's "how to get your keyboard & mouse back" card was shown on this device. */
  captureHinted: boolean;
}

function load(): Saved {
  try {
    const raw = JSON.parse(safeGetItem(KEY) ?? "{}") as Partial<Saved>;
    return { captureHinted: raw.captureHinted === true };
  } catch {
    return { captureHinted: false };
  }
}

interface State extends Saved {
  markCaptureHinted: () => void;
  shortcuts: Shortcuts;
  /** Sets a shortcut (null: back to the default). */
  setShortcut: (kind: ShortcutKind, s: Shortcut | null) => void;
}

export const useKbmStore = create<State>((set, get) => ({
  ...load(),
  markCaptureHinted: () => {
    set({ captureHinted: true });
    safeSetItem(KEY, JSON.stringify({ captureHinted: true }));
  },
  shortcuts: loadShortcuts(),
  setShortcut: (kind, sc) => {
    const shortcuts = { ...get().shortcuts, [kind]: sc ?? { ...DEFAULT_SHORTCUTS[kind] } };
    set({ shortcuts });
    safeSetItem(SHORTCUTS_KEY, JSON.stringify(shortcuts));
  },
}));

/** Tests: the store as a fresh page would load it. */
export function _reloadKbmStoreForTest(): void {
  useKbmStore.setState({ ...load(), shortcuts: loadShortcuts() });
}
