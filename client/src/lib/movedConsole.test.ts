import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { findMovedConsole, hostIdOf, LOOK_EVERY_MS, moveHostId, rememberHostIds, savedElsewhere, shouldLook } from "./movedConsole";

describe("a saved PS4 at a new address", () => {
  beforeEach(() => {
    const store = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => void store.set(k, v),
      },
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("remembers the ID of saved PS4s only, and forgets removed ones", () => {
    rememberHostIds(
      [
        { addr: "192.168.1.20", hostId: "AAAA" },
        { addr: "192.168.1.30", hostId: "BBBB" },
      ],
      ["192.168.1.20"],
    );
    expect(hostIdOf("192.168.1.20")).toBe("AAAA");
    expect(hostIdOf("192.168.1.30")).toBeUndefined();
    rememberHostIds([], []);
    expect(hostIdOf("192.168.1.20")).toBeUndefined();
  });

  it("moves the ID with the PS4", () => {
    rememberHostIds([{ addr: "10.0.0.5", hostId: "AAAA" }], ["10.0.0.5"]);
    moveHostId("10.0.0.5", "10.0.0.9");
    expect(hostIdOf("10.0.0.9")).toBe("AAAA");
    expect(hostIdOf("10.0.0.5")).toBeUndefined();
  });

  it("finds the same PS4 at another address", () => {
    const found = [
      { addr: "192.168.1.44", hostId: "AAAA" },
      { addr: "192.168.1.50", hostId: "CCCC" },
    ];
    expect(findMovedConsole("192.168.1.20", "AAAA", found, ["192.168.1.20"])).toBe("192.168.1.44");
  });

  it("offers nothing without a known ID, when it still answers where it was, or for another saved PS4", () => {
    const found = [{ addr: "192.168.1.44", hostId: "AAAA" }];
    expect(findMovedConsole("192.168.1.20", undefined, found, [])).toBeNull();
    expect(findMovedConsole("192.168.1.20", "BBBB", found, [])).toBeNull();
    expect(findMovedConsole("192.168.1.20", "AAAA", [...found, { addr: "192.168.1.20" }], [])).toBeNull();
    expect(findMovedConsole("192.168.1.20", "AAAA", found, ["192.168.1.44"])).toBeNull();
  });

  it("a found PS4 is a saved one that moved: not one to add again", () => {
    rememberHostIds([{ addr: "10.0.0.5", hostId: "AAAA" }], ["10.0.0.5"]);
    const f = { addr: "10.0.0.9", hostId: "AAAA" };
    expect(savedElsewhere(f, [f], ["10.0.0.5"])).toBe("10.0.0.5");
    // It answers at both (or the new one is on the list itself), or it says no ID.
    expect(savedElsewhere(f, [f, { addr: "10.0.0.5", hostId: "AAAA" }], ["10.0.0.5"])).toBeNull();
    expect(savedElsewhere(f, [f], ["10.0.0.5", "10.0.0.9"])).toBeNull();
    expect(savedElsewhere({ addr: "10.0.0.9" }, [], ["10.0.0.5"])).toBeNull();
    expect(savedElsewhere({ addr: "10.0.0.9", hostId: "BBBB" }, [], ["10.0.0.5"])).toBeNull();
  });

  it("looks only while the PS4 is down, every few minutes", () => {
    expect(shouldLook("up", undefined, 0)).toBe(false);
    expect(shouldLook("down", undefined, 0)).toBe(true);
    expect(shouldLook("down", 1000, 1000 + LOOK_EVERY_MS - 1)).toBe(false);
    expect(shouldLook("down", 1000, 1000 + LOOK_EVERY_MS)).toBe(true);
  });
});
