// The keyboard map Play uses (KeyboardEvent.code → what it does on the PS4's pad), changed in
// Settings › Controls and kept on this computer. Pure apart from the storage, so it is tested
// without a stream.

import { DEFAULT_KEYMAP, PadButton, type KeyAction } from "./rpPad";
import { safeGetItem, safeSetItem } from "./safeStorage";

export const KEYMAP_KEY = "ps4upload.rp.keymap.v1";

/** Every action a key can do, in the order Settings lists them. `label` is the i18n key of its
 *  name, or a controller symbol that needs no translation. */
export const PAD_ACTIONS: ReadonlyArray<{ id: string; label: string; action: KeyAction }> = [
  { id: "up", label: "rp_action_up", action: { button: PadButton.UP } },
  { id: "down", label: "rp_action_down", action: { button: PadButton.DOWN } },
  { id: "left", label: "rp_action_left", action: { button: PadButton.LEFT } },
  { id: "right", label: "rp_action_right", action: { button: PadButton.RIGHT } },
  { id: "cross", label: "✕", action: { button: PadButton.CROSS } },
  { id: "circle", label: "○", action: { button: PadButton.CIRCLE } },
  { id: "square", label: "□", action: { button: PadButton.SQUARE } },
  { id: "triangle", label: "△", action: { button: PadButton.TRIANGLE } },
  { id: "l1", label: "L1", action: { button: PadButton.L1 } },
  { id: "r1", label: "R1", action: { button: PadButton.R1 } },
  { id: "l2", label: "L2", action: { trigger: "l2" } },
  { id: "r2", label: "R2", action: { trigger: "r2" } },
  { id: "l3", label: "L3", action: { button: PadButton.L3 } },
  { id: "r3", label: "R3", action: { button: PadButton.R3 } },
  { id: "options", label: "OPTIONS", action: { button: PadButton.OPTIONS } },
  { id: "share", label: "SHARE", action: { button: PadButton.SHARE } },
  { id: "ps", label: "rp_key_ps", action: { button: PadButton.PS } },
  { id: "touchpad", label: "rp_action_touchpad", action: { button: PadButton.TOUCHPAD } },
  { id: "ls_up", label: "rp_action_ls_up", action: { stick: "ly", dir: -1 } },
  { id: "ls_down", label: "rp_action_ls_down", action: { stick: "ly", dir: 1 } },
  { id: "ls_left", label: "rp_action_ls_left", action: { stick: "lx", dir: -1 } },
  { id: "ls_right", label: "rp_action_ls_right", action: { stick: "lx", dir: 1 } },
  { id: "rs_up", label: "rp_action_rs_up", action: { stick: "ry", dir: -1 } },
  { id: "rs_down", label: "rp_action_rs_down", action: { stick: "ry", dir: 1 } },
  { id: "rs_left", label: "rp_action_rs_left", action: { stick: "rx", dir: -1 } },
  { id: "rs_right", label: "rp_action_rs_right", action: { stick: "rx", dir: 1 } },
];

const sameAction = (a: KeyAction, b: KeyAction) => JSON.stringify(a) === JSON.stringify(b);

/** The keys bound to an action. */
export function keysFor(keymap: Record<string, KeyAction>, action: KeyAction): string[] {
  return Object.entries(keymap)
    .filter(([, a]) => sameAction(a, action))
    .map(([k]) => k);
}

/** `keymap` with `code` as the one key for `action` (taken off whatever it did before). */
export function rebind(keymap: Record<string, KeyAction>, action: KeyAction, code: string): Record<string, KeyAction> {
  const next: Record<string, KeyAction> = {};
  for (const [k, a] of Object.entries(keymap)) {
    if (k !== code && !sameAction(a, action)) next[k] = a;
  }
  next[code] = action;
  return next;
}

/** Whether a stored value is one of the actions a key can do. */
function isAction(v: unknown): v is KeyAction {
  return PAD_ACTIONS.some((a) => sameAction(a.action, v as KeyAction));
}

/** A stored map, checked: unknown actions are dropped; nothing usable is the default. */
export function readKeymap(v: unknown): Record<string, KeyAction> {
  if (!v || typeof v !== "object" || Array.isArray(v)) return DEFAULT_KEYMAP;
  const out: Record<string, KeyAction> = {};
  for (const [k, a] of Object.entries(v as Record<string, unknown>)) {
    if (k && k.length <= 32 && isAction(a)) out[k] = a;
  }
  return Object.keys(out).length ? out : DEFAULT_KEYMAP;
}

/** The keyboard map in use on this computer (the default until changed). */
export function loadKeymap(): Record<string, KeyAction> {
  const raw = safeGetItem(KEYMAP_KEY);
  if (!raw) return DEFAULT_KEYMAP;
  try {
    return readKeymap(JSON.parse(raw));
  } catch {
    return DEFAULT_KEYMAP;
  }
}

/** Keep a changed map; null goes back to the default. */
export function saveKeymap(keymap: Record<string, KeyAction> | null): void {
  if (keymap) safeSetItem(KEYMAP_KEY, JSON.stringify(keymap));
  else safeSetItem(KEYMAP_KEY, "");
}

/** A key code as people say it: KeyQ → Q, Digit1 → 1, ArrowUp → ↑. */
export function keyLabel(code: string): string {
  const arrows: Record<string, string> = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };
  return arrows[code] ?? code.replace(/^Key/, "").replace(/^Digit/, "").replace("Backquote", "`");
}
