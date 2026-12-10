import { beforeEach, describe, expect, it, vi } from "vitest";
import { useConsolesStore, type SavedConsole } from "./consoles";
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
