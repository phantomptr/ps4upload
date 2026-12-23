import { describe, expect, it } from "vitest";

import { pickedProblem } from "./PickPackage";

const pkg = (over: object = {}) => ({ titleId: "CUSA07211", title: "Game One", kind: "update", version: "01.05", onPs4: "newer", installedVersion: "01.03", ...over }) as Parameters<typeof pickedProblem>[0];

describe("a package picked on a game's page", () => {
  it("goes on when it is this game's: a newer update, an add-on, or a version that is not known", () => {
    expect(pickedProblem(pkg(), "CUSA07211")).toBeNull();
    expect(pickedProblem(pkg({ kind: "addon", onPs4: "older_or_same" }), "cusa07211")).toBeNull();
    expect(pickedProblem(pkg({ onPs4: "" }), "CUSA07211")).toBeNull();
  });
  it("is another game's, said by name; or no newer than what the PS4 has", () => {
    expect(pickedProblem(pkg({ titleId: "CUSA00002", title: "Game Two" }), "CUSA07211")).toEqual({ key: "game_pick_other", params: { name: "Game Two · CUSA00002" } });
    expect(pickedProblem(pkg({ titleId: "", title: "" }), "CUSA07211")).toEqual({ key: "game_pick_unknown" });
    expect(pickedProblem(pkg({ onPs4: "older_or_same", installedVersion: "01.05" }), "CUSA07211")).toEqual({ key: "game_pick_not_newer", params: { version: "01.05", have: "01.05" } });
  });
});
