import { describe, expect, it } from "vitest";

import type { PlayHistory } from "../api/engine";
import { periodRange, playCard, playDays, playPeriods } from "./playCard";

const NOW = new Date(2026, 11, 23, 20, 0);
const at = (...d: [number, number, number, number]) => new Date(...d).getTime();
const counted = (titleId: string, secs: number, name?: string) => ({ titleId, name, secs, total: secs, chosen: false });
const h: PlayHistory = {
  canSet: true,
  since: at(2026, 11, 20, 9),
  titles: [
    counted("CUSA00002", 7200, "Kart night"),
    counted("CUSA00001", 36_000, "A long adventure"),
    counted("CUSA00003", 3600),
    counted("CUSA00004", 20, "Opened once"),
  ],
  hours: [
    { at: at(2026, 11, 21, 23), secs: { CUSA00001: 3600 } },
    { at: at(2026, 11, 22, 0), secs: { CUSA00001: 1200, CUSA00002: 1800 } },
    { at: at(2026, 11, 22, 21), secs: { CUSA00001: 1200 } },
    { at: at(2026, 9, 1, 12), secs: { CUSA00001: 999 } },
  ],
};

describe("the play time card", () => {
  it("has the most played first, by name, without a game only opened", () => {
    const c = playCard(h, "all", new Map([["CUSA00003", "Block builder"]]))!;
    expect(c.top.map((t) => t.name)).toEqual(["A long adventure", "Kart night", "Block builder"]);
    expect([c.games, c.secs, c.since]).toEqual([3, 46_800, h.since]);
    expect(c.top[1].share).toBeCloseTo(0.2);
    expect(playCard(h, "all", undefined, 2)?.top).toHaveLength(2);
    expect(playCard(h, "all")?.top[2].name).toBe("CUSA00003");
    expect(playCard({ titles: [], canSet: false, since: null, hours: [] }, "all")).toBeNull();
  });

  it("says since when only for a period that began before the counting", () => {
    expect(playCard(h, 2026)?.since).toBe(h.since);
    expect(playCard(h, 2027)?.since).toBeNull();
  });

  it("has the whole time set by hand under all time, and only what was counted in a year", () => {
    const set = { ...counted("CUSA00005", 0, "Before all this"), total: 360_000, chosen: true };
    const c = playCard({ ...h, titles: [...h.titles, set] }, "all")!;
    expect([c.top[0].name, c.secs, c.since]).toEqual(["Before all this", 406_800, null]);
    expect(playCard({ ...h, titles: [...h.titles, set] }, 2026)?.top[0].name).toBe("A long adventure");
  });

  it("asks for this device's own years, and offers last year only while it is fresh", () => {
    expect(playPeriods(new Date(2027, 0, 5))).toEqual(["all", 2027, 2026]);
    expect(playPeriods(new Date(2027, 5, 5))).toEqual(["all", 2027]);
    const jan = new Date(2027, 0, 5);
    expect(periodRange("all", jan)).toEqual({});
    expect(periodRange(2026, jan)).toEqual({ from: at(2026, 0, 1, 0), to: at(2027, 0, 1, 0) });
    expect(periodRange(2027, jan)).toEqual({ from: at(2027, 0, 1, 0) });
  });

  it("puts each hour on its own day here", () => {
    const days = playDays(h, 30, NOW);
    expect(days).toHaveLength(30);
    expect(days[29]).toEqual({ day: at(2026, 11, 23, 0), secs: 0, games: [] });
    expect(days[27].secs).toBe(3600);
    expect(days[28]).toEqual({
      day: at(2026, 11, 22, 0),
      secs: 4200,
      games: [
        { titleId: "CUSA00001", secs: 2400 },
        { titleId: "CUSA00002", secs: 1800 },
      ],
    });
    expect(days.reduce((n, d) => n + d.secs, 0)).toBe(7800);
  });
});
