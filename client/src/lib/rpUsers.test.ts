import { describe, expect, it } from "vitest";

import type { RpSignedIn } from "../api/remotePlay";
import { chosenRpUser, rpUserName, rpUserPlaces } from "./rpUsers";

const ALICE = { id: "aaaaaaaa", name: "Alice", chosen: false, accountKnown: true };
const BOB = { id: "bbbbbbbb", name: "Bob", chosen: true, accountKnown: true };
const OLD = { id: "cccccccc", name: "user 3", chosen: false, accountKnown: false };

const read = (users: RpSignedIn["users"]): RpSignedIn => ({ signedIn: true, userId: 1, name: "", hasAccount: true, paired: null, users });
const on = (userId: number, name: string, paired: string | null, hasAccount = true) => ({ userId, name, inFront: false, hasAccount, paired });

describe("the PS4 users a console is paired as", () => {
  it("has the chosen one, and a name only when the pairing kept one", () => {
    expect(chosenRpUser([ALICE, BOB])).toBe(BOB);
    expect(chosenRpUser([])).toBeNull();
    expect(rpUserName(BOB)).toBe("Bob");
    expect(rpUserName(OLD)).toBeNull();
    expect(rpUserName(null)).toBeNull();
  });

  it("says who is still on the PS4, and who is not", () => {
    const p = rpUserPlaces([ALICE, BOB, OLD], read([on(1, "Alice2", "aaaaaaaa"), on(2, "Someone", null)]));
    expect(p.get("aaaaaaaa")).toEqual({ state: "here", uid: 1, name: "Alice2" });
    expect(p.get("bbbbbbbb")).toEqual({ state: "gone" });
    // A pairing from before accounts were kept can't be told.
    expect(p.get("cccccccc")).toEqual({ state: "unknown" });
  });

  it("calls nobody gone on a list that says nothing", () => {
    expect(rpUserPlaces([BOB], null).get("bbbbbbbb")).toEqual({ state: "unknown" });
    expect(rpUserPlaces([BOB], read([])).get("bbbbbbbb")).toEqual({ state: "unknown" });
    expect(rpUserPlaces([BOB], read([on(2, "Guest", null, false)])).get("bbbbbbbb")).toEqual({ state: "unknown" });
  });
});
