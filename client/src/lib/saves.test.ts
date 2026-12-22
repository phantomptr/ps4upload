import { describe, expect, it } from "vitest";
import { backedUpGames, convertTargets, filterSaves, sortSaves, groupSaves, lastBackups, madeElsewhere, madeOnLabel, ps4IdAt, saveUserName, lastBackupKey, restoreProgress, restoreStartFolder } from "./saves";

describe("groupSaves", () => {
  it("puts each game's users together and adds up the sizes", () => {
    const groups = groupSaves([
      { user: "a", titleId: "CUSA1", size: 10, saves: [{ name: "SAVE0", size: 10, complete: true }] },
      { user: "a", titleId: "APOL00004", size: 1, saves: [] },
      { user: "b", titleId: "CUSA1", size: 5, saves: [{ name: "SAVE0", size: 5, complete: false }] },
    ]);
    expect(groups.map((g) => [g.titleId, g.size, g.saves.length])).toEqual([
      ["CUSA1", 15, 2],
      ["APOL00004", 1, 0],
    ]);
    expect(groups[0].saves[1]).toEqual({ name: "SAVE0", size: 5, complete: false, user: "b" });
  });
});

describe("when a save changed", () => {
  it("is the newest of the game's saves, for every user, and unknown when the engine does not say", () => {
    const save = (mtime?: number) => ({ name: "S", size: 1, complete: true, ...(mtime ? { mtime } : {}) });
    const [a, b] = groupSaves([
      { user: "a", titleId: "CUSA1", size: 1, saves: [save(100), save(300)] },
      { user: "b", titleId: "CUSA1", size: 1, saves: [save(200)] },
      { user: "a", titleId: "CUSA2", size: 1, saves: [save()] },
    ]);
    expect(a.changed).toBe(300);
    expect(b.changed).toBeUndefined();
  });
});

describe("restoreStartFolder", () => {
  it("prefers the game's last backup", () => {
    expect(restoreStartFolder("CUSA1", "/b/CUSA1/20261208-101500", "/b")).toBe("/b/CUSA1/20261208-101500");
  });

  it("else the game's folder under the last place backups went", () => {
    expect(restoreStartFolder("CUSA1", null, "/home/me/saves/")).toBe("/home/me/saves/CUSA1");
    expect(restoreStartFolder("CUSA1", undefined, "C:\\Saves")).toBe("C:\\Saves\\CUSA1");
  });

  it("else nowhere in particular", () => {
    expect(restoreStartFolder("CUSA1", null, null)).toBeUndefined();
  });

  it("each game has its own remembered backup", () => {
    expect(lastBackupKey("CUSA1")).not.toBe(lastBackupKey("CUSA2"));
  });
});

describe("restoreProgress", () => {
  it("runs while any upload is queued or running", () => {
    expect(
      restoreProgress(
        ["t1", "t2", "t3"],
        [
          { id: "t1", state: "done", bytesDone: 100, bytesTotal: 100 },
          { id: "t2", state: "running", bytesDone: 40, bytesTotal: 200 },
          { id: "t3", state: "queued" },
          { id: "other", state: "failed", error: "not ours", bytesDone: 9, bytesTotal: 9 },
        ],
      ),
    ).toEqual({ state: "running", done: 1, total: 3, bytesDone: 140, bytesTotal: 300 });
  });

  it("is done when every upload is done", () => {
    expect(
      restoreProgress(
        ["t1", "t2"],
        [
          { id: "t1", state: "done" },
          { id: "t2", state: "done" },
        ],
      ),
    ).toEqual({ state: "done" });
  });

  it("fails on a failed, cancelled or missing upload, with each error once", () => {
    expect(
      restoreProgress(
        ["t1", "t2", "t3", "t4"],
        [
          { id: "t1", state: "failed", error: "PS4 stopped answering", reason: "save_changed" },
          { id: "t2", state: "failed", error: "PS4 stopped answering", reason: "save_changed" },
          { id: "t3", state: "cancelled" },
        ],
      ),
    ).toEqual({ state: "failed", errors: ["PS4 stopped answering"], reasons: ["save_changed"] });
  });

  it("no uploads is done", () => {
    expect(restoreProgress([], [])).toEqual({ state: "done" });
  });
});

describe("finding a game's saves", () => {
  const groups = groupSaves([
    { user: "10000001", titleId: "CUSA00001", size: 1, saves: [{ name: "S", size: 1, complete: true }] },
    { user: "10000002", titleId: "CUSA00002", size: 1, saves: [{ name: "S", size: 1, complete: true }] },
  ]);
  const name = (id: string) => (id === "CUSA00001" ? "Great Game" : undefined);
  const ids = (q: string, user = "") => filterSaves(groups, q, user, name).map((g) => g.titleId);
  it("goes by name, title ID and user", () => {
    expect(ids("")).toEqual(["CUSA00001", "CUSA00002"]);
    expect(ids("game great")).toEqual(["CUSA00001"]);
    expect(ids("cusa00002")).toEqual(["CUSA00002"]);
    expect(ids("", "10000002")).toEqual(["CUSA00002"]);
  });
  it("names the user a save folder belongs to", () => {
    const users = [{ slot: 1, userId: 0x10000001, name: "Robin", accountId: null, activated: false }];
    expect(saveUserName(users, "10000001")).toBe("Robin");
    expect(saveUserName(users, "10000002")).toBe("10000002");
  });
});

describe("lastBackups", () => {
  it("is the newest of this PS4's, without the copies made before a restore", () => {
    const b = (created: string, o: Partial<{ console: string; beforeRestore: boolean }> = {}) => ({
      titleId: "CUSA00001", folder: "", created, auto: false, beforeRestore: false, console: "192.0.2.1", users: [], files: 1, bytes: 1, ...o,
    });
    const at = lastBackups(
      [b("20261208-093000"), b("20261209-093000"), b("20261210-000000", { beforeRestore: true }), b("20261210-000000", { console: "192.0.2.9" })],
      "192.0.2.1",
    );
    expect(at.get("CUSA00001")).toBe(Date.UTC(2026, 11, 9, 9, 30));
  });
});

describe("sortSaves", () => {
  const g = (titleId: string, size: number, changed?: number) => ({ titleId, size, saves: [], changed });
  const groups = [g("CUSA00001", 5), g("CUSA00002", 9, 100), g("CUSA00003", 1, 200)];
  const names: Record<string, string> = { CUSA00001: "Beta", CUSA00002: "alpha", CUSA00003: "Game 10" };
  const order = (o: "recent" | "name" | "size") => sortSaves(groups, o, (id) => names[id]).map((x) => x.titleId.slice(-1)).join("");
  it("orders by last changed, name or size, and leaves the list as it was", () => {
    expect(order("recent")).toBe("321");
    expect(order("name")).toBe("213");
    expect(order("size")).toBe("213");
    // No dates at all: the engine's own order.
    const plain = [g("CUSA00003", 1), g("CUSA00001", 5)];
    expect(sortSaves(plain, "recent", () => undefined).map((x) => x.titleId)).toEqual(["CUSA00003", "CUSA00001"]);
    expect(groups[0].titleId).toBe("CUSA00001");
  });
});

describe("convertTargets", () => {
  const t = (user: string, titleId: string) => ({ user, titleId, size: 1, saves: [{ name: "S", size: 1, complete: true }] });
  it("lists the same user's other games, the same name first", () => {
    const names: Record<string, string> = { CUSA1: "Great Game™", CUSA2: "Another", CUSA3: "GREAT GAME" };
    const titles = [t("a", "CUSA1"), t("a", "CUSA2"), t("a", "CUSA3"), t("b", "CUSA4")];
    expect(convertTargets(titles, "a", "CUSA1", (id) => names[id])).toEqual(["CUSA3", "CUSA2"]);
    // Names not known: nothing is called the same game.
    expect(convertTargets(titles, "a", "CUSA3", () => undefined)).toEqual(["CUSA1", "CUSA2"]);
  });
});

describe("backedUpGames", () => {
  it("counts each game's backups, newest game first, without the copies a restore makes", () => {
    const b = (titleId: string, created: string, beforeRestore = false) => ({
      titleId, created, beforeRestore, folder: created, auto: false, console: "", users: [], files: 1, bytes: 1,
    });
    const list = backedUpGames([b("A", "20261201-000000"), b("B", "20261203-000000"), b("A", "20261202-000000"), b("C", "20261204-000000", true)]);
    expect(list.map((x) => [x.titleId, x.count, x.newest.created])).toEqual([
      ["B", 1, "20261203-000000"],
      ["A", 2, "20261202-000000"],
    ]);
  });
});

describe("which PS4 made a backup", () => {
  const v = (created: string, console: string, consoleId?: string) => ({
    titleId: "CUSA00001", folder: created, created, auto: true, beforeRestore: false, console, consoleId, users: [], files: 1, bytes: 1,
  });
  it("goes by the PS4's own ID, which a new address does not change", () => {
    const list = [v("20261220-100000", "10.0.0.6", "aa"), v("20261201-100000", "10.0.0.5", "aa"), v("20261210-100000", "10.0.0.6", "old")];
    const id = ps4IdAt(list, "10.0.0.6:9130");
    expect(id).toBe("aa");
    expect(madeElsewhere(list[1], "10.0.0.6", id)).toBe(false);
    // Another PS4 that had this address before.
    expect(madeElsewhere(list[2], "10.0.0.6", id)).toBe(true);
  });
  it("goes by the address where an ID is missing, and says nothing about one that names no PS4", () => {
    expect(madeElsewhere(v("1", "10.0.0.5"), "10.0.0.6", "aa")).toBe(true);
    expect(madeElsewhere(v("1", "10.0.0.6"), "10.0.0.6", "aa")).toBe(false);
    expect(madeElsewhere(v("1", ""), "10.0.0.6", undefined)).toBe(false);
  });
  it("goes by where the engine says that PS4 is now", () => {
    expect(madeElsewhere({ console: "10.0.0.5", consoleNow: "10.0.0.6" }, "10.0.0.6", undefined)).toBe(false);
  });
  it("is named as in the app, else as the engine knows it, else by its address", () => {
    const saved = [{ addr: "10.0.0.5", name: "Bedroom" }, { addr: "10.0.0.7" }];
    expect(madeOnLabel({ console: "10.0.0.5" }, saved)).toBe("Bedroom (10.0.0.5)");
    expect(madeOnLabel({ console: "10.0.0.7", consoleName: "Den" }, saved)).toBe("Den (10.0.0.7)");
    expect(madeOnLabel({ console: "10.0.0.9" }, saved)).toBe("10.0.0.9");
  });
});
