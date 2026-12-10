import { describe, expect, it, vi } from "vitest";
import { installPolyfills, timeoutSignal, uuidV4 } from "./polyfills";

describe("polyfills for an older WebKit (#765)", () => {
  it("AbortSignal.timeout aborts after the time, as a TimeoutError", async () => {
    const s = timeoutSignal(10);
    expect(s.aborted).toBe(false);
    await new Promise((r) => setTimeout(r, 30));
    expect(s.aborted).toBe(true);
    expect((s.reason as { name?: string }).name).toBe("TimeoutError");
  });

  it("is installed where missing and left alone where present", () => {
    const fakeSignal = function () {} as unknown as typeof AbortSignal;
    const fakeCrypto = { getRandomValues: (b: Uint8Array) => b.fill(7) } as unknown as Crypto;
    const g = { AbortSignal: fakeSignal, crypto: fakeCrypto } as unknown as typeof globalThis;
    installPolyfills(g);
    expect(typeof (g.AbortSignal as unknown as { timeout: unknown }).timeout).toBe("function");
    expect(g.crypto.randomUUID()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    const mine = () => "kept";
    const g2 = { AbortSignal: Object.assign(function () {}, { timeout: mine }), crypto: undefined } as unknown as typeof globalThis;
    installPolyfills(g2);
    expect((g2.AbortSignal as unknown as { timeout: unknown }).timeout).toBe(mine);
  });

  it("copies on a page with no clipboard of its own (http), and leaves one that is there", async () => {
    const box = { style: {}, select: vi.fn(), remove: vi.fn(), value: "" };
    const doc = {
      createElement: () => box,
      activeElement: null,
      body: { appendChild: vi.fn() },
      execCommand: vi.fn(() => true),
    };
    vi.stubGlobal("document", doc);
    const g = { navigator: {} } as unknown as typeof globalThis;
    installPolyfills(g);
    await g.navigator.clipboard.writeText("hello");
    expect(box.value).toBe("hello");
    expect(box.remove).toHaveBeenCalled();
    doc.execCommand.mockReturnValue(false);
    await expect(g.navigator.clipboard.writeText("x")).rejects.toThrow();
    vi.unstubAllGlobals();
    const own = { writeText: async () => undefined };
    const g2 = { navigator: { clipboard: own } } as unknown as typeof globalThis;
    installPolyfills(g2);
    expect(g2.navigator.clipboard).toBe(own);
  });

  it("makes version 4 ids", () => {
    const id = uuidV4((b) => void b.fill(255));
    expect(id).toBe("ffffffff-ffff-4fff-bfff-ffffffffffff");
  });
});
