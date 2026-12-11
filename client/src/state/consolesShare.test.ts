import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useConsolesStore, type SavedConsole } from "./consoles";
import { memoryStorage } from "../test-utils/storage";
import { asList, mergeConsoles, shareOnce, type ShareApi } from "./consolesShare";

const c = (addr: string, name?: string): SavedConsole => (name ? { addr, name } : { addr });

/** An engine, and a device's own storage to come back to. */
function engine(consoles: SavedConsole[] = [], rev = consoles.length ? 1 : 0) {
  const e = { rev, consoles };
  const api: ShareApi = {
    get: async () => ({ ...e }),
    put: async (base, list) => {
      if (base !== e.rev) return null;
      e.rev++;
      e.consoles = list;
      return e.rev;
    },
  };
  return { e, api };
}

const mine = () => useConsolesStore.getState().consoles.map((x) => x.addr);

describe("the shared list of PS4s", () => {
  beforeEach(() => {
    const kept = new Map<string, string>();
    const localStorage = {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => void kept.set(k, v),
      removeItem: (k: string) => void kept.delete(k),
    };
    vi.stubGlobal("localStorage", localStorage);
    vi.stubGlobal("window", { localStorage });
    useConsolesStore.setState({ consoles: [], selected: null });
  });

  it("a new browser takes the engine's list, and adds its own to it", async () => {
    const { e, api } = engine([c("10.0.0.1", "Living room")]);
    await shareOnce(api);
    expect(mine()).toEqual(["10.0.0.1"]);
    expect(useConsolesStore.getState().selected).toBe("10.0.0.1");
    useConsolesStore.getState().add("10.0.0.2");
    await shareOnce(api);
    expect(e.consoles.map((x) => x.addr)).toEqual(["10.0.0.1", "10.0.0.2"]);
  });

  it("a PS4 removed elsewhere goes here too, and does not come back", async () => {
    const { e, api } = engine();
    useConsolesStore.getState().add("10.0.0.1");
    useConsolesStore.getState().add("10.0.0.2");
    await shareOnce(api);
    e.rev++;
    e.consoles = [c("10.0.0.2")];
    await shareOnce(api);
    expect(mine()).toEqual(["10.0.0.2"]);
    useConsolesStore.getState().remove("10.0.0.2");
    await shareOnce(api);
    expect(e.consoles).toEqual([]);
  });

  it("an engine that lost its list takes nothing away", async () => {
    const first = engine();
    useConsolesStore.getState().add("10.0.0.1");
    await shareOnce(first.api);
    const { e, api } = engine();
    await shareOnce(api);
    expect(mine()).toEqual(["10.0.0.1"]);
    expect(e.consoles).toHaveLength(1);
  });

  it("someone who saved in between is merged with", async () => {
    const { e, api } = engine();
    useConsolesStore.getState().add("10.0.0.1");
    const put = api.put;
    let raced = false;
    await shareOnce({
      ...api,
      put: async (base, list) => {
        if (!raced) {
          raced = true;
          await put(e.rev, [c("10.0.0.9")]);
        }
        return put(base, list);
      },
    });
    expect(e.consoles.map((x) => x.addr)).toEqual(["10.0.0.9", "10.0.0.1"]);
    expect(mine()).toEqual(["10.0.0.9", "10.0.0.1"]);
  });

  it("names and order", () => {
    const base = [c("a", "A"), c("b", "B")];
    expect(mergeConsoles(base, [c("a", "Mine"), c("b", "B")], [c("a", "A"), c("b", "Theirs")])).toEqual([
      c("a", "Mine"),
      c("b", "Theirs"),
    ]);
    expect(mergeConsoles(base, [c("b", "B"), c("a", "A")], [...base, c("z")])).toEqual([c("b", "B"), c("a", "A"), c("z")]);
    // First met: the name the engine has stays when this one has none.
    expect(mergeConsoles([], [c("a")], [c("a", "A")])).toEqual([c("a", "A")]);
  });

  it("an answer that is not a list is never taken for an empty one", () => {
    for (const bad of [null, {}, { rev: 1 }, { rev: 1, consoles: [{}] }, "<html>"]) expect(() => asList(bad)).toThrow();
  });
});

describe("opening the app", () => {
  // Fresh each time: what opening the app starts runs for as long as the app does.
  let openConsolesShare: typeof import("./consolesShare").openConsolesShare;
  let useConsolesStore: typeof import("./consoles").useConsolesStore;
  let closeStorage: typeof import("../lib/safeStorage").closeStorage;
  const mine = () => useConsolesStore.getState().consoles.map((x) => x.addr);
  beforeEach(async () => {
    vi.resetModules();
    vi.useFakeTimers();
    vi.stubGlobal("window", { localStorage: memoryStorage(), location: { origin: "http://localhost:19310", pathname: "/", protocol: "http:", hostname: "localhost" } });
    ({ openConsolesShare } = await import("./consolesShare"));
    ({ useConsolesStore } = await import("./consoles"));
    ({ closeStorage } = await import("../lib/safeStorage"));
    vi.stubGlobal("document", { visibilityState: "visible", addEventListener: () => {} });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("a browser that was never here has the engine's PS4s before it shows", async () => {
    await openConsolesShare(engine([c("10.0.0.1")]).api);
    expect(mine()).toEqual(["10.0.0.1"]);
  });

  it("an engine that does not answer holds it up for a moment only", async () => {
    let open = false;
    const api: ShareApi = { get: () => new Promise(() => {}), put: async () => null };
    void openConsolesShare(api).then(() => (open = true));
    await vi.advanceTimersByTimeAsync(1400);
    expect(open).toBe(false);
    await vi.advanceTimersByTimeAsync(200);
    expect(open).toBe(true);
  });

  it("after a reset the list does not come back while the page still runs", async () => {
    const { api, e } = engine();
    await openConsolesShare(api);
    closeStorage();
    e.consoles = [c("10.0.0.1")];
    e.rev = 1;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(mine()).toEqual([]);
    useConsolesStore.getState().add("10.0.0.2");
    await vi.advanceTimersByTimeAsync(1000);
    expect(window.localStorage.getItem("ps4upload.consoles.v1")).toBe(null);
    expect(e.consoles.map((x) => x.addr)).toEqual(["10.0.0.1"]);
  });
});
