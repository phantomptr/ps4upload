import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const ps4 = vi.hoisted(() => ({ jobs: [] as Record<string, unknown>[], down: false, there: [] as string[], backup: null as null | Record<string, unknown>, upload: "paused", looks: 0 }));
const fetchPs4 = async (url: string) => {
  // No real Response: reading one needs turns of the real event loop, which the fake clock does not wait for.
  const answer = (status: number, body: unknown) => ({ ok: status < 300, status, headers: new Headers(), text: async () => JSON.stringify(body) });
  if (ps4.down) throw new TypeError("Failed to fetch");
  if (url.endsWith("/api/transfers")) {
    ps4.looks++;
    return answer(200, { transfers: [{ id: "t1", addr: A, src: "/x", dest: "/y", state: ps4.upload }] });
  }
  if (url.includes("/api/ps4/jobs")) return answer(200, { jobs: ps4.jobs });
  if (url.includes("/api/ps4/backup/")) return ps4.backup ? answer(200, ps4.backup) : answer(404, { error: "no such backup", reason: "not_found" });
  const path = new URL(url, "http://x").searchParams.get("path") ?? "";
  return ps4.there.includes(path) ? answer(200, { name: "x", kind: "file", size: 1, mtime: 1 }) : answer(404, { error: "no", reason: "not_found" });
};

const stored = new Map<string, string>();
const localStorage = {
  getItem: (k: string) => stored.get(k) ?? null,
  setItem: (k: string, v: string) => void stored.set(k, v),
  removeItem: (k: string) => void stored.delete(k),
};

const KEY = "ps4upload.activity.v1";
const A = "192.0.2.10";
/** The history as a page that is loaded now finds it. */
const load = async () => {
  vi.resetModules();
  return import("./activity");
};
const job = (state: string, over = {}) => ({ id: "j1", kind: "copy", state, done: 5, total: 10, ...over });

beforeEach(() => {
  stored.clear();
  vi.stubGlobal("fetch", fetchPs4);
  vi.stubGlobal("window", { localStorage, location: { origin: "http://x" } });
  vi.useFakeTimers();
  Object.assign(ps4, { jobs: [], down: false, there: [], backup: null, upload: "paused", looks: 0 });
});
afterEach(() => vi.useRealTimers());

describe("a job on the PS4, with no screen looking", () => {
  it("ends its entry when it ends there, a missed answer in between or not", async () => {
    const { followJob, useActivity, usePs4Jobs } = await load();
    const id = useActivity.getState().start("copy", "game", { addr: A });
    ps4.jobs = [job("running")];
    void followJob(id, { addr: A, id: "j1" });
    await vi.advanceTimersByTimeAsync(100);
    const entry = () => useActivity.getState().entries[0];
    expect(entry()).toMatchObject({ outcome: "running", bytes: 5, totalBytes: 10 });
    expect(useActivity.getState().stoppable[id]).toBe(true);
    ps4.down = true;
    await vi.advanceTimersByTimeAsync(1500);
    expect(entry().outcome).toBe("running");
    ps4.down = false;
    ps4.jobs = [job("done", { done: 10 })];
    await vi.advanceTimersByTimeAsync(1000);
    expect(entry()).toMatchObject({ outcome: "done", bytes: 10 });
    expect(usePs4Jobs.getState().byAct[id].end).toEqual({ outcome: "done" });
  });

  it.each([
    [job("cancelled"), "stopped"],
    [job("failed", { error: "no space" }), "failed"],
  ])("%o is %s", async (j, outcome) => {
    const { followJob, useActivity } = await load();
    const id = useActivity.getState().start("copy", "game", { addr: A });
    ps4.jobs = [j];
    await followJob(id, { addr: A, id: "j1" });
    expect(useActivity.getState().entries[0].outcome).toBe(outcome);
  });

  it("one no longer listed is not known, but for a move whose paths say it is over", async () => {
    const { followJob, useActivity } = await load();
    const end = async (move?: { from: string; to: string }) => {
      const id = useActivity.getState().start("move", "game", { addr: A });
      await followJob(id, { addr: A, id: "j1", move });
      const { outcome, errorKey } = useActivity.getState().entries[0];
      return [outcome, errorKey];
    };
    ps4.there = ["/mnt/usb0/a"];
    expect(await end()).toEqual(["failed", "err_job_unknown"]);
    expect(await end({ from: "/data/a", to: "/mnt/usb0/a" })).toEqual(["done", undefined]);
    ps4.there = ["/mnt/usb0/a", "/data/a"];
    expect(await end({ from: "/data/a", to: "/mnt/usb0/a" })).toEqual(["failed", "err_job_unknown"]);
  });

  it("is followed again after the page was loaded again", async () => {
    stored.set(
      KEY,
      JSON.stringify([{ id: "e", kind: "copy", label: "game", addr: A, startedAt: 1, endedAt: null, outcome: "running", job: { addr: A, id: "j1" } }]),
    );
    ps4.jobs = [job("running")];
    const { useActivity } = await load();
    expect(useActivity.getState().entries[0].outcome).toBe("running");
    ps4.jobs = [job("done")];
    await vi.advanceTimersByTimeAsync(1000);
    expect(useActivity.getState().entries[0].outcome).toBe("done");
  });
});

describe("a copy of a whole PS4, with no screen looking", () => {
  const status = (state: string) => ({ id: "b1", state, step: "saves", files: 2, bytes: 7, folder: "/x", skipped: [], saves_missing: [] });

  it("ends its entry when the engine is done, and when the engine forgot it", async () => {
    const { followConsoleBackup, useActivity, useConsoleBackups } = await load();
    const start = () => useActivity.getState().start("console_backup", A, { addr: A });
    const one = start();
    ps4.backup = status("running");
    void followConsoleBackup(one, "b1");
    await vi.advanceTimersByTimeAsync(1500);
    expect(useActivity.getState().entries[0].outcome).toBe("running");
    ps4.backup = status("done");
    await vi.advanceTimersByTimeAsync(1000);
    expect(useActivity.getState().entries[0]).toMatchObject({ outcome: "done", bytes: 7 });
    const two = start();
    ps4.backup = status("running");
    void followConsoleBackup(two, "b1");
    await vi.advanceTimersByTimeAsync(1500);
    ps4.backup = null;
    await vi.advanceTimersByTimeAsync(1000);
    expect(useActivity.getState().entries[0].outcome).toBe("failed");
    expect(useConsoleBackups.getState().byAct[two].state).toBe("failed");
  });
});

it("a paused upload is looked at slowly, and at once when it goes on", async () => {
  const { followTransfers, pollActivityNow, useActivity } = await load();
  followTransfers(useActivity.getState().start("upload", "x", { addr: A }), ["t1"]);
  await vi.advanceTimersByTimeAsync(14_000);
  expect(ps4.looks).toBe(1);
  ps4.upload = "running";
  pollActivityNow();
  await vi.advanceTimersByTimeAsync(3100);
  expect(ps4.looks).toBe(4);
  ps4.upload = "done";
  await vi.advanceTimersByTimeAsync(1500);
  expect(useActivity.getState().entries[0].outcome).toBe("done");
});
