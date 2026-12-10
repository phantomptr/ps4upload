import { describe, expect, it, vi } from "vitest";

import { backStepCount, registerBackDismiss, registerScreenBack, takeBackStep } from "./focusTrap";
import { installAppBack, installBrowserBack } from "./systemBack";

describe("Android's Back", () => {
  it("closes the newest open panel first, then the screen's own step, then lets the history move", () => {
    const panel = vi.fn();
    const sheet = vi.fn();
    const screen = vi.fn();
    const offScreen = registerScreenBack(screen);
    const offPanel = registerBackDismiss(panel);
    const offSheet = registerBackDismiss(sheet);
    expect(backStepCount()).toBe(3);
    expect(takeBackStep()).toBe(true);
    expect(sheet).toHaveBeenCalledTimes(1);
    offSheet();
    expect(takeBackStep()).toBe(true);
    expect(panel).toHaveBeenCalledTimes(1);
    offPanel();
    expect(takeBackStep()).toBe(true);
    expect(screen).toHaveBeenCalledTimes(1);
    offScreen();
    expect(backStepCount()).toBe(0);
    expect(takeBackStep()).toBe(false);
  });

  it("the app asks the page through window.__ps4uBack", () => {
    const w = {} as Window;
    installAppBack(w);
    expect(w.__ps4uBack?.()).toBe(false);
    const close = vi.fn();
    const off = registerBackDismiss(close);
    expect(w.__ps4uBack?.()).toBe(true);
    expect(close).toHaveBeenCalledTimes(1);
    off();
  });

  it("in a phone's browser, an extra history entry while a panel is open takes the Back", async () => {
    const listeners: Record<string, () => void> = {};
    const history = { state: null, pushState: vi.fn(), back: vi.fn() };
    const w = {
      history,
      location: { href: "http://x/#/files" },
      addEventListener: (t: string, fn: () => void) => void (listeners[t] = fn),
      removeEventListener: vi.fn(),
    } as unknown as Window;
    const undo = installBrowserBack(w);
    const close = vi.fn();
    const off = registerBackDismiss(close);
    await new Promise((r) => setTimeout(r, 0));
    expect(history.pushState).toHaveBeenCalledTimes(1);
    // Back pops our entry: the panel closes, the screen stays.
    listeners.popstate();
    expect(close).toHaveBeenCalledTimes(1);
    off();
    undo();
  });
});
