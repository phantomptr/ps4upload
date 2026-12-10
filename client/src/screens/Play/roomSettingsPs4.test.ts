import { describe, expect, it } from "vitest";

import { DEFAULT_ROOM } from "../../lib/room/room";
import { canSend, outcomeText, readFriends, sendOutcome } from "./playAgain";
import { nameToSave, previewBody, viaText, viewerChoices } from "./RoomSettings";
import { openFriends } from "./RoomsTab";
import { roomJoinUrl } from "./roomPages";

const tr = (_k: string, vars: Record<string, string | number> | undefined, fb?: string) =>
  (fb ?? _k).replace(/\{(\w+)\}/g, (_, n: string) => String(vars?.[n] ?? ""));

describe("room settings", () => {
  it("saves a name only when it was typed, changed and usable", () => {
    expect(nameToSave(null, "Sam's room")).toBeNull();
    expect(nameToSave("Sam's room ", "Sam's room")).toBeNull();
    expect(nameToSave("  Friday games ", "Sam's room")).toBe("Friday games");
    expect(nameToSave("", "Sam")).toBeNull();
    // "Your name" emptied goes back to the default.
    expect(nameToSave("", "Sam", { emptyOk: true })).toBe("");
    expect(nameToSave("x", "Sam", { bad: true })).toBeNull();
  });

  it("sends the whole preview set each time, with the connection check", () => {
    const room = { ...DEFAULT_ROOM, checkBefore: true };
    expect(previewBody(room, { names: false })).toEqual({ preview: { names: false, pings: true, stream: true, time: true, check: true } });
    expect(previewBody(room, { check: false })).toEqual({ preview: { names: true, pings: true, stream: true, time: true, check: false } });
  });

  it("offers nobody up to 16 viewers", () => {
    const v = viewerChoices();
    expect(v[0]).toBe(0);
    expect(v[v.length - 1]).toBe(16);
  });

  it("says where a recent player came from", () => {
    expect(viaText(tr as never, "rooms")).toBe("from Rooms");
    expect(viaText(tr as never, "again")).toBe("played before");
    expect(viaText(tr as never, null)).toBe("");
  });
});

describe("Play again", () => {
  it("reads the engine's list and leaves out what isn't a friend", () => {
    const f = readFriends({
      friends: [
        { id: "a1", name: " Ann ", console: "192.168.1.20", made_unix: 10, last_unix: 20, can_invite: true },
        { id: "", name: "nobody" },
        { name: "no id" },
        { id: "b2" },
      ],
    });
    expect(f).toEqual([
      { id: "a1", name: "Ann", console: "192.168.1.20", madeUnix: 10, lastUnix: 20, canInvite: true },
      { id: "b2", name: "", console: "", madeUnix: 0, lastUnix: 0, canInvite: false },
    ]);
    expect(readFriends(null)).toEqual([]);
  });

  it("offers Send invite only while the room is open, to an app that can take one", () => {
    const [ann, ben] = readFriends({ friends: [{ id: "a", can_invite: true }, { id: "b" }] });
    expect(canSend(ann, true, new Set())).toBe(true);
    expect(canSend(ann, false, new Set())).toBe(false);
    expect(canSend(ann, true, new Set(["a"]))).toBe(false);
    expect(canSend(ben, true, new Set())).toBe(false);
  });

  it("says how a send went; an engine without the route says it couldn't send", () => {
    expect(sendOutcome(200, { ok: true })).toBe("sent");
    expect(sendOutcome(409, { error: "not_open" })).toBe("not_open");
    expect(sendOutcome(404, { error: "unknown" })).toBe("unknown");
    expect(sendOutcome(404, {})).toBe("hub");
    expect(outcomeText(tr as never, "not_open", "Ann")).toBe("PS4Upload Play isn't open on Ann's console right now.");
    expect(outcomeText(tr as never, "no_inbox", "Ann")).toBeNull();
  });
});

describe("Rooms", () => {
  const lobby = "L".repeat(22);
  it("shows a friend's room only when the hub says it is open", () => {
    const friends = [
      { lobby, host: "Sam", tag: "4F2A", rtts: [], at: 1 },
      { lobby: "M".repeat(22), host: "Ann", tag: "1A2B", rtts: [], at: 1 },
    ];
    const st = { everyS: 60, rooms: { [lobby]: { listed: false, locked: false, inRoom: 1, size: 2, pw: false, proto: 2, game: null, pk: null, viewersIn: 0, viewersMax: 4, lid: null } } };
    expect(openFriends(friends, st).map((f) => f.host)).toEqual(["Sam"]);
    expect(openFriends(friends, null)).toEqual([]);
  });

  it("tells the guest page a room takes viewers, and a friend's room comes from Friends", () => {
    const card = { room: lobby, host: "Sam", tag: "4F2A", pw: false };
    expect(roomJoinUrl({ ...card, viewersMax: 4 })).toContain("&watch=1");
    expect(roomJoinUrl({ ...card, viewersMax: 4 }, { watch: true })).toContain("&watch=2");
    expect(roomJoinUrl({ ...card, viewersMax: 0 })).not.toContain("watch=");
    expect(roomJoinUrl(card, { via: "friends" })).toContain("via=friends");
  });
});
