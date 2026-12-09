import { describe, expect, it } from "vitest";
import { checkForUpdate } from "../api/engine";
import { releaseDownload, releasePage, RELEASES_URL } from "./update";

describe("update check", () => {
  it("opens only the project's release pages", () => {
    const tag = "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2";
    expect(releasePage(tag)).toBe(tag);
    expect(releasePage(RELEASES_URL)).toBe(RELEASES_URL);
    expect(releasePage(undefined)).toBe(RELEASES_URL);
    expect(releasePage("not a url")).toBe(RELEASES_URL);
    expect(releasePage("https://example.com/phantomptr/ps4upload/releases/x")).toBe(RELEASES_URL);
    expect(releasePage("http://github.com/phantomptr/ps4upload/releases/x")).toBe(RELEASES_URL);
    expect(releasePage("https://github.com/someone/else/releases/x")).toBe(RELEASES_URL);
    expect(releasePage("https://github.com/phantomptr/ps4upload/releasesX")).toBe(RELEASES_URL);
  });

  it("chooses the matching mobile package without accepting release paths", () => {
    const assets = ["PS4Upload-0.0.4-android.apk", "PS4Upload-0.0.4-android-armv7.apk", "PS4Upload-0.0.4-ios-unsigned.ipa"];
    expect(releaseDownload("0.0.4", "android", assets)).toContain("/v0.0.4/PS4Upload-0.0.4-android.apk");
    expect(releaseDownload("0.0.4", "android-armv7", assets)).toContain("-android-armv7.apk");
    expect(releaseDownload("0.0.4", "ios", assets)).toContain("-ios-unsigned.ipa");
    expect(releaseDownload("0.0.4/extra", "ios", assets)).toBeNull();
    expect(releaseDownload("0.0.4", "ios", [])).toBeNull();
  });

  it("reads the engine's answer", async () => {
    const calls: string[] = [];
    const fetchImpl = async (input: string) => {
      calls.push(input);
      return new Response(
        JSON.stringify({ ok: true, current: "0.0.1", latest: "0.0.2", newer: true, url: "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2" }),
        { status: 200 },
      );
    };
    const r = await checkForUpdate(true, { fetchImpl, baseUrl: "http://engine" });
    expect(calls).toEqual(["http://engine/api/update/check?channel=stable&refresh=1"]);
    expect(r).toEqual({
      current: "0.0.1",
      latest: "0.0.2",
      newer: true,
      url: "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2",
      prerelease: false,
      assets: [],
    });
    const none = await checkForUpdate(false, {
      fetchImpl: async () => new Response(JSON.stringify({ current: "0.0.1", latest: null, newer: false }), { status: 200 }),
      baseUrl: "http://engine",
    });
    expect(none.latest).toBeNull();
    expect(none.newer).toBe(false);
  });
});
