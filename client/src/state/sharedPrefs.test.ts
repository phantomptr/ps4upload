import { beforeEach, describe, expect, it, vi } from "vitest";

const store = vi.hoisted(() => new Map<string, string>());
vi.mock("../lib/safeStorage", () => ({
  safeGetItem: (k: string) => store.get(k) ?? null,
  safeSetItem: (k: string, v: string) => void store.set(k, v),
  safeRemoveItem: (k: string) => void store.delete(k),
}));
import { asDoc, syncPrefs, type Doc, type Entries, type Items, type PrefsApi } from "./sharedPrefs";

/** An engine, and browsers that each have their own storage. */
function world() {
  let doc: Doc = { rev: 0, keys: {} };
  const api: PrefsApi & { meanwhile?: () => void } = {
    get: async () => structuredClone(doc),
    put: async (rev: number, keys: Entries) => {
      api.meanwhile?.();
      if (rev !== doc.rev) return false;
      doc = { rev: rev + 1, keys };
      return true;
    },
  };
  const browser = () => {
    const own = new Map<string, string>();
    const items: Items = Object.fromEntries(
      ["a", "b"].map((k) => [k, { get: () => own.get(k) ?? null, set: (v: string | null) => void (v === null ? own.delete(k) : own.set(k, v)) }]),
    );
    let meta = new Map<string, string>();
    const sync = async (at: number) => {
      store.clear();
      for (const [k, v] of meta) store.set(k, v);
      await syncPrefs(items, api, () => at);
      meta = new Map(store);
    };
    return { own, sync };
  };
  return { api, browser, doc: () => doc };
}

beforeEach(() => store.clear());

describe("settings shared by the browsers of one engine", () => {
  it("the first browser hands its settings over and the next one takes them", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    one.own.set("a", "pinned");
    await one.sync(10);
    two.own.set("a", "its own");
    await two.sync(20);
    expect(two.own.get("a")).toBe("pinned");
  });

  it("a change goes to the others, the later one wins, and taking it away counts", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    await one.sync(10);
    await two.sync(11);
    one.own.set("a", "x");
    await one.sync(20);
    two.own.set("b", "y");
    await two.sync(30);
    await one.sync(40);
    expect([...one.own.entries()].sort()).toEqual([...two.own.entries()].sort());
    one.own.delete("a");
    await one.sync(50);
    await two.sync(60);
    expect(two.own.has("a")).toBe(false);
  });

  it("a browser whose clock is behind still has the last word when it is", async () => {
    const w = world();
    const [ahead, behind] = [w.browser(), w.browser()];
    ahead.own.set("a", "1");
    await ahead.sync(9_000_000);
    await behind.sync(100);
    behind.own.set("a", "2");
    await behind.sync(200);
    await ahead.sync(9_000_001);
    expect(ahead.own.get("a")).toBe("2");
  });

  it("saves again when another browser saved in between, losing neither", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    await one.sync(1);
    await two.sync(2);
    one.own.set("a", "x");
    w.api.meanwhile = () => {
      w.api.meanwhile = undefined;
      const d = w.doc();
      d.rev++;
      d.keys = { ...d.keys, b: { v: "y", at: 5 } };
    };
    await one.sync(10);
    expect(w.doc().keys).toMatchObject({ a: { v: "x" }, b: { v: "y" } });
    expect(one.own.get("b")).toBe("y");
  });

  it("takes nothing from an answer that is not one", () => {
    expect(() => asDoc({})).toThrow();
    expect(() => asDoc({ rev: 1 })).toThrow();
    expect(asDoc({ rev: 1, keys: { a: { v: 5, at: 1 }, b: { v: "x", at: 2 } } }).keys).toEqual({ b: { v: "x", at: 2 } });
  });
});
