import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { parseQueueItem } from "../api/engine";

const engine = vi.hoisted(() => ({
  list: { items: [] as unknown[], consoles: [] as unknown[] },
  looks: 0,
  folder: "ok" as "ok" | "away",
  added: [] as string[],
  removed: [] as string[],
  deleted: [] as string[],
}));
vi.mock("../lib/onPs4Packages", async (orig) => ({
  ...(await orig<typeof import("../lib/onPs4Packages")>()),
  readAutoRemove: () => true,
}));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  listQueue: async () => {
    engine.looks++;
    return engine.list;
  },
  addToQueue: async (_addr: string, kind: string) => void engine.added.push(kind),
  removeQueueItem: async (id: string) => void engine.removed.push(id),
  listGames: async () => [],
  deletePath: async (_addr: string, path: string) => {
    engine.deleted.push(path);
    return "job1";
  },
  // The delete is taken, and fails on the PS4.
  waitForDelete: async () => {
    throw new Error("fs_delete_in_use_errno_16");
  },
}));
vi.mock("../lib/folderNames", () => ({
  namesIn: async () => {
    if (engine.folder === "away") throw new Error("no answer");
    return new Map();
  },
}));

const A = "192.0.2.10";
const item = (status: string) => parseQueueItem({ id: "i1", console: A, addr: A, kind: "install", label: "x", status, request: { src: "/x.pkg" } });

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
  vi.stubGlobal("window", { location: { origin: "http://x" } });
  Object.assign(engine, { list: { items: [], consoles: [] }, looks: 0, folder: "ok", added: [], removed: [], deleted: [] });
});
afterEach(() => vi.useRealTimers());

it("copying first takes the old item off only when the copy and its install are on the list", async () => {
  const { useInstallQueue } = await import("./installQueue");
  engine.folder = "away";
  useInstallQueue.getState().addByCopy(A, ["/pc/x.pkg"], "old");
  await vi.advanceTimersByTimeAsync(10);
  expect(engine.removed).toEqual([]);
  expect(useInstallQueue.getState().error).not.toBeNull();
  engine.folder = "ok";
  useInstallQueue.getState().addByCopy(A, ["/pc/x.pkg"], "old");
  await vi.advanceTimersByTimeAsync(10);
  expect(engine.added).toEqual(["upload", "install"]);
  expect(engine.removed).toEqual(["old"]);
});

it("reads the queue slowly while nothing in it can run, and at once after a change", async () => {
  const { startInstallQueue, useInstallQueue } = await import("./installQueue");
  engine.list = { items: [item("queued")], consoles: [{ console: A, state: "waiting", waitingFor: "console" }] };
  startInstallQueue();
  await vi.advanceTimersByTimeAsync(14_900);
  expect(engine.looks).toBe(1);
  await vi.advanceTimersByTimeAsync(200);
  expect(engine.looks).toBe(2);
  // The PS4 answers again and the install runs.
  engine.list = { items: [item("running")], consoles: [{ console: A, state: "running" }] };
  void useInstallQueue.getState().refresh();
  await vi.advanceTimersByTimeAsync(10);
  expect(engine.looks).toBe(3);
  await vi.advanceTimersByTimeAsync(4000);
  expect(engine.looks).toBe(5);
});

it("says when a copy could not be deleted after its install", async () => {
  const { useInstallQueue } = await import("./installQueue");
  const { useToasts } = await import("./toasts");
  const copy = (status: string) =>
    parseQueueItem({ id: "i2", console: A, addr: A, kind: "install", label: "x", status, request: { path: "/data/pkg/x.pkg" } });
  engine.list = { items: [copy("running")], consoles: [{ console: A, state: "running" }] };
  void useInstallQueue.getState().refresh();
  await vi.advanceTimersByTimeAsync(10);
  engine.list = { items: [copy("done")], consoles: [] };
  void useInstallQueue.getState().refresh();
  await vi.advanceTimersByTimeAsync(10);
  expect(engine.deleted).toEqual(["/data/pkg/x.pkg"]);
  const said = useToasts.getState().toasts.filter((t) => t.tone === "critical");
  expect(said.map((t) => t.text).join()).toContain("x.pkg");
});
