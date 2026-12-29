import { describe, expect, it } from "vitest";
import type { Ps4User } from "../api/engine";
import { notActivatedIn, notActivatedOf } from "./saveActivation";

const user = (userId: number, name: string, activated: boolean, accountId: string | null = null): Ps4User => ({ slot: 1, userId, name, accountId, activated });
const ann = user(0x10000001, "Ann", true, "00000000000000aa");
const ben = user(0x10000002, "Ben", false, "00000000000000BB");
const cy = user(0x10000003, "Cy", false);
const names = (l: Ps4User[]) => l.map((u) => u.name);

describe("a save's new user who is not activated", () => {
  it("is found by the folder the save goes into", () => {
    expect(names(notActivatedIn([ann, ben, cy], ["10000001", "10000003"]))).toEqual(["Cy"]);
    expect(names(notActivatedIn([ann, ben, cy], ["10000001"]))).toEqual([]);
  });

  it("is found by the account the save belongs to, however its letters are written", () => {
    expect(names(notActivatedOf([ann, ben, cy], ["00000000000000aa", "00000000000000bb"]))).toEqual(["Ben"]);
  });

  it("says nothing about a user the PS4 does not list", () => {
    expect(notActivatedIn([], ["10000001"])).toEqual([]);
    expect(notActivatedIn([ann], ["1000000f", ""])).toEqual([]);
    expect(notActivatedOf([cy], [""])).toEqual([]);
  });
});
