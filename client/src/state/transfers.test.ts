import { describe, expect, it } from "vitest";
import type { Transfer } from "../api/engine";
import { initialTransfers, orderTransfers, transfersPace, transfersReducer, transfersSummary } from "./transfers";

const t = (id: string, state: Transfer["state"], speedBps = 0): Transfer => ({
  id,
  addr: "a",
  src: `/src/${id}`,
  dest: "/data",
  state,
  bytesDone: 0,
  bytesTotal: 0,
  filesDone: 0,
  filesTotal: 0,
  speedBps,
});

const TIMEOUT = { key: "err_timeout", details: "" };
const BUSY = { key: "err_busy", details: "busy" };

describe("transfersReducer", () => {
  it("a snapshot replaces the list and clears a poll error", () => {
    let s = transfersReducer(initialTransfers, { type: "poll_failed", error: TIMEOUT });
    expect(s).toMatchObject({ pollError: TIMEOUT, loaded: true });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "running")] });
    expect(s.pollError).toBeNull();
    expect(s.items.map((x) => x.id)).toEqual(["1"]);
  });

  it("a cancel stays pending until the transfer stops", () => {
    let s = transfersReducer(initialTransfers, { type: "snapshot", items: [t("1", "running")] });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "cancel" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "running")] });
    expect(s.pending).toEqual({ "1": "cancel" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "cancelled")] });
    expect(s.pending).toEqual({});
  });

  it("a retry stays pending until the transfer runs again", () => {
    let s = transfersReducer(initialTransfers, { type: "snapshot", items: [t("1", "failed")] });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "retry" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "failed")] });
    expect(s.pending).toEqual({ "1": "retry" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "queued")] });
    expect(s.pending).toEqual({});
  });

  it("a failed press clears pending and keeps its error until pressed again or gone", () => {
    let s = transfersReducer(initialTransfers, { type: "snapshot", items: [t("1", "failed")] });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "retry" });
    s = transfersReducer(s, { type: "action_failed", id: "1", error: BUSY });
    expect(s.pending).toEqual({});
    expect(s.actionError).toEqual({ "1": BUSY });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "failed")] });
    expect(s.actionError).toEqual({ "1": BUSY });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "retry" });
    expect(s.actionError).toEqual({});
    s = transfersReducer(s, { type: "action_failed", id: "1", error: BUSY });
    s = transfersReducer(s, { type: "snapshot", items: [] });
    expect(s.actionError).toEqual({});
  });

  it("orders active first, then finished newest first; sums running speed", () => {
    const items = [t("1", "done"), t("2", "running", 5), t("3", "failed"), t("4", "queued"), t("5", "running", 7)];
    expect(orderTransfers(items).map((x) => x.id)).toEqual(["2", "4", "5", "3", "1"]);
    expect(transfersSummary(items)).toMatchObject({ active: 3, failed: 1, speedBps: 12 });
  });

  it("a pause stays pending until the transfer stops; a paused one stays with the unfinished", () => {
    let s = transfersReducer(initialTransfers, { type: "snapshot", items: [t("1", "running")] });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "pause" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "running")] });
    expect(s.pending).toEqual({ "1": "pause" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "paused")] });
    expect(s.pending).toEqual({});
    const items = [t("1", "done"), t("2", "paused"), t("3", "running", 4)];
    expect(orderTransfers(items).map((x) => x.id)).toEqual(["2", "3", "1"]);
    expect(transfersSummary(items)).toMatchObject({ active: 1, failed: 0, speedBps: 4 });
  });

  it("send now settles once the transfer is marked or runs", () => {
    let s = transfersReducer(initialTransfers, { type: "snapshot", items: [t("1", "queued")] });
    s = transfersReducer(s, { type: "action_started", id: "1", action: "send_now" });
    s = transfersReducer(s, { type: "snapshot", items: [t("1", "queued")] });
    expect(s.pending).toEqual({ "1": "send_now" });
    s = transfersReducer(s, { type: "snapshot", items: [{ ...t("1", "queued"), sendNow: true }] });
    expect(s.pending).toEqual({});
  });
});

it("the list is asked for every second only while something is sent", () => {
  expect(transfersPace([t("1", "running"), t("2", "queued")], 2000)).toBe(1000);
  expect(transfersPace([t("1", "queued"), t("2", "paused")], 2000)).toBe(2000);
  expect(transfersPace([], 2000)).toBe(2000);
});
