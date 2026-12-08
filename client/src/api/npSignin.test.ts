import { describe, expect, it } from "vitest";
import { fileInfoOf, npStateOf } from "./npSignin";

describe("offline sign-in answers", () => {
  it("reads the state, with unreadable numbers as null", () => {
    const s = npStateOf({
      ok: true,
      slot: 2,
      user_id: 268435458,
      activated: true,
      signed_in: true,
      online_id: "Player",
      dob: "1983-04-12",
      sub_account: null,
      files: { auth_dat: true, config_dat: true, account_dat: false, token_dat: true },
      backup: true,
    });
    expect(s).toMatchObject({ slot: 2, activated: true, signedIn: true, onlineId: "Player", subAccount: null, backup: true });
    expect(s.files).toEqual({ authDat: true, configDat: true, accountDat: false, tokenDat: true });
    expect(npStateOf(null)).toMatchObject({ slot: 0, activated: false, signedIn: false, backup: false });
  });

  it("names a wrong build", () => {
    expect(fileInfoOf({ file: "a.elf", size: 3, sha256: "ab", elf: true, known_good: false, wrong: null }).wrong).toBeNull();
    expect(fileInfoOf({ wrong: { version: "1.1", why: "outdated" } }).wrong).toEqual({ version: "1.1", why: "outdated" });
    expect(fileInfoOf({ wrong: { version: null, why: "ps5_build" } }).wrong).toEqual({ version: null, why: "ps5_build" });
  });
});
