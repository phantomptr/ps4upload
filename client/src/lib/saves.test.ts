import { describe, expect, it } from "vitest";
import { filterSaves, groupSaves, lastBackups, saveUserName, lastBackupKey, restoreProgress, restoreStartFolder } from "./saves";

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
          { id: "t1", state: "failed", error: "PS4 stopped answering" },
          { id: "t2", state: "failed", error: "PS4 stopped answering" },
          { id: "t3", state: "cancelled" },
        ],
      ),
    ).toEqual({ state: "failed", errors: ["PS4 stopped answering"] });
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
