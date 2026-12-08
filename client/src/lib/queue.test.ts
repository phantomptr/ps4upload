import { describe, expect, it } from "vitest";
import type { QueueItem } from "../api/engine";
import { queueRows, uploadsToFollow } from "./queue";

const item = (id: string, status: QueueItem["status"], extra: Partial<QueueItem> = {}): QueueItem => ({
  id,
  console: "192.0.2.10",
  addr: "192.0.2.10",
  kind: "upload",
  label: id,
  status,
  request: {},
  runs: 0,
  info: {},
  progress: {},
  ...extra,
});

describe("uploadsToFollow", () => {
  it("running uploads and archives with a transfer nobody follows yet", () => {
    const items = [
      item("u", "running", { job: "t1" }),
      item("a", "running", { kind: "archive", job: "t2" }),
      item("f", "running", { job: "t3" }),
      item("w", "queued"),
      item("n", "running"),
      item("i", "running", { kind: "install", job: "7" }),
    ];
    expect(uploadsToFollow(items, (t) => t === "t3").map((i) => i.id)).toEqual(["u", "a"]);
  });
});

describe("queueRows", () => {
  it("running first, then the line, then what ended badly; done and cancelled left out", () => {
    const rows = queueRows([
      item("done", "done"),
      item("w1", "queued", { position: 0 }),
      item("bad", "failed"),
      item("run", "running"),
      item("w2", "paused", { position: 1 }),
      item("stop", "cancelled"),
      item("int", "interrupted"),
    ]);
    expect(rows.map((r) => r.item.id)).toEqual(["run", "w1", "w2", "bad", "int"]);
    expect(rows.find((r) => r.item.id === "w1")?.first).toBe(true);
  });

  it("offers what fits each item", () => {
    const [run, w1, w2, bad] = queueRows([
      item("run", "running"),
      item("w1", "queued", { position: 0 }),
      item("w2", "paused", { position: 1 }),
      item("bad", "failed"),
    ]);
    expect(run).toMatchObject({ canPause: true, canResume: false, canRemove: false, canMoveUp: false });
    expect(w1).toMatchObject({ canPause: true, canResume: false, canRemove: true, canMoveUp: false });
    expect(w2).toMatchObject({ canPause: false, canResume: true, canRemove: true, canMoveUp: true });
    expect(bad).toMatchObject({ canResume: true, canRemove: true, canMoveUp: false });
    // A running install cannot pause.
    const [inst] = queueRows([item("i", "running", { kind: "install" })]);
    expect(inst.canPause).toBe(false);
  });

  it("the first waiting item of each PS4", () => {
    const rows = queueRows([
      item("a", "queued", { position: 0 }),
      item("b", "queued", { position: 1 }),
      item("c", "queued", { position: 0, console: "192.0.2.11" }),
    ]);
    expect(rows.map((r) => r.first)).toEqual([true, false, true]);
  });
});
