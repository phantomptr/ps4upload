import { describe, expect, it } from "vitest";
import { avatarBackupsOf, fileToBase64, userNameOk } from "./usersManage";

describe("managing users", () => {
  it("takes the names the PS4 takes", () => {
    expect(userNameOk("Alice_2")).toBe(true);
    expect(userNameOk("A b")).toBe(true);
    expect(userNameOk("")).toBe(false);
    expect(userNameOk(" a")).toBe(false);
    expect(userNameOk("12345678901234567")).toBe(false);
    expect(userNameOk('a"b')).toBe(false);
    expect(userNameOk("é")).toBe(false);
  });

  it("reads the picture backups", () => {
    expect(avatarBackupsOf({ backups: [{ name: "0x10000001-1", user_id: 268435457, files: ["avatar64.dds", 3], taken_unix_ms: 5 }, { user_id: 1 }] })).toEqual([
      { name: "0x10000001-1", userId: 268435457, files: ["avatar64.dds"], takenUnixMs: 5 },
    ]);
    expect(avatarBackupsOf(null)).toEqual([]);
  });

  it("sends a picture as base64", async () => {
    expect(await fileToBase64(new Blob([new Uint8Array([1, 2, 3])]))).toBe("AQID");
  });
});
