import { beforeEach, describe, expect, it, vi } from "vitest";

import type { RpSignedIn } from "../api/remotePlay";
import { signInCheck } from "./signInCheck";
import { bootSecOf, clearSignInMark, keepSignInMark, signInMark, signInPhase, type SignInMark } from "./signInMark";
import { forgetAccountId, keepAccountId, keptAccountId, keptIdLost } from "./accountIdMemory";

const HOST = "192.0.2.10";
const mark: SignInMark = { uid: 0x10000001, slot: 2, name: "Anna", bootSec: 1000, from: "project" };
const read = (o: Partial<RpSignedIn> = {}): RpSignedIn => ({
  signedIn: true,
  userId: 0x10000001,
  name: "Anna",
  hasAccount: true,
  paired: null,
  users: [{ userId: 0x10000001, name: "Anna", inFront: true, hasAccount: true, paired: null }],
  ...o,
});

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("window", {
    localStorage: { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) },
  });
});

describe("what became of the last sign-in", () => {
  it("waits for a restart while the console has not started again", () => {
    expect(signInPhase(mark, read(), 1060).kind).toBe("restart");
    expect(signInPhase(mark, read(), 5000).kind).toBe("back");
  });

  it("is not held back when the start time can't be read", () => {
    expect(signInPhase(mark, read(), null).kind).toBe("back");
    expect(signInPhase({ ...mark, bootSec: null }, read(), 1000).kind).toBe("back");
  });

  it("says the user is gone only from a list that was read", () => {
    const other = { ...read().users[0], userId: 0x10000002 };
    expect(signInPhase(mark, read({ users: [other] }), 5000).kind).toBe("gone");
    expect(signInPhase(mark, read({ users: [] }), 5000).kind).toBe("back");
    expect(signInPhase(mark, null, 5000).kind).toBe("none");
  });

  it("tells when the console started from how long it has been on", () => {
    expect(bootSecOf(100, 1_000_000)).toBe(900);
    expect(bootSecOf(null)).toBeNull();
  });

  it("is kept per console until cleared", () => {
    keepSignInMark(HOST, mark);
    expect(signInMark(HOST)).toEqual(mark);
    expect(signInMark("192.0.2.11")).toBeNull();
    clearSignInMark(HOST);
    expect(signInMark(HOST)).toBeNull();
  });
});

const files = (there: boolean) => ({ authDat: there, configDat: there, accountDat: there, tokenDat: there });
const signed = { signedIn: true, activated: true, files: files(true) };
const notSigned = { signedIn: false, activated: true, files: files(false) };

describe("after the restart", () => {
  const back = { kind: "back", mark } as const;
  const check = (o: Partial<Parameters<typeof signInCheck>[0]> = {}) =>
    signInCheck({ mark, connected: true, phase: back, read: read(), np: signed, ...o });

  it("is done once the PS4 shows the account signed in", () => {
    expect(check().done).toBe(true);
    expect(check().causes).toEqual([]);
  });

  it("is done when the files are there and only the online ID is empty (firmware 5.05)", () => {
    expect(check({ np: { ...notSigned, files: files(true) } })).toMatchObject({ done: true, causes: [] });
  });

  it("names the first thing in the way", () => {
    expect(check({ connected: false }).causes).toEqual(["helper_away"]);
    expect(check({ phase: { kind: "restart", mark } }).causes).toEqual(["not_restarted"]);
    expect(check({ read: read({ signedIn: false, userId: null }) }).causes).toEqual(["no_user"]);
    expect(check({ read: read({ userId: 0x10000002 }) }).causes).toEqual(["other_user"]);
    expect(check({ read: read({ hasAccount: false }), np: notSigned }).causes).toEqual(["not_activated"]);
    expect(check({ np: notSigned }).causes).toEqual(["not_kept"]);
    expect(check({ np: notSigned, mark: { ...mark, from: "file" } }).causes).toEqual(["file_version", "not_kept"]);
  });

  it("says the build does not start on a firmware newer than it knows, whatever else is wrong", () => {
    const on = (firmware: string, o: Partial<SignInMark> = {}) =>
      check({ np: notSigned, mark: { ...mark, from: "file", ...o }, firmware }).causes;
    expect(on("13.52")).toEqual(["firmware"]);
    expect(on("13.52", { build14: true })).toEqual(["firmware"]);
    expect(on("14.00")).toEqual(["firmware"]);
    expect(on("13.50")).toEqual(["file_version", "not_kept"]);
    expect(on("9.00")).toEqual(["file_version", "not_kept"]);
    // Another build may know it.
    expect(on("13.52", { build14: false })).toEqual(["file_version", "not_kept"]);
    expect(check({ phase: { kind: "restart", mark }, np: notSigned, firmware: "13.52" }).causes).toEqual(["firmware"]);
    expect(check({ firmware: "13.52" }).causes).toEqual([]);
  });
});

describe("the account IDs this app set", () => {
  it("are told apart from what the PS4 reads now, whatever the case", () => {
    keepAccountId(HOST, 5, "00000000000000AB", "Anna");
    const kept = keptAccountId(HOST, 5);
    expect(kept).toEqual({ id: "00000000000000AB", name: "Anna" });
    expect(keptIdLost(kept, "00000000000000ab")).toBe(false);
    expect(keptIdLost(kept, null)).toBe(true);
    expect(keptIdLost(null, null)).toBe(false);
    forgetAccountId(HOST, 5);
    expect(keptAccountId(HOST, 5)).toBeNull();
  });

  it("are not kept when they are no account ID", () => {
    keepAccountId(HOST, 5, "0000000000000000", "Anna");
    keepAccountId(HOST, 6, "ab", "Anna");
    expect(keptAccountId(HOST, 5)).toBeNull();
    expect(keptAccountId(HOST, 6)).toBeNull();
  });
});
