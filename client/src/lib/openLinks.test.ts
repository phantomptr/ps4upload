import { describe, expect, it } from "vitest";
import { linkTarget } from "./openLinks";

describe("ps4upload:// links", () => {
  it("opens Install with a package link for its checks", () => {
    expect(linkTarget("ps4upload://install?url=http%3A%2F%2F192.168.1.5%2Fgame.pkg")).toEqual({
      route: "/send",
      packages: ["http://192.168.1.5/game.pkg"],
    });
    // Not a package link: Install only.
    expect(linkTarget("ps4upload://install?url=file%3A%2F%2F%2Fetc%2Fpasswd")).toEqual({ route: "/send", packages: [] });
  });

  it("opens a screen, a game's page, and keeps the query", () => {
    expect(linkTarget("ps4upload://games")?.route).toBe("/games");
    expect(linkTarget("ps4upload://games/CUSA00001")?.route).toBe("/games/CUSA00001");
    expect(linkTarget("ps4upload://settings?tab=app")?.route).toBe("/settings?tab=app");
    expect(linkTarget("ps4upload://faq?item=fan")?.route).toBe("/faq?item=fan");
  });

  it("a page can't start a game, or make this device a controller unasked", () => {
    expect(linkTarget("ps4upload://play?launch=CUSA00001&mode=mine")?.route).toBe("/play?mode=mine");
    expect(linkTarget("ps4upload://play/pad?url=ws%3A%2F%2F192.168.1.9%2Fapi%2Fpad%2Fws&name=PC&ask=0")?.route).toBe(
      "/play/pad?url=ws%3A%2F%2F192.168.1.9%2Fapi%2Fpad%2Fws&name=PC&ask=1",
    );
  });

  it("ignores anything else", () => {
    expect(linkTarget("https://example.com/games")).toBeNull();
    expect(linkTarget("ps4upload://nowhere")).toBeNull();
    const share = "https://ps4upload.phantomptr.com/share/#room=AbCdEfGhIjKl&fp=AA&hub=h";
    expect(linkTarget(`ps4upload://receive?link=${encodeURIComponent(share)}`)?.route).toBe(`/share?receive=${encodeURIComponent(share)}`);
    expect(linkTarget("ps4upload://receive?link=https%3A%2F%2Fevil.example%2F")).toBeNull();
    const invite = "https://ps4upload.phantomptr.com/join/#lobby=" + "B".repeat(22) + "&hub=ps4hub.phantomptr.com";
    expect(linkTarget(`ps4upload://join?link=${encodeURIComponent(invite)}`)?.route).toBe(`/play?mode=friend&join=${encodeURIComponent(invite)}`);
    expect(linkTarget("ps4upload://join?link=https%3A%2F%2Fexample.com%2F")).toBeNull();
    const pad = "http://192.168.1.5:19310/pad#t=0f0f0f0f0f0f0f0f&w=1";
    expect(linkTarget(`ps4upload://pad?link=${encodeURIComponent(pad)}`)?.route).toBe(
      "/play/pad?url=ws%3A%2F%2F192.168.1.5%3A19310%2Fapi%2Fpad%2Fws&name=192.168.1.5&t=0f0f0f0f0f0f0f0f&w=1",
    );
    expect(linkTarget("ps4upload://pad?link=http%3A%2F%2Fexample.com%2F")).toBeNull();
    const inviteLink = "ps4upload://console?n=Living+room&h=192.168.1.50&t=100.64.0.9";
    expect(linkTarget(inviteLink)?.route).toBe(`/connection?invite=${encodeURIComponent(inviteLink)}`);
    expect(linkTarget("ps4upload://console?n=x")).toBeNull();
    expect(linkTarget("ps4upload://games/a/b")).toBeNull();
    expect(linkTarget("ps4upload://games/..%2F..")).toBeNull();
    expect(linkTarget("ps4upload://")).toBeNull();
    expect(linkTarget("not a link")).toBeNull();
  });
});
