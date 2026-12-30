import { afterEach, beforeEach, expect, it, vi } from "vitest";

const engine = vi.hoisted(() => ({ list: [] as { id: string; state: string }[] }));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  listTransfers: async () => engine.list.map((t) => ({ bytesDone: 0, bytesTotal: 0, ...t })),
}));

import { useActivity } from "./activity";
import { clearUsbSaves, runUsbSaves, useUsbSavesRuns } from "./usbSavesRun";

const run = () => useUsbSavesRuns.getState().byAddr.a;
const item = (label: string, transfers: string[], skipped = 0) => ({ label, detail: "/mnt/usb0", go: async () => ({ transfers, skipped }) });

beforeEach(() => {
  vi.useFakeTimers();
  useUsbSavesRuns.setState({ byAddr: {} });
  useActivity.setState({ entries: [] });
});
afterEach(() => vi.useRealTimers());

it("a save is done when its uploads are, not when they have been started", async () => {
  engine.list = [{ id: "1", state: "running" }, { id: "2", state: "queued" }];
  const all = runUsbSaves("a", "backup", [item("A", ["1"]), item("B", ["2"])]);
  await vi.advanceTimersByTimeAsync(3000);
  expect(run()).toMatchObject({ done: 0, failed: 0, over: false });
  engine.list = [{ id: "1", state: "done" }, { id: "2", state: "running" }];
  await vi.advanceTimersByTimeAsync(1000);
  expect(run()).toMatchObject({ done: 1, over: false });
  engine.list = [{ id: "1", state: "done" }, { id: "2", state: "failed" }];
  await vi.advanceTimersByTimeAsync(1000);
  await all;
  expect(run()).toMatchObject({ done: 1, failed: 1, over: true });
  expect(run().why).not.toBe("");
  clearUsbSaves("a");
  expect(run()).toBeUndefined();
});

it("a game nobody's saves were sent of, and uploads no longer listed, are not done", async () => {
  engine.list = [];
  const all = runUsbSaves("a", "backup", [item("A", [], 2), item("B", ["1"], 1)]);
  await vi.advanceTimersByTimeAsync(1000);
  await all;
  expect(run()).toMatchObject({ done: 0, failed: 2, skipped: 3, over: true });
  expect(useActivity.getState().entries.map((e) => [e.label, e.outcome])).toEqual([["B", "stopped"], ["A", "failed"]]);
});
