import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
// The engine's list of the same settings.
import api from "../../../engine/crates/ps4upload-engine/src/settings_api.rs?raw";

const store = vi.hoisted(() => new Map<string, string>());
const listeners = vi.hoisted(() => new Set<(k: string) => void>());
vi.mock("./safeStorage", () => {
  const wrote = (k: string) => listeners.forEach((f) => f(k));
  return {
    safeGetItem: (k: string) => store.get(k) ?? null,
    safeSetItem: (k: string, v: string) => (store.set(k, v), wrote(k)),
    safeRemoveItem: (k: string) => (store.delete(k), wrote(k)),
    storageClosed: () => false,
    onStorageWrite: (f: (k: string) => void) => (listeners.add(f), () => listeners.delete(f)),
  };
});
import { registerSettingReload } from "./liveSettings";
import { safeRemoveItem, safeSetItem } from "./safeStorage";
import {
  asDoc,
  isSecretKey,
  MESH_SHARED,
  readShared,
  SHARED,
  startSharedPrefs,
  syncPrefs,
  writeShared,
  type Doc,
  type Entries,
  type PrefsApi,
} from "./sharedPrefs";

const A = "ps4upload.library.folders";
const B = "ps4upload.saves.backupFolder";
const APP = "ps4upload.settings.v1";
const item = (id: string) => SHARED.find((s) => s.id === id)!;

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
    let own = new Map<string, string>();
    /** Runs with this browser's storage in place. */
    const as = async (f: () => unknown) => {
      store.clear();
      for (const [k, v] of own) store.set(k, v);
      await f();
      own = new Map(store);
    };
    return { get: (k: string) => own.get(k), as, set: (k: string, v: string) => as(() => store.set(k, v)), sync: (at: number) => as(() => syncPrefs(api, () => at)) };
  };
  return { api, browser, doc: () => doc };
}

beforeEach(() => {
  store.clear();
  listeners.clear();
});

describe("settings shared by the browsers of one engine", () => {
  it("the first browser hands its settings over and the next one takes them", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    await one.set(A, "pinned");
    await one.sync(10);
    await two.set(A, "its own");
    await two.sync(20);
    expect(two.get(A)).toBe("pinned");
  });

  it("a change goes to the others, the later one wins, and taking it away counts", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    await one.sync(10);
    await two.sync(11);
    await one.set(A, "x");
    await one.sync(20);
    await two.set(B, "y");
    await two.sync(30);
    await one.sync(40);
    expect([one.get(A), one.get(B), two.get(A), two.get(B)]).toEqual(["x", "y", "x", "y"]);
    await one.as(() => safeRemoveItem(A));
    await one.sync(50);
    await two.sync(60);
    expect(two.get(A)).toBeUndefined();
  });

  it("a browser whose clock is behind still has the last word when it is", async () => {
    const w = world();
    const [ahead, behind] = [w.browser(), w.browser()];
    await ahead.set(A, "1");
    await ahead.sync(9_000_000);
    await behind.sync(100);
    await behind.set(A, "2");
    await behind.sync(200);
    await ahead.sync(9_000_001);
    expect(ahead.get(A)).toBe("2");
  });

  it("saves again when another browser saved in between, losing neither", async () => {
    const w = world();
    const [one, two] = [w.browser(), w.browser()];
    await one.sync(1);
    await two.sync(2);
    await one.set(A, "x");
    w.api.meanwhile = () => {
      w.api.meanwhile = undefined;
      const d = w.doc();
      d.rev++;
      d.keys = { ...d.keys, "saves.folder": { v: "y", at: 5 } };
    };
    await one.sync(10);
    expect(w.doc().keys).toMatchObject({ "library.folders": { v: "x" }, "saves.folder": { v: "y" } });
    expect(one.get(B)).toBe("y");
  });

  it("what an earlier version shared stays: the same names, and its own times", async () => {
    const w = world();
    const one = w.browser();
    await w.api.put(0, { "nav.pinned": { v: '["/files"]', at: 500 }, "from.a.newer": { v: "z", at: 1 } });
    await one.set(APP, '{"theme":"light","pinnedNav":["/games"],"restAfterJobs":true}');
    await one.sync(1000);
    expect(JSON.parse(one.get(APP)!)).toEqual({ theme: "light", pinnedNav: ["/files"], restAfterJobs: true });
    expect(w.doc().keys).toMatchObject({ "power.rest_after_jobs": { v: "true" }, "from.a.newer": { v: "z" } });
  });

  it("a setting taken from elsewhere is read again at once by the store that owns it", async () => {
    const w = world();
    const seen: (string | null)[] = [];
    registerSettingReload([A], () => seen.push(store.get(A) ?? null));
    await w.api.put(0, { "library.folders": { v: "new", at: 5 } });
    await syncPrefs(w.api, () => 10);
    expect(seen).toEqual(["new"]);
  });

  it("takes nothing from an answer that is not one", () => {
    expect(() => asDoc({})).toThrow();
    expect(() => asDoc({ rev: 1 })).toThrow();
    expect(asDoc({ rev: 1, keys: { a: { v: 5, at: 1 }, b: { v: "x", at: 2 } } }).keys).toEqual({ b: { v: "x", at: 2 } });
  });
});

describe("while the app runs", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("a change is sent half a second after it is made, and one from elsewhere is not sent back", async () => {
    vi.useFakeTimers();
    const on = { addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => true };
    vi.stubGlobal("document", { ...on, visibilityState: "visible" });
    vi.stubGlobal("window", on);
    const w = world();
    const { stop, first } = startSharedPrefs(w.api);
    await first;
    safeSetItem(A, "x");
    safeSetItem(A, "xy");
    expect(w.doc().keys).toEqual({});
    await vi.advanceTimersByTimeAsync(600);
    expect(w.doc().keys["library.folders"].v).toBe("xy");
    expect(w.doc().rev).toBe(1);
    // Another browser's change arrives on the next look.
    await w.api.put(1, { ...w.doc().keys, "library.folders": { v: "theirs", at: Date.now() + 5000 } });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(store.get(A)).toBe("theirs");
    expect(w.doc().rev).toBe(2);
    stop();
  });
});

describe("what is shared", () => {
  it("is the engine's list of settings", () => {
    const list = api.slice(api.indexOf("const SETTINGS"), api.indexOf("\n];"));
    const keys = [...list.matchAll(/\bkey: "([^"]+)"/g)].map((m) => m[1]);
    expect(keys.sort()).toEqual(SHARED.map((s) => s.id).sort());
  });

  it("holds no secret, and no look of this device", () => {
    for (const s of SHARED) expect(isSecretKey(s.key), s.key).toBe(false);
    const fields = SHARED.map((s) => s.field);
    for (const own of ["theme", "uiScale", "toasts", "systemNotify", "keepAwake"]) expect(fields).not.toContain(own);
    for (const k of ["ps4upload.rooms.passes", "ps4upload.join.token.x", "ps4upload.pad.rt.x", "wake_credential"]) expect(isSecretKey(k)).toBe(true);
    for (const k of ["ps4upload.rp.keymap.v1", "ps4upload.rp_prefs.v1", "ps4upload.payloads.v1"]) expect(isSecretKey(k)).toBe(false);
  });

  it("does not send a folder on this computer to other devices", () => {
    const ids = MESH_SHARED.map((s) => s.id);
    for (const id of ["library.folders", "saves.folder", "package.output_dir", "payloads", "payloads.playlist"]) expect(ids).not.toContain(id);
    expect(ids).toContain("nav.pinned");
  });

  it("a field of the settings is read and written without touching the rest", () => {
    store.set(APP, '{"theme":"oled","keepPs4Awake":"off","restAfterJobs":false,"hiddenNav":[]}');
    for (const id of ["power.keep_ps4_awake", "power.rest_after_jobs", "nav.hidden", "files.start"]) expect(readShared(item(id)), id).toBeNull();
    writeShared(item("power.keep_ps4_awake"), "always");
    writeShared(item("power.rest_after_jobs"), "true");
    writeShared(item("nav.hidden"), '["/cheats"]');
    expect(JSON.parse(store.get(APP)!)).toEqual({ theme: "oled", keepPs4Awake: "always", restAfterJobs: true, hiddenNav: ["/cheats"] });
    for (const id of ["power.keep_ps4_awake", "power.rest_after_jobs", "nav.hidden"]) {
      writeShared(item(id), null);
      expect(readShared(item(id)), id).toBeNull();
    }
    writeShared(item("nav.hidden"), "{bad");
    expect(readShared(item("nav.hidden"))).toBeNull();
  });
});
