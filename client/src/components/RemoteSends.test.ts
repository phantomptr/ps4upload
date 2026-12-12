import { describe, expect, it } from "vitest";
import { parseRemoteSends, type RemoteSend } from "../api/engine";
import { actionsFor, savedAddr, visibleRemoteSends } from "./RemoteSends";

const send = (txId: string, cls: RemoteSend["cls"], updatedMs = 1, canTakeOver = true): RemoteSend => ({
  txId,
  from: "192.0.2.8:9130",
  to: "192.0.2.9:9130",
  src: "/data/Game",
  dest: "/data",
  ownerName: "Phone",
  mine: false,
  cls,
  bytesDone: 1,
  bytesTotal: 2,
  updatedMs,
  error: null,
  canTakeOver,
  canWatch: false,
});

describe("remote sends", () => {
  it("reads the engine's list", () => {
    const r = parseRemoteSends({
      supported: true,
      sends: [
        { tx_id: "ab", class: "running_elsewhere", owner_name: "Phone", can_take_over: true, bytes_done: 5 },
        { tx_id: "cd", class: "nonsense" },
      ],
    });
    expect(r.supported).toBe(true);
    expect(r.sends.map((s) => [s.txId, s.cls, s.canTakeOver, s.bytesDone])).toEqual([["ab", "running_elsewhere", true, 5]]);
  });

  it("leaves out this engine's own, each once, newest first", () => {
    const shown = visibleRemoteSends(
      { a: [send("1", "paused", 1), send("2", "mine"), send("3", "interrupted", 5)], b: [send("1", "paused", 1), send("4", "paused", 3)] },
      new Set(["4"]),
    );
    expect(shown.map((s) => [s.txId, s.console])).toEqual([
      ["3", "a"],
      ["1", "a"],
    ]);
  });

  it("offers Take over while it runs elsewhere, Resume here once it stopped", () => {
    expect(actionsFor(send("1", "running_elsewhere"))).toEqual(["take"]);
    expect(actionsFor(send("1", "running_elsewhere", 1, false))).toEqual([]);
    expect(actionsFor(send("1", "paused"))).toEqual(["resume"]);
    expect(actionsFor(send("1", "interrupted"))).toEqual(["resume"]);
    expect(actionsFor(send("1", "mine"))).toEqual([]);
  });

  it("uses this app's address for a PS4 it has saved", () => {
    expect(savedAddr("192.0.2.8:9130", [{ addr: "192.0.2.8" }])).toBe("192.0.2.8");
    expect(savedAddr("192.0.2.7:9130", [{ addr: "192.0.2.8" }])).toBe("192.0.2.7:9130");
  });
});
