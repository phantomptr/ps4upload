import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { guestStatusText } from "../PlayTogether";
import { readJoinState, type JoinGuest } from "../playTogetherState";
import { pickLine, PlayerPick } from "./PlayerPick";

// A PS4 whose helper makes guest controllers: players pick on the PS4's own picker.
const tr = ((_k: string, vars: Record<string, string | number> | undefined, f: string) =>
  f.replace(/\{(\w+)\}/g, (m, k: string) => (vars && k in vars ? String(vars[k]) : m))) as Parameters<typeof pickLine>[0];

const guest = (row: Record<string, unknown>): JoinGuest =>
  readJoinState({ open: true, guests: [{ id: 7, name: "Alex", player: 2, state: "picking_user", ...row }] }).guests[0];

describe("a player's card: one line about their controller", () => {
  it("reads pick, picked_user, queue_pos, leftover and the room's host_fix / users_full", () => {
    const s = readJoinState({
      open: true,
      host_fix: { user: "PhantomPtr" },
      users_full: true,
      guests: [{ id: 7, name: "Alex", player: 2, state: "playing", pick: "playing", picked_user: { id: 9, name: null }, host_picks: 2 }],
    });
    expect(s.hostFix).toEqual({ user: "PhantomPtr" });
    expect(s.usersFull).toBe(true);
    expect(s.guests[0]).toMatchObject({ pick: "playing", pickedUser: { id: 9, name: null }, hostPicks: 2 });
    // An older engine: nothing of it.
    const old = readJoinState({ open: true, guests: [{ id: 1, name: "B", player: 2, state: "playing", pick: "weird" }] });
    expect(old.hostFix).toBeNull();
    expect(old.usersFull).toBe(false);
    expect(old.guests[0].pick).toBeNull();
  });

  it("each pick in words", () => {
    const line = (row: Record<string, unknown>) => pickLine(tr, guest(row), "Alex");
    expect(line({ pick: "picking" })).toBe("Alex is choosing who they are on the PS4…");
    expect(line({ pick: "queued", queue_pos: 1 })).toBe("Alex is waiting their turn.");
    expect(line({ pick: "queued", queue_pos: 2 })).toBe("Alex is waiting their turn (#2).");
    expect(line({ pick: "playing", picked_user: { id: 9, name: null } })).toBe("Alex plays as a Quick Play guest.");
    expect(line({ pick: "playing", picked_user: { id: 9, name: "Sam" } })).toBe("Alex plays as Sam.");
    expect(line({ pick: "user", plays_as: { id: 3, name: "User1" } })).toBe("Alex plays as User1.");
    // The engine gave them a free user by itself (no picker): said so.
    expect(line({ pick: "user", plays_as: { id: 3, name: "User1" }, auto_given: true })).toBe("Alex plays as User1 (given automatically).");
    expect(line({ pick: "user", plays_as: { id: 3, name: "Guest 2" }, leftover: true })).toBe("Alex plays as Guest 2 (left free by an earlier player).");
    expect(line({ pick: "host_pick" })).toBe("Alex picked your profile. PS4Upload put their controller back; they're choosing again.");
    expect(line({ pick: "taken_user" })).toBe("Alex picked a user someone else is using. PS4Upload put their controller back; they're choosing again.");
    expect(line({ pick: "stopped" })).toBe("Alex picked your profile 3 times. Their controller is off until you give it back.");
    expect(line({ pick: "taken_back" })).toBe("You took Alex's controller back. They can still watch.");
    expect(line({ pick: "timed_out" })).toBe("Alex hasn't picked yet.");
    expect(line({ pick: "stream_seat" })).toBeNull();
    expect(line({})).toBeNull();
  });

  it("the status chip: waiting, or no controller", () => {
    expect(guestStatusText(tr, guest({ pick: "queued" }))).toBe("Waiting");
    expect(guestStatusText(tr, guest({ pick: "taken_back" }))).toBe("No controller");
    expect(guestStatusText(tr, guest({ pick: "picking" }))).toBe("Picking a user on the TV");
  });

  it("the card: the one line, and nothing for the host's controller or someone who left", () => {
    const html = (row: Record<string, unknown>) => renderToStaticMarkup(<PlayerPick guest={guest(row)} name="Alex" />);
    expect(html({ state: "playing", pick: "playing", picked_user: { id: 9, name: null } })).toContain("Alex plays as a Quick Play guest.");
    expect(html({ pick: "timed_out" })).toContain("--color-warn");
    expect(html({ pick: "stream_seat", stream_seat: true, player: 1 })).toBe("");
    expect(html({ pick: "playing", state: "left" })).toBe("");
  });
});
