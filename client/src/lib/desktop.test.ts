import { afterEach, describe, expect, it, vi } from "vitest";

import { canShowInFolder } from "./desktop";

const asApp = (ua: string, touches = 0) => {
  vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
  vi.stubGlobal("navigator", { userAgent: ua, maxTouchPoints: touches });
};

describe("Show in folder", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("is offered in the computer app", () => {
    asApp("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15");
    expect(canShowInFolder()).toBe(true);
    asApp("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
    expect(canShowInFolder()).toBe(true);
  });

  it("is not offered on a phone or a tablet, where it does nothing", () => {
    asApp("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36");
    expect(canShowInFolder()).toBe(false);
    asApp("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15");
    expect(canShowInFolder()).toBe(false);
    // An iPad says it is a Mac, one that takes touches.
    asApp("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 5);
    expect(canShowInFolder()).toBe(false);
  });

  it("is not offered in a browser tab", () => {
    vi.stubGlobal("window", {});
    expect(canShowInFolder()).toBe(false);
  });
});
