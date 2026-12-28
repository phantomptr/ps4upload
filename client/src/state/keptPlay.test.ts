import { beforeEach, describe, expect, it, vi } from "vitest";
import { playHistory, setPlayTotal, type PlayHistory } from "../api/engine";
import { forgetKeptPlay, loadKeptPlay, mergePlayed, saveKeptTotal, shownSeconds, useKeptPlayStore } from "./keptPlay";
import { recentlyPlayed } from "./playTime";

vi.mock("../api/engine", () => ({ playHistory: vi.fn(), setPlayTotal: vi.fn(), listProcesses: vi.fn() }));

const A = "10.0.0.2";
const history = (total: number, chosen = false): PlayHistory => ({
  titles: [{ titleId: "CUSA00001", secs: 120, total, chosen }],
  canSet: true,
  since: null,
  hours: [],
});
const shown = () => useKeptPlayStore.getState().byConsole[A]?.titles.CUSA00001;

beforeEach(() => {
  useKeptPlayStore.setState({ byConsole: {} });
  vi.mocked(playHistory).mockReset();
  vi.mocked(setPlayTotal).mockReset();
});

describe("the play time to show", () => {
  it("is the longer count, and what was set by hand whatever was counted", () => {
    expect(shownSeconds(undefined, undefined)).toBe(0);
    expect(shownSeconds({ secs: 60, total: 60, chosen: false }, 300)).toBe(300);
    expect(shownSeconds({ secs: 600, total: 600, chosen: false }, 300)).toBe(600);
    expect(shownSeconds({ secs: 600, total: 60, chosen: true }, 300)).toBe(60);
  });

  it("keeps when a game was last seen, and never lists one this device did not see as just played", () => {
    const kept = { canSet: true, titles: { CUSA00001: { secs: 0, total: 7200, chosen: true }, CUSA00002: { secs: 0, total: 60, chosen: true } } };
    const all = mergePlayed({ CUSA00001: { seconds: 60, lastSeen: 5 } }, kept);
    expect(all).toEqual({ CUSA00001: { seconds: 7200, lastSeen: 5 }, CUSA00002: { seconds: 60, lastSeen: 0 } });
    expect(recentlyPlayed(all).map((r) => r.titleId)).toEqual(["CUSA00001"]);
  });
});

describe("a total set by hand", () => {
  it("shows at once, and an answer asked for before it does not undo it", async () => {
    let answer: (h: PlayHistory) => void = () => undefined;
    vi.mocked(playHistory).mockReturnValueOnce(new Promise((r) => (answer = r)));
    const old = loadKeptPlay(A);
    vi.mocked(setPlayTotal).mockResolvedValue({ total: 360_000, chosen: true });
    await saveKeptTotal(A, "CUSA00001", 360_000);
    answer(history(120));
    await old;
    expect(shown()).toEqual({ secs: 0, total: 360_000, chosen: true });
    vi.mocked(playHistory).mockResolvedValueOnce(history(360_060, true));
    await loadKeptPlay(A);
    expect(shown()).toEqual({ secs: 120, total: 360_060, chosen: true });
    forgetKeptPlay(A);
    expect(shown()).toBeUndefined();
  });

  it("changes nothing when it can't be kept, and what is shown stays when it can't be read", async () => {
    vi.mocked(playHistory).mockResolvedValueOnce(history(120));
    await loadKeptPlay(A);
    vi.mocked(setPlayTotal).mockRejectedValue(new Error("disk full"));
    await expect(saveKeptTotal(A, "CUSA00001", 5)).rejects.toThrow("disk full");
    vi.mocked(playHistory).mockRejectedValueOnce(new Error("gone"));
    await loadKeptPlay(A);
    expect(shown()?.total).toBe(120);
  });
});
