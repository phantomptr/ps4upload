import { describe, expect, it } from "vitest";
import type { CheatGame, Transfer } from "../api/engine";
import { baseName, cheatBadge, filterCheatGames, followTransfer } from "./cheats";

function game(over: Partial<CheatGame>): CheatGame {
  return { titleId: "CUSA00001", name: "Game", version: "01.00", cheats: [], patch: false, ...over };
}

const mine = game({
  titleId: "CUSA25882",
  name: "Space Race",
  version: "01.16",
  cheats: [{ file: "CUSA25882_01.16.json", format: "json", version: "01.16", matches: true }],
});
const other = game({
  titleId: "CUSA00004",
  name: "Old Road",
  version: "01.20",
  cheats: [
    { file: "CUSA00004_01.15.json", format: "json", version: "01.15", matches: false },
    { file: "CUSA00004_01.07.shn", format: "shn", version: "01.07", matches: false },
    { file: "CUSA00004_01.07_1.json", format: "json", version: "01.07", matches: false },
  ],
  patch: true,
});
const patchOnly = game({ titleId: "CUSA11111", name: "Patch Land", patch: true });

describe("filterCheatGames", () => {
  const all = [mine, other, patchOnly];
  it("filters by cheats for my version and by patches", () => {
    expect(filterCheatGames(all, "", "all")).toEqual(all);
    expect(filterCheatGames(all, "", "mine")).toEqual([mine]);
    expect(filterCheatGames(all, "", "patch")).toEqual([other, patchOnly]);
  });
  it("searches the name and title ID, every word", () => {
    expect(filterCheatGames(all, "road", "all")).toEqual([other]);
    expect(filterCheatGames(all, "cusa25882", "all")).toEqual([mine]);
    expect(filterCheatGames(all, "patch land", "patch")).toEqual([patchOnly]);
    expect(filterCheatGames(all, "space", "patch")).toEqual([]);
  });
});

describe("cheatBadge", () => {
  it("says this version, the other versions oldest first, or nothing", () => {
    expect(cheatBadge(mine)).toEqual({ kind: "mine" });
    expect(cheatBadge(other)).toEqual({ kind: "other", versions: ["01.07", "01.15"] });
    expect(cheatBadge(patchOnly)).toBeNull();
  });
});

describe("baseName", () => {
  it("takes the last part of either kind of path", () => {
    expect(baseName("/home/me/CUSA00004_01.07.json")).toBe("CUSA00004_01.07.json");
    expect(baseName("C:\\cheats\\CUSA00004.xml")).toBe("CUSA00004.xml");
  });
});

describe("followTransfer", () => {
  const t = (state: Transfer["state"], error?: string): Transfer => ({
    id: "t1",
    addr: "",
    src: "",
    dest: "",
    state,
    bytesDone: 0,
    bytesTotal: 0,
    filesDone: 0,
    filesTotal: 0,
    speedBps: 0,
    error,
  });
  const noWait = { sleep: async () => undefined };

  it("waits until the transfer ends", async () => {
    const answers = [[t("queued")], [t("running")], [t("done")]];
    let calls = 0;
    const r = await followTransfer("t1", async () => answers[calls++], noWait);
    expect(r).toEqual({ state: "done", error: undefined });
    expect(calls).toBe(3);
  });
  it("passes a failure's error on; a transfer gone from the list failed", async () => {
    await expect(followTransfer("t1", async () => [t("failed", "no space")], noWait)).resolves.toEqual({
      state: "failed",
      error: "no space",
    });
    await expect(followTransfer("t1", async () => [], noWait)).resolves.toEqual({ state: "failed" });
  });
});
