import { afterEach, describe, expect, it, vi } from "vitest";
import type { PlayHistory } from "../api/engine";
import { patternsOf, slidesOf, usualHours, yearOf } from "./model";

const H = 3_600_000;
const at = (month: number, day: number, hour = 0, year = 2026) => new Date(year, month - 1, day, hour).getTime();
const played = (start: number, hours: number) => ({ start, end: start + hours * H });
const ymd = (ms: number) => {
  const d = new Date(ms);
  return [d.getFullYear(), d.getMonth() + 1, d.getDate()];
};

afterEach(() => vi.unstubAllEnvs());

const history: PlayHistory = {
  titles: [
    { titleId: "CUSA00001", name: "One", secs: 7200, total: 7200, chosen: false },
    { titleId: "CUSA00002", name: undefined, secs: 5400, total: 5400, chosen: false },
    { titleId: "CUSA00003", name: "Opened", secs: 20, total: 20, chosen: false },
  ],
  canSet: true,
  since: at(2, 3),
  hours: [
    { at: at(2, 3, 20), secs: { CUSA00001: 3600 } },
    { at: at(2, 3, 21), secs: { CUSA00001: 1800, CUSA00002: 1800 } },
    { at: at(2, 4, 21), secs: { CUSA00002: 3600 } },
    { at: at(5, 9, 21), secs: { CUSA00001: 1800 } },
  ],
};

describe("a year", () => {
  it("has the games with when they were played, and when anything was", () => {
    const y = yearOf(history, 2026, "192.0.2.5", new Map([["CUSA00002", "Two"]]))!;
    expect([y.totalSecs, y.games, y.since]).toEqual([12_600, 2, at(2, 3)]);
    expect(y.top.map((g) => [g.name, g.secs, ymd(g.first!), ymd(g.last!)])).toEqual([
      ["One", 7200, [2026, 2, 3], [2026, 5, 9]],
      ["Two", 5400, [2026, 2, 3], [2026, 2, 4]],
    ]);
    expect(y.top[0].back).toContain("title_id=CUSA00001&kind=back");
    expect([ymd(y.patterns.month!.at), y.patterns.month!.secs]).toEqual([[2026, 2, 1], 10_800]);
    expect([ymd(y.patterns.day!.at), y.patterns.day!.secs]).toEqual([[2026, 2, 3], 7200]);
    expect(y.patterns.streak).toEqual({ days: 2, first: at(2, 3), last: at(2, 4) });
    expect(slidesOf(y).map((s) => s.kind)).toEqual(["cover", "game", "game", "patterns"]);
  });

  it("is none when nothing was counted in it", () => {
    expect(yearOf({ ...history, titles: [], hours: [] }, 2026, "192.0.2.5")).toBeNull();
  });
});

describe("when somebody played", () => {
  it("leaves out what lies in another year", () => {
    expect(ymd(patternsOf([played(at(12, 31, 22, 2025), 3)], 2026).day!.at)).toEqual([2026, 1, 1]);
    expect(patternsOf([played(at(12, 31, 20, 2025), 2)], 2026)).toEqual({});
  });

  it("finds the longest run of days over a change of the clocks", () => {
    vi.stubEnv("TZ", "America/New_York");
    const days = [6, 7, 8, 9, 10].map((d) => played(at(3, d, 12), 0.5));
    const p = patternsOf([...days, played(at(5, 1, 12), 0.5)], 2026);
    expect([p.streak!.days, ymd(p.streak!.first), ymd(p.streak!.last)]).toEqual([5, [2026, 3, 6], [2026, 3, 10]]);
  });

  it("names the three hours played most, also over midnight", () => {
    const p = patternsOf([played(at(2, 1, 22), 3), played(at(2, 5, 9), 1)], 2026);
    expect(usualHours(p.hours!)).toEqual({ from: 22, to: 1 });
    expect(usualHours(new Array<number>(24).fill(0))).toBeNull();
  });
});
