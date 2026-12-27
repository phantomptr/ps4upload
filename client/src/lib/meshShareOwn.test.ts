import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";

const docs = vi.hoisted(() => new Map<string, { rev: number; doc: Record<string, unknown> }>());
const off = vi.hoisted(() => new Set<string>());
/** Called before a document is written. */
const onPut = vi.hoisted(() => ({ run: null as null | ((name: string) => void) }));
const calls = vi.hoisted(() => [] as string[]);
vi.mock("../api/mesh", () => ({
  meshDocGet: async (a: string, name: string) => {
    calls.push(`get ${a} ${name}`);
    if (off.has(a)) throw new Error("no answer");
    const d = docs.get(`${a} ${name}`);
    return { supported: true, rev: d?.rev ?? 0, doc: d?.doc ?? null };
  },
  meshDocPut: async (a: string, name: string, base: number, doc: Record<string, unknown>) => {
    calls.push(`put ${a} ${name}`);
    onPut.run?.(name);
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
  off.clear();
  onPut.run = null;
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

  it("what the person's other devices put there goes too when the switch goes off", async () => {
    const { share, own } = await app({ [HOME]: "" }, HOME);
    docs.set(`${HOME} state`, { rev: 3, doc: { v: 2, m: { "p:nav.pinned": { v: "[]", h: by("phone") }, "c:192.0.2.99": { v: null, h: by("phone") } } } });
    stop = share.startMeshShare();
    await settle();
    expect(Object.keys(docs.get(`${HOME} state`)?.doc.m as object)).toContain("p:nav.pinned");
    own.getState().set(HOME, false);
    await settle();
    expect(docs.get(`${HOME} state`)?.doc.m).toEqual({});
  });

  it("another person's PS4 that got the address keeps what is theirs", async () => {
    // Shared through while my PS4 was there; the switch went off while it didn't answer.
    const { share, own } = await app({}, HOME);
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [HOME]: "MINE" }));
    own.getState().set(HOME, true);
    stop = share.startMeshShare();
    await settle();
    off.add(HOME);
    own.getState().set(HOME, false);
    await settle();
    // Theirs answers at that address now, with things of their own and one of mine.
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [HOME]: "THEIRS" }));
    const theirs = { "p:nav.pinned": { v: "[1]", h: by("their-phone") }, "c:192.0.2.99": { v: 1, h: by("their-phone") } };
    docs.set(`${HOME} state`, { rev: 9, doc: { v: 2, m: { ...theirs, "p:lang": { v: "de", h: by("me") } } } });
    off.delete(HOME);
    await share.takeBack(HOME);
    expect(docs.get(`${HOME} state`)?.doc.m).toEqual(theirs);
  });

  it("what an older app put back is taken out again a day later", async () => {
    const mine = { rev: 3, doc: { v: 2, m: { "p:nav.pinned": { v: "[]", h: by("me") } } } };
    docs.set(`${FRIEND} state`, mine);
    const { share } = await app({}, HOME);
    await share.takeBack(FRIEND);
    expect(docs.get(`${FRIEND} state`)?.doc.m).toEqual({});
    docs.set(`${FRIEND} state`, mine);
    await share.takeBack(FRIEND);
    expect(docs.get(`${FRIEND} state`)?.doc.m).toEqual(mine.doc.m);
    const day = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 25 * 3600_000);
    await share.takeBack(FRIEND);
    day.mockRestore();
    expect(docs.get(`${FRIEND} state`)?.doc.m).toEqual({});
  });

  it("a PS4 that is removed from the list keeps nothing", async () => {
    const { share } = await app({ [HOME]: "" }, HOME);
    docs.set(`${HOME} backups`, { rev: 1, doc: { v: 1, list: [{ slot: 1, app: "me", name: "Mac", at: 1, keys: 1 }] } });
    docs.set(`${HOME} backup-01`, { rev: 1, doc: { app: "me", meta: {}, local_storage: { a: "b" } } });
    stop = share.startMeshShare();
    await settle();
    (await import("../state/forgetConsole")).forgetConsole(HOME);
    await settle();
    expect(docs.get(`${HOME} state`)?.doc.m).toEqual({});
    expect(docs.get(`${HOME} backup-01`)?.doc).toEqual({});
    // Once: a PS4 that is off the list is left alone.
    const looks = calls.length;
    window.dispatchEvent?.(new Event("focus"));
    await share.takeBack(FRIEND);
    await settle();
    expect(calls.slice(looks).filter((c) => c.includes(HOME))).toEqual([]);
  });

  it("one that doesn't answer when it is removed is told about, and cleared when it is back on the list", async () => {
    const { share, consoles } = await app({ [HOME]: "" }, HOME);
    stop = share.startMeshShare();
    await settle();
    off.add(HOME);
    (await import("../state/forgetConsole")).forgetConsole(HOME);
    await settle();
    const { useToasts } = await import("../state/toasts");
    expect(useToasts.getState().toasts.map((t) => t.text).join()).toContain(HOME);
    off.clear();
    consoles.getState().add(HOME);
    await share.takeBack(HOME);
    expect(docs.get(`${HOME} state`)?.doc.m).toEqual({});
  });

  it("a backup that is being written when the switch goes off does not stay", async () => {
    const { own } = await app({ [HOME]: "" }, HOME);
    const { saveConsoleBackup } = await import("./settingsBackup");
    const { isOwnConsole } = await import("../state/ownConsoles");
    onPut.run = (name) => {
      if (name !== "backup-01") return;
      onPut.run = null;
      own.getState().set(HOME, false);
      docs.set(`${HOME} backups`, { rev: 9, doc: { v: 1, list: [] } });
    };
    const bundle = { meta: { generated_at_ms: 5 }, local_storage: { a: "b" } } as never;
    expect(await saveConsoleBackup(HOME, "me", "Mac", bundle, () => isOwnConsole(HOME))).toBe(false);
    expect(docs.get(`${HOME} backup-01`)?.doc).toEqual({});
  });

  it("a mark made before the PS4's ID was known is not taken to another address", async () => {
    const { own } = await app({ [HOME]: "", [FRIEND]: "" }, HOME);
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [FRIEND]: "bb" }));
    own.getState().learnIds();
    expect(own.getState().own).toEqual({ [HOME]: "", [FRIEND]: "bb" });
    own.getState().move(HOME, "192.0.2.30");
    own.getState().move(FRIEND, "192.0.2.31");
    expect(own.getState().own).toEqual({ "192.0.2.31": "bb" });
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
