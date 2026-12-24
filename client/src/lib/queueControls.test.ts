import { describe, expect, it } from "vitest";
import { parseQueueItem, parseTransfer, type QueueItem, type Transfer } from "../api/engine";
import { moves, queuePlan } from "./queueControls";

const item = (id: string, o: Record<string, unknown>) =>
  parseQueueItem({ id, console: "ps4", addr: "ps4", kind: "install", label: id, status: "queued", ...o }) as QueueItem;
const transfer = (id: string, state: string, addr = "ps4") =>
  parseTransfer({ id, addr, src: "/a", dest: "/data", state, bytes_done: 0, bytes_total: 1, files_done: 0, files_total: 1, speed_bps: 0 }) as Transfer;

describe("the queue's presses", () => {
  const queue = [
    item("running-install", { status: "running" }),
    item("running-upload", { kind: "upload", status: "running", job: "t1" }),
    item("waiting", {}),
    item("paused", { status: "paused" }),
    item("waits-for-game", { status: "paused", code: "game_not_installed" }),
    item("failed-install", { status: "failed" }),
    item("failed-upload", { kind: "upload", status: "failed" }),
    item("done", { status: "done" }),
    item("other-ps4", { addr: "another", console: "another" }),
  ];
  // t1 is the queue's own upload; t4 goes to another PS4.
  const transfers = [transfer("t1", "running"), transfer("t2", "running"), transfer("t3", "paused"), transfer("t4", "queued", "another")];
  const plan = queuePlan(queue, transfers, "ps4");

  it("Stop leaves a running install alone, and presses an upload once", () => {
    expect(plan.pauseItems).toEqual(["running-upload", "waiting"]);
    expect(plan.pauseTransfers).toEqual(["t2"]);
  });
  it("Start resumes only what is paused, and not what waits for its game", () => {
    expect(plan.resumeItems).toEqual(["paused"]);
    expect(plan.resumeTransfers).toEqual(["t3"]);
  });
  it("Retry is about uploads", () => {
    expect(plan.retryItems).toEqual(["failed-upload"]);
  });
  it("Clear all keeps a running install and the other PS4's line", () => {
    expect(plan.removeItems).toEqual(["running-upload", "waiting", "paused", "waits-for-game", "failed-install", "failed-upload", "done"]);
    expect(plan.cancelTransfers).toEqual(["t2", "t3"]);
  });
  it("counts each thing once", () => {
    expect(plan.counts).toEqual({ running: 3, waiting: 4, failed: 2, done: 1 });
  });
});

describe("moving a waiting item", () => {
  const q = [
    item("a", { position: 0 }),
    item("b", { position: 1, status: "paused" }),
    item("c", { position: 2 }),
    item("r", { status: "running" }),
    item("x", { position: 9, console: "another" }),
  ];
  it("goes up and down inside its own PS4's line", () => {
    expect(moves(q, "a")).toEqual({ up: null, down: 1 });
    expect(moves(q, "b")).toEqual({ up: 0, down: 2 });
    expect(moves(q, "c")).toEqual({ up: 1, down: null });
    expect(moves(q, "r")).toEqual({ up: null, down: null });
  });
});
