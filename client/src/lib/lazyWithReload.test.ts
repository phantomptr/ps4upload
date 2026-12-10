import { describe, expect, it, vi } from "vitest";

import { importWithReload, isChunkLoadError } from "./lazyWithReload";

function deps(start = 1_000_000) {
  let now = start;
  const store = new Map<string, string>();
  return {
    now: () => now,
    advance: (ms: number) => void (now += ms),
    get: (k: string) => store.get(k) ?? null,
    set: (k: string, v: string) => void store.set(k, v),
    reload: vi.fn(),
    note: vi.fn(),
  };
}

const chunkError = () => new TypeError("Importing a module script failed.");

describe("a screen whose code could not be loaded", () => {
  it("knows the browsers' wordings", () => {
    expect(isChunkLoadError(new TypeError("Importing a module script failed."))).toBe(true);
    expect(isChunkLoadError(new TypeError("Failed to fetch dynamically imported module: http://x/a.js"))).toBe(true);
    expect(isChunkLoadError(new TypeError("error loading dynamically imported module"))).toBe(true);
    expect(isChunkLoadError(new Error("Cannot read properties of undefined"))).toBe(false);
  });

  it("passes a successful load straight through", async () => {
    const d = deps();
    await expect(importWithReload(async () => "screen", d)).resolves.toBe("screen");
    expect(d.reload).not.toHaveBeenCalled();
  });

  it("reloads the page once and never settles meanwhile", async () => {
    const d = deps();
    const pending = importWithReload(async () => {
      throw chunkError();
    }, d);
    await Promise.resolve();
    await Promise.resolve();
    expect(d.reload).toHaveBeenCalledTimes(1);
    expect(d.note).toHaveBeenCalledTimes(1);
    const settled = await Promise.race([
      pending.then(
        () => "settled",
        () => "settled",
      ),
      new Promise((r) => setTimeout(() => r("pending"), 20)),
    ]);
    expect(settled).toBe("pending");
  });

  it("shows the error instead of reloading in a loop", async () => {
    const d = deps();
    void importWithReload(async () => {
      throw chunkError();
    }, d);
    await Promise.resolve();
    await Promise.resolve();
    d.advance(5_000);
    await expect(
      importWithReload(async () => {
        throw chunkError();
      }, d),
    ).rejects.toThrow(/module script/);
    expect(d.reload).toHaveBeenCalledTimes(1);
  });

  it("does not reload for any other error", async () => {
    const d = deps();
    await expect(
      importWithReload(async () => {
        throw new Error("boom");
      }, d),
    ).rejects.toThrow("boom");
    expect(d.reload).not.toHaveBeenCalled();
  });
});
