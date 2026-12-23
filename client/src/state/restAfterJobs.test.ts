import { beforeEach, describe, expect, it, vi } from "vitest";

const A = "192.0.2.10";
const now = vi.hoisted(() => ({ transfers: [] as unknown[], session: "idle", room: false, app: false, down: false, rested: 0 }));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  listTransfers: async () => now.transfers,
  getRunningApp: async () => {
    if (now.down) throw new Error("no answer");
    return { running: now.app, appId: 0 };
  },
  request: async () => ({ open: now.room }),
  powerControl: async () => void now.rested++,
}));
vi.mock("../api/remotePlay", () => ({ rpStatus: async () => ({ session: now.session }) }));

import { MAX_UNKNOWN, REST_DELAY_MS } from "../lib/restAfterJobs";
import { useActivity } from "./activity";
import { useConsoleSettingsStore } from "./consoleSettings";
import { LOOKS_AFTER_PLAY } from "./restAfterJobs";

const finishUpload = () => {
  const { start, finish } = useActivity.getState();
  finish(start("upload", "Game.pkg", { addr: A }), "done");
};
const pass = (times = 1) => vi.advanceTimersByTimeAsync(REST_DELAY_MS * times);

describe("rest mode after the uploads", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    Object.assign(now, { transfers: [], session: "idle", room: false, app: false, down: false, rested: 0 });
    useConsoleSettingsStore.setState({ byConsole: { [A]: { restAfterJobs: true } } });
  });

  it("comes once nothing uses the PS4", async () => {
    finishUpload();
    await pass();
    expect(now.rested).toBe(1);
  });

  it.each([
    ["Remote Play", { session: "streaming" }, LOOKS_AFTER_PLAY],
    ["a Play Room", { room: true }, LOOKS_AFTER_PLAY],
    ["a game", { app: true }, LOOKS_AFTER_PLAY],
    ["another browser's upload", { transfers: [{ addr: A, state: "running" }] }, 1],
  ])("waits for %s to end", async (_what, busy, looks) => {
    Object.assign(now, busy);
    finishUpload();
    await pass(5);
    expect(now.rested).toBe(0);
    Object.assign(now, { transfers: [], session: "idle", room: false, app: false });
    await pass(looks - 1);
    expect(now.rested).toBe(0);
    await pass();
    expect(now.rested).toBe(1);
  });

  it("waits for a download that goes on after the upload", async () => {
    const { start, finish } = useActivity.getState();
    const download = start("download", "Save.zip", { addr: A });
    finishUpload();
    await pass(5);
    expect(now.rested).toBe(0);
    finish(download, "done");
    await pass();
    expect(now.rested).toBe(1);
  });

  it("does not come between two games", async () => {
    now.app = true;
    finishUpload();
    await pass(200);
    now.app = false;
    await pass(LOOKS_AFTER_PLAY - 1);
    now.app = true;
    await pass();
    now.app = false;
    await pass(LOOKS_AFTER_PLAY - 1);
    expect(now.rested).toBe(0);
    await pass();
    expect(now.rested).toBe(1);
  });

  it("does not guess: no answer is looked at again, and given up after a while", async () => {
    now.down = true;
    finishUpload();
    await pass(3);
    now.down = false;
    await pass();
    expect(now.rested).toBe(1);
    now.down = true;
    finishUpload();
    await pass(MAX_UNKNOWN);
    now.down = false;
    await pass(3);
    expect(now.rested).toBe(1);
  });
});
