import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";

const docs = vi.hoisted(() => new Map<string, { rev: number; doc: Record<string, unknown> }>());
const calls = vi.hoisted(() => [] as string[]);
vi.mock("../api/mesh", () => ({
  meshDocGet: async (a: string, name: string) => {
    calls.push(`get ${a} ${name}`);
    const d = docs.get(`${a} ${name}`);
    return { supported: true, rev: d?.rev ?? 0, doc: d?.doc ?? null };
  },
  meshDocPut: async (a: string, name: string, base: number, doc: Record<string, unknown>) => {
    calls.push(`put ${a} ${name}`);
    docs.set(`${a} ${name}`, { rev: base + 1, doc });
    return { supported: true, saved: true, rev: base + 1 };
  },
}));
vi.mock("../api/engine", () => ({ request: vi.fn().mockResolvedValue({}), EngineError: class extends Error {} }));

const HOME = "192.0.2.10";
const FRIEND = "192.0.2.20";
const by = (d: string) => ({ t: 5, c: 0, d });

async function app(own: Record<string, string>, selected: string) {
  vi.resetModules();
  installWindowStub({
    "ps4upload.consoles.v1": JSON.stringify({ consoles: [{ addr: HOME, name: "Home" }, { addr: FRIEND, name: "Friend" }], selected }),
    "ps4upload.mesh_state.v1": JSON.stringify({ device: "me", clock: { t: 1, c: 0 }, m: {} }),
    "ps4upload.own_consoles.v1": JSON.stringify(own),
  });
  Object.assign(window, { addEventListener: () => {}, removeEventListener: () => {} });
  const { useConsoleStatusStore } = await import("../state/consoleStatus");
  const up = { light: "up" } as never;
  useConsoleStatusStore.setState({ byAddr: { [HOME]: up, [FRIEND]: up } });
  const share = await import("./meshShare");
  return { share, own: (await import("../state/ownConsoles")).useOwnConsoles, consoles: (await import("../state/consoles")).useConsolesStore };
}

let stop: (() => void) | undefined;
beforeEach(() => {
  docs.clear();
  calls.length = 0;
});
afterEach(() => stop?.());
const settle = () => new Promise((r) => setTimeout(r, 30));

describe("what goes onto a PS4", () => {
  it("nothing, as the app comes; and nothing is taken from it", async () => {
    docs.set(`${FRIEND} state`, { rev: 3, doc: { v: 2, m: { "c:192.0.2.99": { v: 1, h: by("theirs") } } } });
    const { share, consoles } = await app({}, FRIEND);
    stop = share.startMeshShare();
    await settle();
    expect(calls.filter((c) => c.startsWith("put"))).toEqual([]);
    expect(consoles.getState().consoles.map((c) => c.addr)).toEqual([HOME, FRIEND]);
    // Looked at once, then left alone.
    const looks = calls.length;
    await share.takeBack(FRIEND);
    expect(calls.length).toBe(looks);
  });

  it("what it put there before is taken out, and what others wrote stays", async () => {
    const m = {
      [`c:${HOME}`]: { v: 1, h: by("my-phone") },
      [`c:${HOME}:name`]: { v: "Home", h: by("my-phone") },
      "p:nav.pinned": { v: "[]", h: by("me") },
      "p:consoles.settings": { v: JSON.stringify({ [HOME]: {} }), h: by("my-phone") },
      "c:192.0.2.99": { v: 1, h: by("theirs") },
    };
    docs.set(`${FRIEND} state`, { rev: 3, doc: { v: 2, m } });
    docs.set(`${FRIEND} backups`, { rev: 1, doc: { v: 1, list: [{ slot: 1, app: "me", name: "Mac", at: 1, keys: 1 }] } });
    docs.set(`${FRIEND} backup-01`, { rev: 1, doc: { app: "me", meta: {}, local_storage: { a: "b" } } });
    const { share } = await app({}, HOME);
    stop = share.startMeshShare();
    await settle();
    expect(docs.get(`${FRIEND} state`)?.doc.m).toEqual({ "c:192.0.2.99": m["c:192.0.2.99"] });
    expect(docs.get(`${FRIEND} backup-01`)?.doc).toEqual({});
    expect(docs.get(`${FRIEND} backups`)?.doc.list).toEqual([]);
  });

  it("the list goes onto one that is marked as only this person's, and off it again", async () => {
    const { share, own } = await app({}, HOME);
    stop = share.startMeshShare();
    await settle();
    expect(docs.size).toBe(0);
    own.getState().set(HOME, true);
    await settle();
    expect(Object.keys(docs.get(`${HOME} state`)?.doc.m as object)).toContain(`c:${FRIEND}`);
    expect([...docs.keys()]).toEqual([`${HOME} state`]);
    own.getState().set(HOME, false);
    await settle();
    expect(docs.get(`${HOME} state`)?.doc.m).toEqual({});
  });

  it("another PS4 at the same address is not the one that was marked", async () => {
    await app({ [HOME]: "aa" }, HOME);
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [HOME]: "bb" }));
    const { isOwnConsole } = await import("../state/ownConsoles");
    expect(isOwnConsole(HOME)).toBe(false);
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [HOME]: "aa" }));
    expect(isOwnConsole(HOME)).toBe(true);
  });
});
