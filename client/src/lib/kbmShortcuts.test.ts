import { describe, expect, it } from "vitest";

import {
  ChordDetector,
  DEFAULT_SHORTCUTS,
  ShortcutListener,
  ShortcutRecorder,
  readShortcut,
  shortcutLabel,
  shortcutParts,
  shortcutProblem,
  type Shortcut,
  type Shortcuts,
} from "./kbmShortcuts";

const ev = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

const chord = (d: ChordDetector, seq: Array<[string, boolean]>) => seq.map(([c, down]) => d.key(c, down));

describe("ChordDetector (Ctrl+Option / Ctrl+Alt pressed and let go)", () => {
  const ctrlAlt = DEFAULT_SHORTCUTS.release;

  it("fires on the last key-up of the chord, either order, either side", () => {
    const d = new ChordDetector(ctrlAlt);
    expect(chord(d, [["ControlLeft", true], ["AltLeft", true], ["AltLeft", false], ["ControlLeft", false]])).toEqual([
      false,
      false,
      false,
      true,
    ]);
    expect(chord(d, [["AltRight", true], ["ControlRight", true], ["ControlRight", false], ["AltRight", false]]).slice(-1)[0]).toBe(true);
  });

  it("does not fire when another key went down in between (Ctrl+Alt+Del goes to the PS4)", () => {
    const d = new ChordDetector(ctrlAlt);
    expect(chord(d, [["ControlLeft", true], ["AltLeft", true], ["Delete", true], ["Delete", false], ["AltLeft", false], ["ControlLeft", false]])).not.toContain(true);
    expect(chord(d, [["ControlLeft", true], ["AltLeft", true], ["AltLeft", false], ["ControlLeft", false]]).slice(-1)[0]).toBe(true);
  });

  it("needs exactly the chord's modifiers: Ctrl alone, or Ctrl+Alt+Shift, is not it", () => {
    const d = new ChordDetector(ctrlAlt);
    expect(chord(d, [["ControlLeft", true], ["ControlLeft", false]])).not.toContain(true);
    expect(chord(d, [["ControlLeft", true], ["AltLeft", true], ["ShiftLeft", true], ["ShiftLeft", false], ["AltLeft", false], ["ControlLeft", false]])).not.toContain(true);
  });

  it("is never a shortcut with a key", () => {
    const d = new ChordDetector({ ...ctrlAlt, code: "KeyM" });
    expect(chord(d, [["ControlLeft", true], ["AltLeft", true], ["AltLeft", false], ["ControlLeft", false]])).not.toContain(true);
  });
});

describe("ShortcutListener (the release key only: a PS4 stream has one input mode)", () => {
  it("releases on a clean chord; Ctrl+Alt+<key> is not it", () => {
    let s: Shortcuts = { ...DEFAULT_SHORTCUTS };
    const l = new ShortcutListener(() => s);
    expect(l.feed(ev("ControlLeft", { ctrlKey: true }), true)).toBe(null);
    expect(l.feed(ev("AltLeft", { ctrlKey: true, altKey: true }), true)).toBe(null);
    expect(l.feed(ev("KeyM", { ctrlKey: true, altKey: true }), true)).toBe(null);
    expect(l.feed(ev("KeyM", { ctrlKey: true, altKey: true }), false)).toBe(null);
    expect(l.feed(ev("AltLeft", { ctrlKey: true }), false)).toBe(null);
    expect(l.feed(ev("ControlLeft"), false)).toBe(null);
    l.feed(ev("ControlLeft", { ctrlKey: true }), true);
    l.feed(ev("AltLeft", { ctrlKey: true, altKey: true }), true);
    l.feed(ev("AltLeft", { ctrlKey: true }), false);
    expect(l.feed(ev("ControlLeft"), false)).toBe("release");
    // A changed release with a key fires on its key-down; its key-up and repeats are swallowed.
    s = { release: { ctrl: false, alt: false, shift: false, meta: false, code: "F12" } };
    expect(l.feed(ev("F12"), true)).toBe("release");
    expect(l.feed({ ...ev("F12"), repeat: true }, true)).toBe("consume");
    expect(l.feed(ev("F12"), false)).toBe("consume");
    expect(l.feed(ev("KeyA"), true)).toBe(null);
  });
});

describe("ShortcutRecorder", () => {
  it("records modifiers and a key at the key-down, a chord when all are let go, Esc cancels", () => {
    const r = new ShortcutRecorder();
    r.feed(ev("ControlLeft", { ctrlKey: true }), true);
    expect(r.feed(ev("KeyP", { ctrlKey: true }), true)).toEqual({
      done: true,
      shortcut: { ctrl: true, alt: false, shift: false, meta: false, code: "KeyP" },
    });
    const c = new ShortcutRecorder();
    c.feed(ev("ControlLeft", { ctrlKey: true }), true);
    c.feed(ev("MetaLeft", { ctrlKey: true, metaKey: true }), true);
    expect(c.feed(ev("MetaLeft", { ctrlKey: true }), false)).toEqual({ done: false });
    expect(c.feed(ev("ControlLeft"), false)).toEqual({
      done: true,
      shortcut: { ctrl: true, alt: false, shift: false, meta: true, code: null },
    });
    expect(new ShortcutRecorder().feed(ev("Escape"), true)).toEqual({ done: true, cancelled: true });
  });
});

describe("shortcutProblem", () => {
  const none: Shortcut = { ctrl: false, alt: false, shift: false, meta: false, code: null };
  const s = (p: Partial<Shortcut>): Shortcut => ({ ...none, ...p });
  const ctx = { keymap: { KeyW: "up", Enter: "cross" } };

  it("accepts the default and a function key", () => {
    expect(shortcutProblem(DEFAULT_SHORTCUTS.release, ctx)).toBe(null);
    expect(shortcutProblem(s({ code: "F12" }), ctx)).toBe(null);
    expect(shortcutProblem(s({ ctrl: true, shift: true, code: "KeyN" }), ctx)).toBe(null);
  });

  it("refuses a lone letter, Esc alone, one modifier, the app's keys and the keyboard controls'", () => {
    expect(shortcutProblem(s({ code: "KeyQ" }), ctx)).toBe("lone_key");
    expect(shortcutProblem(s({ code: "Escape" }), ctx)).toBe("esc");
    expect(shortcutProblem(s({ ctrl: true }), ctx)).toBe("one_modifier");
    expect(shortcutProblem(s({ ctrl: true, code: "KeyK" }), ctx)).toBe("app");
    expect(shortcutProblem(s({ meta: true, code: "KeyQ" }), ctx)).toBe("app");
    expect(shortcutProblem(s({ shift: true, code: "Escape" }), ctx)).toBe("app");
    expect(shortcutProblem(s({ code: "F2" }), { keymap: { F2: "options" } })).toBe("keymap");
  });
});

describe("labels", () => {
  it("glyphs on a Mac, words elsewhere", () => {
    expect(shortcutLabel(DEFAULT_SHORTCUTS.release, true)).toBe("⌃ ⌥");
    expect(shortcutLabel(DEFAULT_SHORTCUTS.release, false)).toBe("Ctrl+Alt");
    expect(shortcutParts({ ctrl: false, alt: false, shift: true, meta: true, code: "ArrowUp" }, false)).toEqual(["Shift", "Win", "↑"]);
  });

  it("reads back only well-formed shortcuts", () => {
    expect(readShortcut(DEFAULT_SHORTCUTS.release)).toEqual(DEFAULT_SHORTCUTS.release);
    expect(readShortcut({ ctrl: true, code: null })).toBe(null);
    expect(readShortcut({ ctrl: true, code: "<script>" })).toBe(null);
    expect(readShortcut("x")).toBe(null);
  });
});
