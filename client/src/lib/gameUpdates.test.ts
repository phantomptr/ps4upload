import { describe, expect, it } from "vitest";
import { parseGame, type Game } from "../api/engine";
import { findGameUpdates } from "./gameUpdates";

const game = (id: string) => parseGame({ title_id: id, name: `Game ${id}`, version: "01.04" }) as Game;
const dir = (name: string) => ({ name, kind: "dir", size: 0 });
const file = (name: string, size: number) => ({ name, kind: "file", size });

describe("updates of installed games", () => {
  const tree: Record<string, { name: string; kind: string; size: number }[]> = {
    "/user/patch": [dir("CUSA00001"), dir("CUSA00002"), dir("CUSA00009"), file("note", 3)],
    "/user/patch/CUSA00001": [file("patch.pkg", 100), file("patch.json", 5)],
    "/user/patch/CUSA00002": [],
    "/user/patch/CUSA00009": [file("patch.pkg", 900)],
    "/mnt/ext0/user/patch": [dir("CUSA00003")],
    "/mnt/ext0/user/patch/CUSA00003": [file("patch.pkg", 300)],
  };
  it("are listed largest first, only of games that are installed", async () => {
    const found = await findGameUpdates("ps4", ["CUSA00001", "CUSA00002", "CUSA00003"].map(game), async (_a, p) => tree[p] ?? []);
    expect(found.map((u) => [u.titleId, u.bytes])).toEqual([
      ["CUSA00003", 300],
      ["CUSA00001", 105],
    ]);
  });
});
