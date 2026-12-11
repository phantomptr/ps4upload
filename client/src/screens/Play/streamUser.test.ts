import { describe, expect, it } from "vitest";

import type { RpSignedIn, RpUser } from "../../api/remotePlay";
import { addUserStep, showSameUserHeadsUp, streamsAsName } from "./streamUser";

const alice: RpUser = { id: "aaaaaaaa", name: "Alice", chosen: true, accountKnown: true };
const bob: RpUser = { id: "bbbbbbbb", name: "Bob", chosen: false, accountKnown: true };
const read = (o: Partial<RpSignedIn> = {}): RpSignedIn => ({
  signedIn: true,
  userId: 0x10000001,
  name: "Alice",
  hasAccount: true,
  paired: "aaaaaaaa",
  users: [],
  ...o,
});

describe("the user a stream plays as", () => {
  it("is the chosen pairing's, when it has a name", () => {
    expect(streamsAsName([alice, bob])).toBe("Alice");
    expect(streamsAsName([{ ...alice, name: "user 1" }])).toBeNull();
    expect(streamsAsName([])).toBeNull();
  });
});

describe("adding another user", () => {
  const before = ["aaaaaaaa"];
  it("starts with the user in use on the PS4", () => {
    expect(addUserStep(null, [alice], before)).toEqual({ kind: "unknown" });
    expect(addUserStep(read({ signedIn: false }), [alice], before)).toEqual({ kind: "nobody" });
    expect(addUserStep(read({ hasAccount: false, paired: null }), [alice], before)).toEqual({ kind: "no_account" });
    expect(addUserStep(read(), [alice], before)).toEqual({ kind: "paired_in_front", name: "Alice" });
  });

  it("then pairs the one who is new, and says when it is", () => {
    expect(addUserStep(read({ name: "Bob", paired: null }), [alice], before)).toEqual({ kind: "new_in_front" });
    expect(addUserStep(read({ name: "Bob", paired: "bbbbbbbb" }), [alice, bob], before)).toEqual({ kind: "added", name: "Bob" });
  });
});

describe("the heads-up before the couch", () => {
  it("shows only when hosting with the picture off here, and that user is in front", () => {
    expect(showSameUserHeadsUp({ sameUserInFront: true, pictureHere: false, couch: true })).toBe(true);
    expect(showSameUserHeadsUp({ sameUserInFront: true, pictureHere: true, couch: true })).toBe(false);
    expect(showSameUserHeadsUp({ sameUserInFront: true, pictureHere: false, couch: false })).toBe(false);
    expect(showSameUserHeadsUp({ sameUserInFront: false, pictureHere: false, couch: true })).toBe(false);
  });
});
