import { beforeEach, describe, expect, it } from "vitest";
import { useActivity } from "./activity";
import { noteMinionEvents, parseMinionEvents } from "./minionActivity";

beforeEach(() => useActivity.setState({ entries: [] }));

const events = parseMinionEvents({
  events: [
    { id: 1, at_ms: 1000, kind: "uninstall", label: "Alpha", addr: "192.168.1.50", ok: true },
    { id: 2, at_ms: 2000, kind: "payload", label: "elfldr", addr: "192.168.1.50", ok: false, error: "nothing answered" },
    { id: 3, at_ms: 3000, kind: "power", label: "x", addr: "", ok: true },
  ],
});

describe("Minion's events in Activity", () => {
  it("reads only the kinds Activity has", () => {
    expect(events.map((e) => e.kind)).toEqual(["uninstall", "payload"]);
    expect(parseMinionEvents(null)).toEqual([]);
  });

  it("the first look only learns; later ones become entries, failures with their words", () => {
    expect(noteMinionEvents(events, null)).toBe(2000);
    expect(useActivity.getState().entries).toHaveLength(0);
    expect(noteMinionEvents(events, 1000)).toBe(2000);
    const entries = useActivity.getState().entries;
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({ kind: "payload", label: "elfldr", outcome: "failed", error: "nothing answered" });
    expect(entries[0].detail).toBe("PS4Upload Minion");
  });
});
