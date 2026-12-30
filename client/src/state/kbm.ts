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
  /** The person knows how to get them back: they used the shortcut or answered the card. */
  releaseKnown: boolean;
  /** How often the card came because they seemed to look for the way out. */
  attemptHints: number;
}

/** After this many, no more: camera turns and clicks in a game look the same. */
const ATTEMPT_HINTS = 2;

function load(): Saved {
  try {
    const raw = JSON.parse(safeGetItem(KEY) ?? "{}") as Partial<Saved>;
    return {
      captureHinted: raw.captureHinted === true,
      releaseKnown: raw.releaseKnown === true,
      attemptHints: Number(raw.attemptHints) || 0,
    };
  } catch {
    return { captureHinted: false, releaseKnown: false, attemptHints: 0 };
  }
}

function save({ captureHinted, releaseKnown, attemptHints }: Saved): void {
  safeSetItem(KEY, JSON.stringify({ captureHinted, releaseKnown, attemptHints }));
}

interface State extends Saved {
  markCaptureHinted: () => void;
  markReleaseKnown: () => void;
  /** Whether the card may come for someone who seems to look for the way out; counts it. */
  takeAttemptHint: () => boolean;
  shortcuts: Shortcuts;
  /** Sets a shortcut (null: back to the default). */
  setShortcut: (kind: ShortcutKind, s: Shortcut | null) => void;
}

export const useKbmStore = create<State>((set, get) => ({
  ...load(),
  markCaptureHinted: () => {
    set({ captureHinted: true });
    save(get());
  },
  markReleaseKnown: () => {
    if (get().releaseKnown) return;
    set({ releaseKnown: true });
    save(get());
  },
  takeAttemptHint: () => {
    const { releaseKnown, attemptHints } = get();
    if (releaseKnown || attemptHints >= ATTEMPT_HINTS) return false;
    set({ attemptHints: attemptHints + 1 });
    save(get());
    return true;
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
