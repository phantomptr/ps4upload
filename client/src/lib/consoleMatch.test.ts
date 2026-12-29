import { describe, expect, it } from "vitest";
import { parseMatch } from "../api/consoleMatch";
import type { CollectionTitle } from "../api/collection";
import { ownCopy, partLabel, roomFor, savesOf, whyKey } from "./consoleMatch";

const RESULT = parseMatch({
  free_bytes: 100,
  usb: ["/mnt/usb0", 3],
  games: [
    {
      title_id: "CUSA00001",
      name: "A",
      state: "copy",
      size: 60,
      packages: [
        { src: "ps4://a/user/app/CUSA00001/app.pkg", kind: "game", title: "A", version: "01.00", size: 50 },
        { src: "ps4://a/user/patch/CUSA00001/patch.pkg", kind: "update", title: "A", version: "01.02", size: 10 },
      ],
      left_out: [{ kind: "addon", title: "x", why: "locked" }],
    },
    { title_id: "CUSA00002", name: "", state: "install_again", why: "locked", size: 0, packages: [], left_out: [] },
    { title_id: "CUSA00003", name: "No package", state: "copy", packages: [] },
  ],
  users: [
    { user: "10000001", name: "Sam", to_user: "10000009", to_name: "Sam" },
    { user: "10000002", name: "", to_user: null, to_name: null },
  ],
  saves: [
    { title_id: "CUSA00001", user: "10000001", state: "copy", slots: ["ONE"], size: 1 },
    { title_id: "CUSA00002", user: "10000001", state: "first_save", slots: ["ONE"], size: 1 },
    { title_id: "CUSA00001", user: "10000002", state: "what", slots: [], size: 1 },
  ],
});

describe("match another PS4", () => {
  it("reads the engine's comparison, and calls nothing copyable that has no package", () => {
    expect(RESULT.games.map((g) => [g.name, g.copy, g.leftOut])).toEqual([
      ["A", true, 1],
      ["CUSA00002", false, 0],
      ["No package", false, 0],
    ]);
    expect(RESULT.usb).toEqual(["/mnt/usb0"]);
    expect(RESULT.users.map((u) => u.toName)).toEqual(["Sam", null]);
    expect(RESULT.users.map((u) => u.toUser)).toEqual(["10000009", null]);
    expect(savesOf(RESULT, "copy")).toHaveLength(1);
    // A state this app doesn't know is never one it copies.
    expect(savesOf(RESULT, "no_user")).toHaveLength(1);
    expect(parseMatch(null)).toEqual({ free: null, usb: [], games: [], users: [], saves: [] });
  });

  it("counts the room for all of them, and has none when it isn't known", () => {
    const [a] = RESULT.games;
    expect(roomFor([a], 60)).toEqual({ need: 60, fits: true });
    expect(roomFor([a, a], 100)).toEqual({ need: 120, fits: false });
    expect(roomFor([a], null).fits).toBe(false);
  });

  it("names each package by its game", () => {
    const words = { update: "Update", addon: "Add-on" };
    const [a] = RESULT.games;
    expect(a.parts.map((p) => partLabel(a, p, words))).toEqual(["A", "A · Update 01.02"]);
    expect(partLabel(a, { ...a.parts[0], kind: "addon", title: "" }, words)).toBe("A · Add-on");
  });

  it("offers the person's own copy only when the whole game is there", () => {
    const title = (kind: string, incomplete = false) =>
      ({ titleId: "CUSA00002", copies: [{ kind, incomplete }], installNext: ["/pc/a.pkg"] }) as unknown as CollectionTitle;
    expect(ownCopy([title("game")], "CUSA00002")).toEqual(["/pc/a.pkg"]);
    expect(ownCopy([title("update")], "CUSA00002")).toEqual([]);
    expect(ownCopy([title("game", true)], "CUSA00002")).toEqual([]);
    expect(ownCopy([title("game")], "CUSA00009")).toEqual([]);
  });

  it("has words for every reason, also one it doesn't know", () => {
    expect(whyKey("locked")).toBe("match_why_locked");
    expect(whyKey("incomplete")).toBe("match_why_unreadable");
    expect(whyKey("new one")).toBe("match_why_unreadable");
  });
});
