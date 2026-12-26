import { beforeEach, describe, expect, it, vi } from "vitest";
import { installWindowStub } from "../test-utils/storage";

const request = vi.hoisted(() => vi.fn());
vi.mock("../api/engine", () => ({ request }));
const docs = vi.hoisted(() => new Map<string, { rev: number; doc: Record<string, unknown> }>());
vi.mock("../api/mesh", () => ({
  meshDocGet: async (_a: string, name: string) => ({ supported: true, rev: docs.get(name)?.rev ?? 0, doc: docs.get(name)?.doc ?? null }),
  meshDocPut: async (_a: string, name: string, base: number, doc: Record<string, unknown>) => {
    docs.set(name, { rev: base + 1, doc });
    return { supported: true, saved: true, rev: base + 1 };
  },
}));
import {
  applyBundle,
  buildBundle,
  CONSOLE_BUDGET,
  dailyBackup,
  listConsoleBackups,
  pickSlot,
  readBackup,
  removeConsoleBackup,
  RESTORED_KEY,
  saveConsoleBackup,
  trimBundle,
} from "./settingsBackup";

const local = () => window.localStorage;
beforeEach(() => {
  installWindowStub({ "ps4upload.lang": "de", "ps4upload.rp_prefs.v1": "{}", "ps4upload.rooms.passes": "hush", "ps4upload.join.token.x": "hush", "ps4upload.activity.v1": "[1]", other: "x" });
  docs.clear();
  request.mockReset().mockResolvedValue({ id: "1" });
});

describe("the backups the app keeps", () => {
  it("hold every setting, and no secret, history or other site's key", () => {
    expect(buildBundle("daily", "Mac").local_storage).toEqual({ "ps4upload.lang": "de", "ps4upload.rp_prefs.v1": "{}" });
  });

  it("restore: what it holds is set, what it lacks goes to its default, secrets and history stay", () => {
    const b = buildBundle();
    local().setItem("ps4upload.lang", "fr");
    local().setItem("ps4upload.tray.v1", "{}");
    applyBundle({ ...b, local_storage: { ...b.local_storage, "ps4upload.rooms.passes": "theirs", evil: "x" } });
    expect(local().getItem("ps4upload.lang")).toBe("de");
    expect(local().getItem("ps4upload.tray.v1")).toBeNull();
    expect(local().getItem("ps4upload.rooms.passes")).toBe("hush");
    expect(local().getItem("ps4upload.activity.v1")).toBe("[1]");
    expect(local().getItem("evil")).toBeNull();
    expect(local().getItem(RESTORED_KEY)).toBe("1");
  });

  it("restore: what was left out to fit on a PS4 stays as it is", () => {
    const b = buildBundle();
    local().setItem("ps4upload.tray.v1", "{}");
    applyBundle({ ...b, meta: { ...b.meta, dropped: ["ps4upload.tray.v1"] } });
    expect(local().getItem("ps4upload.tray.v1")).toBe("{}");
  });

  it("refuses what is no backup before it changes anything", () => {
    for (const bad of [null, {}, { local_storage: {} }, { local_storage: "x" }]) expect(() => applyBundle(bad)).toThrow();
    expect(local().getItem("ps4upload.lang")).toBe("de");
  });

  it("the daily one is taken once a day", async () => {
    await dailyBackup("192.0.2.1", "app", "Mac");
    await dailyBackup("192.0.2.1", "app", "Mac");
    expect(request).toHaveBeenCalledTimes(1);
    const list = await listConsoleBackups("192.0.2.1");
    expect(list.map((e) => [e.name, e.keys])).toEqual([["Mac", 2]]);
  });

  it("a PS4 keeps one copy of each app, cut to fit", async () => {
    local().setItem("ps4upload.files.folders.v1", "x".repeat(100_000));
    local().setItem("ps4upload.account_ids.v1", '{"192.0.2.1":{"1":{"id":"00ff","name":"Me"}}}');
    local().setItem("ps4upload.rooms.hidden", "[]");
    await saveConsoleBackup("192.0.2.1", "a", "Mac", buildBundle());
    await saveConsoleBackup("192.0.2.1", "a", "Mac", buildBundle());
    await saveConsoleBackup("192.0.2.1", "b", "Phone", buildBundle());
    const list = await listConsoleBackups("192.0.2.1");
    expect(list.map((e) => e.app).sort()).toEqual(["a", "b"]);
    expect(list[0].bundle.meta.dropped).toEqual(["ps4upload.files.folders.v1"]);
    // Whoever uses the PS4 can read it: only the settings a backup file carries.
    expect(Object.keys(list[0].bundle.local_storage).sort()).toEqual(["ps4upload.lang", "ps4upload.rp_prefs.v1"]);
    expect(JSON.stringify(trimBundle(buildBundle())).length).toBeLessThan(CONSOLE_BUDGET);
    expect(pickSlot([], "a")).toBe(1);
  });
});

describe("taking a copy off a PS4 again", () => {
  it("clears this app's copy and its line in the index, and leaves the others", async () => {
    await saveConsoleBackup("192.0.2.1", "a", "Mac", buildBundle());
    await saveConsoleBackup("192.0.2.1", "b", "Phone", buildBundle());
    expect(await removeConsoleBackup("192.0.2.1", "a")).toBe(true);
    expect(docs.get("backup-01")?.doc).toEqual({});
    expect((await listConsoleBackups("192.0.2.1")).map((e) => e.app)).toEqual(["b"]);
    const before = JSON.stringify([...docs]);
    expect(await removeConsoleBackup("192.0.2.1", "a")).toBe(true);
    expect(JSON.stringify([...docs])).toBe(before);
  });

  it("what lets a remembered device in is in no backup", () => {
    local().setItem("ps4upload.self.v1", "hush");
    local().setItem("ps4upload.own_consoles.v1", '{"192.0.2.1":""}');
    expect(Object.keys(buildBundle().local_storage)).toEqual(["ps4upload.lang", "ps4upload.rp_prefs.v1"]);
  });
});

describe("a backup file from before Play's settings moved", () => {
  const file = (format: number, items: Record<string, string>) => readBackup(JSON.stringify({ app: "ps4upload-settings", format, items }));

  it("is carried over again, and leaves the settings it never knew alone", () => {
    const r = file(2, { "ps4upload.lang": "de", "ps4upload.rp.quality.v1": "720" });
    if (!r.ok) throw new Error(r.reason);
    expect(r.reset).toContain("ps4upload.rp_prefs.v1");
    expect(r.reset).not.toContain("ps4upload.rp_pad_profiles.v1");
    const none = file(2, { "ps4upload.lang": "de" });
    expect(none.ok && none.reset).not.toContain("ps4upload.rp_prefs.v1");
  });

  it("a new one keeps the new settings it holds", () => {
    const r = file(3, { "ps4upload.rp.quality.v1": "720", "ps4upload.rp_prefs.v1": "{}" });
    expect(r.ok && r.reset).not.toContain("ps4upload.rp_prefs.v1");
  });
});
