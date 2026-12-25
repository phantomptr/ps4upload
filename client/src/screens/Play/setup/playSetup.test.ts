import { describe, expect, it } from "vitest";

import type { NpState } from "../../../api/npSignin";
import type { RpSignedIn } from "../../../api/remotePlay";
import { nextStep, playReady, setupProgress, setupStates, signInFacts, untestedForPlay, userFacts, type SetupInput } from "./playSetup";

const read = (o: Partial<RpSignedIn> = {}): RpSignedIn => ({
  signedIn: true,
  userId: 0x10000001,
  name: "Alice",
  hasAccount: true,
  paired: null,
  users: [],
  ...o,
});
const np = (o: Partial<NpState> = {}): NpState => ({
  slot: 1,
  userId: 0x10000001,
  activated: true,
  signedIn: true,
  onlineId: "player",
  dob: "",
  subAccount: null,
  files: { authDat: true, configDat: true, accountDat: true, tokenDat: true },
  backup: false,
  ...o,
});
const fresh: SetupInput = { connected: false, read: null, np: null, paired: false, on: false, restOk: false, played: false };
const all: SetupInput = { connected: true, read: read(), np: np(), paired: true, on: true, restOk: true, played: true };
const at = (o: Partial<SetupInput>) => setupStates({ ...fresh, connected: true, ...o });

describe("the steps of Play's setup", () => {
  it("start with the connection, the rest waiting", () => {
    const s = setupStates(fresh);
    expect(s).toMatchObject({ connect: "todo", user: "wait", account: "wait", signin: "wait", service: "wait", pair: "wait", play: "wait" });
    expect(nextStep(s)).toBe("connect");
  });

  it("a pairing the PS4 forgot: Pair is there, whatever else is not ticked", () => {
    const s = at({ read: read(), np: np(), stale: true });
    expect(s.pair).toBe("todo");
    expect(nextStep(s)).toBe("pair");
    expect(playReady(s)).toBe(false);
    expect(setupStates({ ...fresh, stale: true }).pair).toBe("todo");
  });

  it("open one after the other", () => {
    expect(nextStep(at({ read: null }))).toBe("user");
    expect(nextStep(at({ read: read({ signedIn: false, hasAccount: false }) }))).toBe("user");
    expect(nextStep(at({ read: read({ hasAccount: false }) }))).toBe("account");
    expect(nextStep(at({ read: read(), np: np({ signedIn: false, files: { authDat: false, configDat: false, accountDat: false, tokenDat: false } }) }))).toBe("signin");
    expect(at({ read: read(), np: np() }).service).toBe("manual");
    expect(nextStep(at({ read: read(), np: np() }))).toBe("service");
    expect(nextStep(at({ read: read(), np: np(), on: true }))).toBe("pair");
    expect(nextStep(at({ read: read(), np: np(), paired: true }))).toBe("play");
    expect(nextStep(setupStates(all))).toBeNull();
  });

  it("take a sign-in whose online ID the PS4 leaves empty (firmware 5.05)", () => {
    const noId = np({ signedIn: false, onlineId: "" });
    expect(at({ read: read(), np: noId }).signin).toBe("ok");
    expect(nextStep(at({ read: read(), np: noId }))).toBe("service");
    expect(at({ read: read(), np: noId, signInWaitsRestart: true }).signin).toBe("todo");
    expect(at({ read: read(), np: np({ signedIn: false, files: { ...noId.files, authDat: false } }) }).signin).toBe("todo");
    expect(at({ read: read(), np: np({ signedIn: false, activated: false }) }).signin).toBe("todo");
  });

  it("hold the sign-in back until the PS4 has restarted", () => {
    expect(at({ read: read(), np: np(), signInWaitsRestart: true }).signin).toBe("todo");
  });

  it("count a pairing kept from before, also while the console is away", () => {
    const s = setupStates({ ...fresh, paired: true });
    expect(s.pair).toBe("ok");
    expect(s.service).toBe("ok");
    expect(playReady(s)).toBe(true);
    expect(playReady(setupStates(fresh))).toBe(false);
  });

  it("never need the rest-mode step", () => {
    expect(nextStep(setupStates({ ...all, restOk: false }))).toBeNull();
    expect(setupProgress(setupStates({ ...all, restOk: false }))).toEqual({ done: 7, total: 7 });
    expect(setupProgress(setupStates(all))).toEqual({ done: 8, total: 8 });
  });
});

describe("a PS4 too old for Play", () => {
  it("is told by its firmware, when that is known", () => {
    for (const fw of ["5.50", "6.72", "7.55"]) expect(untestedForPlay(fw), fw).toBe(true);
    for (const fw of ["5.05", "8.00", "9.00", "13.52", undefined, ""]) expect(untestedForPlay(fw), String(fw)).toBe(false);
  });
});

describe("what the PS4 said, for a report", () => {
  it("never names a user or an account", () => {
    expect(userFacts(read({ name: "Alice" }))).toBe("signed_in=yes account=yes users=0");
    expect(signInFacts(np({ onlineId: "player" }))).not.toContain("player");
    expect(signInFacts(null)).toBe("sign-in state=unread");
  });
});
