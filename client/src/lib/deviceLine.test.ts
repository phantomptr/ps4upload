import { afterEach, describe, expect, it, vi } from "vitest";
import { DEVICE_LINE_MAX, deviceLine, padsLine } from "./deviceLine";

const PORTAL =
  "Mozilla/5.0 (Linux; Android 13; Bengal for arm64 Build/7.3.0-20261002.r1-rel; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/109.0.5414.123 Safari/537.36";
const pad = (id: string, mapping = "standard") =>
  ({ id, mapping, connected: true, buttons: Array.from({ length: 18 }), axes: [0, 0, 0, 0] }) as unknown as Gamepad;

function device(userAgent: string, o: { app?: boolean; pads?: (Gamepad | null)[]; fine?: boolean; touch?: number } = {}) {
  vi.stubGlobal("navigator", { userAgent, maxTouchPoints: o.touch ?? 0, getGamepads: () => o.pads ?? [] });
  vi.stubGlobal("window", {
    ...(o.app ? { __TAURI_INTERNALS__: {} } : {}),
    screen: { width: 1920, height: 1080 },
    devicePixelRatio: 2,
    innerWidth: 960,
    innerHeight: 540,
    matchMedia: (q: string) => ({ matches: q === "(any-pointer: fine)" ? !!o.fine : q === "(any-pointer: coarse)" ? (o.touch ?? 0) > 0 : false }),
  });
}

afterEach(() => vi.unstubAllGlobals());

describe("what a bug report says of the device", () => {
  it("names a PlayStation Portal, its screen, and its controller as the page sees it", () => {
    device(PORTAL, { app: true, touch: 5, pads: [pad("Sony Interactive Entertainment Wireless Controller")] });
    const line = deviceLine();
    expect(line).toContain("phone app on a PlayStation Portal");
    expect(line).toContain("Build/7.3.0-20261002.r1-rel");
    expect(line).toContain("screen 1920x1080 at 2x, window 960x540");
    expect(line).toContain("pointer: touch");
    expect(line).toContain("controllers: Sony Interactive Entertainment Wireless Controller (standard, 18 buttons, 4 axes)");
  });

  it("tells the desktop app, the phone app and a browser apart", () => {
    device("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36", { app: true, fine: true });
    expect(deviceLine()).toMatch(/^desktop app \| .*pointer: mouse \| controllers: none seen by the page$/);
    device("Mozilla/5.0 (Linux; Android 16; Pixel 9 Pro XL; wv) AppleWebKit/537.36", { app: true, touch: 5 });
    expect(deviceLine()).toMatch(/^phone app \| /);
    device("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36", { fine: true, touch: 10 });
    expect(deviceLine()).toMatch(/^page in a browser \| .*pointer: mouse and touch \| /);
  });

  it("stays one line of a bounded length, whatever a controller calls itself", () => {
    device(PORTAL, { app: true, pads: [pad("x".repeat(5000), ""), null, pad("Second")] });
    const line = deviceLine();
    expect(line.length).toBeLessThanOrEqual(DEVICE_LINE_MAX);
    expect(line).not.toContain("\n");
    expect(padsLine([pad("A", ""), null, { ...pad("gone"), connected: false } as Gamepad])).toBe("A (no standard layout, 18 buttons, 4 axes)");
  });

  it("says so when the browser lets nobody read the controllers", () => {
    device(PORTAL, { app: true });
    (navigator as unknown as { getGamepads: () => never }).getGamepads = () => {
      throw new Error("not allowed");
    };
    expect(deviceLine()).toContain("controllers: not readable");
  });
});
