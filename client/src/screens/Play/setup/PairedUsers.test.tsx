import { describe, expect, it } from "vitest";

import { rpUserLabel, rpUserOption } from "./PairedUsers";

const tr = ((_k: string, _v: Record<string, unknown> | undefined, fallback: string) => fallback) as never;

const ALICE = { id: "aaaaaaaa", name: "Alice", chosen: true, accountKnown: true };
const BOB = { id: "bbbbbbbb", name: "Bob", chosen: false, accountKnown: true };

describe("how a paired user is named", () => {
  it("says in the Play as list when the user is no longer on the PS4", () => {
    expect(rpUserOption(BOB, 1, tr, { state: "gone" })).toBe("Bob (not on this PS4)");
    expect(rpUserOption(ALICE, 0, tr, { state: "unknown" })).toBe("Alice");
    expect(rpUserOption({ ...BOB, name: "user 2" }, 1, tr)).toBe("User 2");
  });

  it("uses the console's name for the user now, over the one kept at pairing", () => {
    expect(rpUserLabel(ALICE, 0, tr, { state: "here", uid: 0x10000001, name: "Alice2" })).toBe("Alice2");
    expect(rpUserLabel(ALICE, 0, tr, { state: "here", uid: 0x10000001, name: null })).toBe("Alice");
  });
});
