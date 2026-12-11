import { beforeEach, describe, expect, it, vi } from "vitest";

const fan = { saved: null as number | null, ps4: 79, min: 60, max: 79, default: 79 };
const calls: string[] = [];
let offline = false;
vi.mock("../api/engine", () => ({
  getFanThreshold: vi.fn(async () => {
    if (offline) throw new Error("no answer");
    return { ...fan };
  }),
  setFanThreshold: vi.fn(async (_addr: string, c: number) => {
    calls.push(`set ${c}`);
    fan.saved = c;
  }),
  resetFanThreshold: vi.fn(async () => {
    calls.push("reset");
    fan.saved = null;
  }),
}));
const kept = new Map<string, string>();
vi.mock("../lib/safeStorage", () => ({
  safeGetItem: (k: string) => kept.get(k) ?? null,
  safeSetItem: (k: string, v: string) => void kept.set(k, v),
  safeRemoveItem: (k: string) => void kept.delete(k),
}));
vi.mock("./remotePlay", async () => {
  const { create } = await import("zustand");
  return { useRemotePlayStore: create(() => ({ stream: {} as object | null, target: { host: "ps4" } as { host: string } | null })) };
});

const { endLeftoverFanBoost, readFanBoost, useFanBoost } = await import("./fanBoost");
const { useRemotePlayStore } = await import("./remotePlay");
const store = useRemotePlayStore as unknown as { setState: (s: object) => void };
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  calls.length = 0;
  kept.clear();
  offline = false;
  fan.saved = null;
  useFanBoost.setState({ boost: null });
  store.setState({ stream: {}, target: { host: "ps4" } });
});

describe("fan boost", () => {
  it("cools the PS4 as far as its setting allows, and puts back what was there", async () => {
    fan.saved = 72;
    await useFanBoost.getState().start("ps4");
    expect(calls).toEqual(["set 60"]);
    expect(useFanBoost.getState().boost).toMatchObject({ host: "ps4", c: 60, saved: 72 });
    await useFanBoost.getState().stop();
    expect(calls).toEqual(["set 60", "set 72"]);
    expect(kept.size).toBe(0);
  });

  it("ends with the stream, back to the PS4's own setting when nothing was saved", async () => {
    await useFanBoost.getState().start("ps4");
    store.setState({ stream: null });
    await settle();
    expect(calls).toEqual(["set 60", "reset"]);
    expect(useFanBoost.getState().boost).toBeNull();
  });

  it("leaves a setting chosen meanwhile alone", async () => {
    await useFanBoost.getState().start("ps4");
    fan.saved = 70;
    await useFanBoost.getState().stop();
    expect(calls).toEqual(["set 60"]);
    expect(kept.size).toBe(0);
  });

  it("is put back the next time the app opens when the page was closed in the middle", async () => {
    await useFanBoost.getState().start("ps4");
    useFanBoost.setState({ boost: null });
    endLeftoverFanBoost();
    await settle();
    expect(calls).toEqual(["set 60", "reset"]);
    expect(kept.size).toBe(0);
  });

  it("keeps what to put back while the PS4 does not answer", async () => {
    await useFanBoost.getState().start("ps4");
    offline = true;
    await useFanBoost.getState().stop();
    expect(calls).toEqual(["set 60"]);
    expect(kept.size).toBe(1);
  });

  it("reads only a whole record", () => {
    expect(readFanBoost(null)).toBeNull();
    expect(readFanBoost("{")).toBeNull();
    expect(readFanBoost('{"host":"","c":60,"until":1}')).toBeNull();
    expect(readFanBoost('{"host":"a","c":60,"until":1}')).toEqual({ host: "a", c: 60, saved: null, until: 1 });
  });
});
