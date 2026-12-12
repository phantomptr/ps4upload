import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";

import { memoryStorage } from "../../test-utils/storage";
import { DEFAULT_SHORTCUTS, ShortcutRecorder } from "../../lib/kbmShortcuts";
import { recordedShortcut } from "./KbmShortcutsSection";

/** The window the section reads: storage, and events it may listen to. */
function installWindowStub(seed: Record<string, string> = {}): void {
  vi.stubGlobal("window", {
    localStorage: memoryStorage(seed),
    location: { origin: "http://127.0.0.1:19310", pathname: "/", search: "", hash: "" },
    addEventListener: () => {},
    removeEventListener: () => {},
  });
  vi.stubGlobal("navigator", { userAgent: "Windows" });
}

const ev = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("recordedShortcut (what a recording keeps)", () => {
  const ctx = { keymap: { KeyW: { button: 1 } } };

  it("keeps a good shortcut, refuses one with the reason, and does nothing on Esc", () => {
    const r = new ShortcutRecorder();
    r.feed(ev("ControlLeft", { ctrlKey: true }), true);
    expect(recordedShortcut(r.feed(ev("KeyN", { ctrlKey: true, shiftKey: true }), true), ctx)).toEqual({
      shortcut: { ctrl: true, alt: false, shift: true, meta: false, code: "KeyN" },
    });
    expect(recordedShortcut(new ShortcutRecorder().feed(ev("KeyQ"), true), ctx)).toEqual({ problem: "lone_key" });
    expect(recordedShortcut(new ShortcutRecorder().feed(ev("KeyK", { ctrlKey: true }), true), ctx)).toEqual({ problem: "app" });
    expect(recordedShortcut(new ShortcutRecorder().feed(ev("Escape"), true), ctx)).toBe(null);
    expect(recordedShortcut({ done: false }, ctx)).toBe(null);
  });
});

// The first import of the stores is slow on a busy machine: more time than the 5 s default.
describe("Settings › Controls › Shortcuts", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("shows the release key, Reset off at the default, both switches on, and no mode switch", async () => {
    installWindowStub();
    const { KbmShortcutsSection } = await import("./KbmShortcutsSection");
    const out = renderToStaticMarkup(<KbmShortcutsSection />);
    expect(out).toContain('data-testid="rp-sc-release-keys"');
    expect(out).toMatch(/<kbd[^>]*>Ctrl<\/kbd><kbd[^>]*>Alt<\/kbd>/);
    expect(out).toMatch(/<button[^>]*disabled=""[^>]*data-testid="rp-sc-release-reset"/);
    expect(out).toMatch(/data-testid="rp-sc-chip" checked=""/);
    expect(out).toMatch(/data-testid="rp-sc-esc-hold" checked=""/);
    expect(out).toContain("Show the release key while playing");
    expect(out).toContain("Hold Esc to release too");
    expect(out).not.toContain("rp-sc-cycle");
  }, 20_000);

  it("shows a changed key and the switches as saved", async () => {
    installWindowStub({
      "ps4upload.rp_kbm_keys.v1": JSON.stringify({ release: { ...DEFAULT_SHORTCUTS.release, ctrl: false, alt: false, code: "F8" } }),
      "ps4upload.rp_prefs.v1": JSON.stringify({ kbmChip: false, escHoldRelease: false }),
    });
    const { KbmShortcutsSection } = await import("./KbmShortcutsSection");
    const out = renderToStaticMarkup(<KbmShortcutsSection />);
    expect(out).toMatch(/<kbd[^>]*>F8<\/kbd>/);
    expect(out).not.toMatch(/disabled=""[^>]*data-testid="rp-sc-release-reset"/);
    expect(out).not.toMatch(/data-testid="rp-sc-chip" checked=""/);
    expect(out).not.toMatch(/data-testid="rp-sc-esc-hold" checked=""/);
  }, 20_000);
});
