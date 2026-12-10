import { describe, expect, it } from "vitest";

import { readPlayMode } from "../RemotePlay";
import { joinTarget } from "./JoinAFriend";
import { askLine, controllerGuest } from "./PlayTogether";
import { readJoinState } from "./playTogetherState";
import { roomJoinUrl } from "./roomPages";

const tr = (_k: string, vars: Record<string, string | number> | undefined, fb?: string) =>
  (fb ?? _k).replace(/\{(\w+)\}/g, (_, n: string) => String(vars?.[n] ?? ""));

describe("Play modes", () => {
  it("reads the mode in the address, Play my PS4 without one", () => {
    expect(readPlayMode("rooms")).toBe("rooms");
    expect(readPlayMode("together")).toBe("together");
    expect(readPlayMode("friend")).toBe("friend");
    expect(readPlayMode(null)).toBe("mine");
    expect(readPlayMode("nonsense")).toBe("mine");
  });
});

describe("one controller on a PS4", () => {
  it("names the guest who has the controller, or nobody (the host has it)", () => {
    const s = readJoinState({
      open: true,
      guests: [
        { id: 1, name: "Ann", player: 1, state: "playing" },
        { id: 2, name: "Ben", player: 1, state: "left" },
      ],
    });
    expect(controllerGuest(s)?.name).toBe("Ann");
    expect(controllerGuest(readJoinState({ open: true, guests: [] }))).toBeNull();
    expect(controllerGuest(readJoinState({ open: true, guests: [{ id: 3, name: "Cy", player: 1, state: "left" }] }))).toBeNull();
  });

  it("says what each ask is for", () => {
    const s = readJoinState({
      open: true,
      asks: [
        { id: 1, name: "Ann" },
        { id: 2, name: "Ben", role: "viewer" },
        { id: 3, name: "Cy", role: "viewer", kind: "seat" },
      ],
    });
    expect(s.asks.map((a) => askLine(tr as never, a))).toEqual([
      "Ann wants to play with you",
      "Ben wants to watch",
      "Cy asks for the controller",
    ]);
  });
});

describe("joining a room", () => {
  const card = { room: "A".repeat(22), host: "Sam", tag: "4F2A", pw: true };

  it("opens the website's guest page with the room in the fragment", () => {
    expect(roomJoinUrl(card)).toBe(`https://ps4upload.phantomptr.com/join/#lobby=${"A".repeat(22)}&hub=ps4hub.phantomptr.com&via=rooms&n=Sam&tag=4F2A&pw=1`);
    expect(roomJoinUrl(card, { watch: true })).toContain("&watch=2");
    expect(roomJoinUrl(card, { pageBase: "https://example.org/play/" })).toMatch(/^https:\/\/example\.org\/play\/join\/#lobby=/);
  });

  it("opens a link as it is, looks a code up, and says why not", async () => {
    expect(await joinTarget("https://ps4upload.phantomptr.com/join/#lobby=" + "B".repeat(22) + "&hub=ps4hub.phantomptr.com")).toEqual({
      url: "https://ps4upload.phantomptr.com/join/#lobby=" + "B".repeat(22) + "&hub=ps4hub.phantomptr.com",
    });
    expect(await joinTarget("http://192.168.1.9:19310/join#i=0f0f0f0f0f0f0f0f")).toEqual({ url: "http://192.168.1.9:19310/join#i=0f0f0f0f0f0f0f0f" });
    expect(await joinTarget("hello there")).toEqual({ miss: "bad" });
    const found = async () => ({ kind: "found" as const, room: { lobby: "C".repeat(22), pw: false } as never });
    const url = await joinTarget("k7m-2qx", found as never);
    expect("url" in url && url.url).toContain(`lobby=${"C".repeat(22)}`);
    expect("url" in url && url.url).toContain("code=K7M2QX");
    expect(await joinTarget("K7M2QX", (async () => ({ kind: "none" })) as never)).toEqual({ miss: "none" });
    expect(await joinTarget("K7M2QX", (async () => ({ kind: "busy", retryS: 30 })) as never)).toEqual({ miss: "busy" });
  });
});
