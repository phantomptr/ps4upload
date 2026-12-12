import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";
import type { Ps4Minion, Ps4MinionChange } from "./minion";
import {
  minionDefaultApplies,
  minionHandled,
  minionLangChange,
  minionNeedsReapply,
  minionOffForNew,
  minionRememberedOff,
  rememberMinion,
  resetMinionTending,
  setMinionOffForNew,
  tendPs4Minion,
  type MinionApi,
} from "./minionMemory";

const state = (over: Partial<Extract<Ps4Minion, { supported: true }>> = {}): Ps4Minion => ({
  supported: true,
  enabled: true,
  lan: false,
  lang: "en",
  port: 9133,
  running: true,
  urls: { ps4: "http://127.0.0.1:9133/", lan: null },
  ...over,
});

/** A stand-in engine: what the PS4 says, and the changes it was asked for. */
function fakeApi(start: Ps4Minion): MinionApi & { changes: Ps4MinionChange[] } {
  let now = start;
  const changes: Ps4MinionChange[] = [];
  return {
    changes,
    get: vi.fn(async () => now),
    set: vi.fn(async (_addr: string, change: Ps4MinionChange) => {
      changes.push(change);
      if (now.supported) now = { ...now, ...change };
      return now;
    }),
  };
}

beforeEach(() => {
  installWindowStub();
  resetMinionTending();
});
afterEach(() => vi.unstubAllGlobals());

describe("Minion's memory of the owner's choice", () => {
  it("remembers a PS4 turned off here, and forgets it when turned on by hand", () => {
    expect(minionRememberedOff("192.168.1.50")).toBe(false);
    rememberMinion(" 192.168.1.50 ", true);
    expect(minionRememberedOff("192.168.1.50")).toBe(true);
    expect(minionRememberedOff("192.168.1.51")).toBe(false);
    rememberMinion("192.168.1.50", false);
    expect(minionRememberedOff("192.168.1.50")).toBe(false);
  });

  it("turns it off again only when turned off here and the PS4 says on", () => {
    expect(minionNeedsReapply(true, state())).toBe(true);
    expect(minionNeedsReapply(false, state())).toBe(false);
    expect(minionNeedsReapply(true, state({ enabled: false }))).toBe(false);
    expect(minionNeedsReapply(true, { supported: false })).toBe(false);
  });

  it("follows the app's language only while Minion is on", () => {
    expect(minionLangChange(state({ lang: "" }), "de")).toEqual({ lang: "de" });
    expect(minionLangChange(state({ lang: "de" }), "de")).toBeNull();
    expect(minionLangChange(state({ enabled: false, lang: "" }), "de")).toBeNull();
    expect(minionLangChange({ supported: false }, "de")).toBeNull();
  });
});

describe("tending Minion when a PS4's helper connects", () => {
  it("turns Minion off again, once, on a PS4 that lost its settings", async () => {
    rememberMinion("192.168.1.50", true);
    const api = fakeApi(state());
    const s = await tendPs4Minion("192.168.1.50", "en", api);
    expect(api.changes).toEqual([{ enabled: false }]);
    expect(s).toMatchObject({ enabled: false });
    // Once per connection: not asked again.
    expect(await tendPs4Minion("192.168.1.50", "en", api)).toBeNull();
    expect(api.get).toHaveBeenCalledTimes(1);
    // Still remembered for the next time.
    expect(minionRememberedOff("192.168.1.50")).toBe(true);
  });

  it("leaves Minion on when nobody turned it off here, keeping the app's language", async () => {
    const api = fakeApi(state({ lang: "" }));
    await tendPs4Minion("192.168.1.50", "de", api);
    expect(api.changes).toEqual([{ lang: "de" }]);
  });

  it("asks nothing of an older helper", async () => {
    rememberMinion("192.168.1.50", true);
    const api = fakeApi({ supported: false });
    expect(await tendPs4Minion("192.168.1.50", "en", api)).toEqual({ supported: false });
    expect(api.changes).toEqual([]);
  });

  it("does nothing more when the PS4 cannot be asked", async () => {
    const api: MinionApi = {
      get: vi.fn(async () => {
        throw new Error("unreachable");
      }),
      set: vi.fn(),
    };
    expect(await tendPs4Minion("192.168.1.50", "en", api)).toBeNull();
    expect(api.set).not.toHaveBeenCalled();
  });
});

describe("Minion off on PS4s added from now on", () => {
  it("turns it off once on a new PS4, and leaves the ones already saved", async () => {
    setMinionOffForNew(true, ["192.168.1.50"]);
    expect(minionOffForNew()).toBe(true);
    // Saved before the switch went on: as it is.
    const saved = fakeApi(state());
    await tendPs4Minion("192.168.1.50", "en", saved);
    expect(saved.changes).toEqual([]);
    // New here: off, once.
    const fresh = fakeApi(state());
    await tendPs4Minion("192.168.1.60", "en", fresh);
    expect(fresh.changes).toEqual([{ enabled: false }]);
    expect(minionHandled("192.168.1.60")).toBe(true);
    // Turned back on by hand there: it stays on.
    rememberMinion("192.168.1.60", false);
    resetMinionTending();
    const again = fakeApi(state());
    await tendPs4Minion("192.168.1.60", "en", again);
    expect(again.changes).toEqual([]);
  });

  it("does nothing while the switch is off", async () => {
    expect(minionOffForNew()).toBe(false);
    const api = fakeApi(state());
    await tendPs4Minion("192.168.1.70", "en", api);
    expect(api.changes).toEqual([]);
    expect(minionDefaultApplies(false, false, state())).toBe(false);
    expect(minionDefaultApplies(true, true, state())).toBe(false);
    expect(minionDefaultApplies(true, false, { supported: false })).toBe(false);
  });
});
