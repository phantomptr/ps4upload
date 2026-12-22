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
import "./restAfterJobs";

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
    ["Remote Play", { session: "streaming" }],
    ["a Play Room", { room: true }],
    ["a game", { app: true }],
    ["another browser's upload", { transfers: [{ addr: A, state: "running" }] }],
  ])("waits for %s to end", async (_what, busy) => {
    Object.assign(now, busy);
    finishUpload();
    await pass(5);
    expect(now.rested).toBe(0);
    Object.assign(now, { transfers: [], session: "idle", room: false, app: false });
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
