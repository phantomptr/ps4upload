import { describe, expect, it } from "vitest";

import { askAgainHelps, backStep, endText, focusWhere, isPicking, pathLabel, pickerBanner, pickText, pickWarning, roleNote, showsGuide, waitProfileText } from "./JoinView";
import { readServerMessage } from "../lib/joinProtocol";

describe("guest's Back and Esc, for a TV's remote (#926)", () => {
  const base = { checking: false, guide: false, where: "game" as const, full: false };

  it("closes what is open first: the controller check, then the guide", () => {
    expect(backStep({ ...base, checking: true, guide: true, full: true })).toBe("close-check");
    expect(backStep({ ...base, guide: true, full: true })).toBe("close-guide");
  });

  it("from the game it brings the buttons, from the buttons it leaves full screen, then lets go", () => {
    expect(backStep({ ...base, full: true })).toBe("show-controls");
    expect(backStep({ ...base, where: "controls", full: true })).toBe("leave-full");
    expect(backStep({ ...base, where: "controls" })).toBeNull();
    // On another part of the app: that screen's Back.
    expect(backStep({ ...base, where: "page" })).toBeNull();
    expect(backStep({ ...base, where: "page", full: true })).toBe("leave-full");
  });

  it("knows where the focus is", () => {
    const body = { closest: () => null };
    const gameSpot = { closest: (s: string) => (s === "[data-join-game]" ? {} : null) };
    const button = { closest: () => null };
    const elsewhere = { closest: () => null };
    const view = { contains: (n: never) => n === (button as never) || n === (gameSpot as never) };
    expect(focusWhere(null, body, view)).toBe("game");
    expect(focusWhere(body, body, view)).toBe("game");
    expect(focusWhere(gameSpot, body, view)).toBe("game");
    expect(focusWhere(button, body, view)).toBe("controls");
    expect(focusWhere(elsewhere, body, view)).toBe("page");
    expect(focusWhere(button, body, null)).toBe("page");
  });
});

// The fallback with the variables filled in (what an untranslated key shows).
const tr = ((_key: string, vars?: Record<string, string | number> | string, fallback?: string) => {
  const text = typeof vars === "string" ? vars : (fallback ?? _key);
  const v = typeof vars === "object" ? vars : {};
  return text.replace(/\{(\w+)\}/g, (m, k: string) => (k in v ? String(v[k]) : m));
}) as Parameters<typeof endText>[0];

describe("guest page: which way the game comes", () => {
  it("names the path beside the delay", () => {
    expect(pathLabel(tr, "lan")).toBe("Home network");
    expect(pathLabel(tr, "tailscale")).toBe("Tailscale");
    expect(pathLabel(tr, "internet")).toBe("Internet");
  });
});

describe("guest page: the host's stream's controller (#687, #720)", () => {
  it("Player 1 plays as the host's user: no 'press PS, pick Quick Play' guide", () => {
    expect(showsGuide({ player: 1, guided: false, movedOff: false, reconnecting: false })).toBe(false);
    expect(showsGuide({ player: 2, guided: false, movedOff: false, reconnecting: false })).toBe(true);
    expect(showsGuide({ player: 2, guided: true, movedOff: false, reconnecting: false })).toBe(false);
    // Moved off it onto a controller of their own: they pick a user now, so the guide is back.
    expect(showsGuide({ player: 2, guided: true, movedOff: true, reconnecting: false })).toBe(true);
    expect(showsGuide({ player: 2, guided: false, movedOff: false, reconnecting: true })).toBe(false);
  });

  it("explains a seat the host needed back", () => {
    for (const stage of [
      { kind: "ended", why: "seat_taken" },
      { kind: "refused", why: "seat_taken" },
    ] as const) {
      const text = endText(tr, stage, "Ann");
      expect(text).toContain("Ann needed their controller back");
      expect(text).toContain("let you in again");
    }
  });
});

describe("guest page: a PS4 has no user picker", () => {
  it("never warns about picking the host's user: a guest plays on the session's own controller", () => {
    const picking = { state: "picking_user" as const, moveFirst: true, hostUser: "Pat", tookHost: true };
    expect(pickWarning(tr, picking, "Ann")).toBeNull();
    expect(pickWarning(tr, null, "Ann")).toBeNull();
  });
});

describe("guest page: room safety (13.1.10)", () => {
  it("waits calmly for the host to pick a profile, and says nothing about picking on the TV", () => {
    expect(waitProfileText(tr, { waitProfile: true })).toBe("The host is setting up your controller…");
    expect(waitProfileText(tr, { waitProfile: false })).toBeNull();
    expect(waitProfileText(tr, null)).toBeNull();
    expect(waitProfileText(tr, { waitProfile: true }, true)).toBeNull();
    expect(
      pickWarning(tr, { state: "picking_user", moveFirst: true, hostUser: "Pat", tookHost: false, waitProfile: true }, "Ann"),
    ).toBeNull();
  });

  it("Quick Play rooms: what to do on the picker, and the waits", () => {
    const st = (pick: string | null, more: Record<string, unknown> = {}) =>
      ({ state: "picking_user", waitProfile: false, pick, hostPick: false, queuePos: null, ...more }) as never;
    expect(isPicking(st("picking"))).toBe(true);
    expect(isPicking(st("host_pick"))).toBe(true);
    expect(isPicking(st("queued"))).toBe(false);
    expect(isPicking(st(null))).toBe(true);
    expect(isPicking(st(null, { waitProfile: true }))).toBe(false);
    expect(pickText(tr, st("picking"), false)).toBe("Press PS and choose Quick Play.");
    expect(pickText(tr, st("picking"), true)).toBe("Tap the PS button at the bottom of the screen, then choose Quick Play.");
    expect(pickText(tr, st("host_pick"), false)).toBe("That's the host's profile. Choose Quick Play.");
    expect(pickText(tr, st("picking", { hostPick: true }), true)).toBe("That's the host's profile. Choose Quick Play.");
    expect(pickText(tr, st("taken_user"), false)).toBe("That user is taken. Choose Quick Play.");
    expect(waitProfileText(tr, st("queued", { queuePos: 1 }))).toBe("You're next: getting you ready to play…");
    expect(waitProfileText(tr, st("queued", { queuePos: 3 }))).toBe("You're number 3 in line.");
    expect(waitProfileText(tr, st("waiting_user"))).toBe("The host is setting up your controller…");
    expect(waitProfileText(tr, st("stopped"))).toContain("You can still watch, and the host can give it back.");
    expect(waitProfileText(tr, st("taken_back"))).toBe("The host took your controller back. You can still watch, and they can give it back.");
    expect(waitProfileText(tr, st("timed_out"))).toBe("Your turn to pick ran out. The host can give you another turn.");
    expect(waitProfileText(tr, st("picking"))).toBeNull();
    expect(waitProfileText(tr, st("playing"))).toBeNull();
  });

  it("says too many people from this network are in the room", () => {
    expect(endText(tr, { kind: "ended", why: "too_many_seats" }, "Ann", true, false, true)).toBe(
      "Too many people from your network are already in this room. Ask one of them to leave, or join from another network.",
    );
  });
});

describe("a link that can't let anyone in any more", () => {
  it("asks for a new link, with no button that sends the dead one again", () => {
    expect(endText(tr, { kind: "refused", why: "key" }, "Ann")).toBe("This invite has expired. Ask Ann for a new link.");
    for (const why of ["key", "address", "old", "no_viewers"] as const) expect(askAgainHelps({ kind: "refused", why }), why).toBe(false);
    for (const why of ["expired", "denied", "no_answer", "full", "not_playing", "closed"] as const) expect(askAgainHelps({ kind: "refused", why }), why).toBe(true);
    expect(askAgainHelps({ kind: "ended", why: "lost" })).toBe(true);
    expect(askAgainHelps({ kind: "ended", why: "mismatch" })).toBe(false);
  });
});

describe("guest page: watching (viewers)", () => {
  it("says why a viewer was not let in", () => {
    expect(endText(tr, { kind: "refused", why: "no_viewers" }, "Ann")).toBe("This room doesn't take viewers.");
    // Asked to watch: "full" is about the viewers' places.
    expect(endText(tr, { kind: "refused", why: "full" }, "Ann", false, true)).toBe("No more viewers fit in this room right now.");
    expect(endText(tr, { kind: "refused", why: "full" }, "Ann", false, false)).not.toContain("viewers");
  });

  it("a move by the host and the answer to an ask for a seat, newest first", () => {
    expect(roleNote(tr, { moved: null, seatAsk: null })).toBeNull();
    expect(roleNote(tr, { moved: { player: 3, n: 1 }, seatAsk: null })).toBe("You have a seat now: Player 3");
    expect(roleNote(tr, { moved: { player: 0, n: 1 }, seatAsk: null })).toBe("You're watching now. Your controller is off.");
    expect(roleNote(tr, { moved: null, seatAsk: { ok: true, why: null, s: null, n: 1 } })).toBe("Asked for a seat");
    expect(roleNote(tr, { moved: null, seatAsk: { ok: false, why: "full", s: null, n: 1 } })).toBe("No seat is free right now.");
    expect(roleNote(tr, { moved: null, seatAsk: { ok: false, why: "not_now", s: 25, n: 1 } })).toBe("The host said not now.");
    expect(roleNote(tr, { moved: null, seatAsk: { ok: false, why: "slow_down", s: 20, n: 1 } })).toContain("20");
    expect(roleNote(tr, { moved: { player: 2, n: 2 }, seatAsk: { ok: true, why: null, s: null, n: 1 } })).toBe("You have a seat now: Player 2");
  });
});

describe("the picker banner (engine picker / pick_guard, 13.1.13)", () => {
  it("reads picker, pick_guard and auto_given from the status; an older engine says nothing", () => {
    const m = readServerMessage(JSON.stringify({ status: { player: 2, picker: true, pick_guard: { on_host: true, blocked: true, host: "Pat" }, auto_given: true } }));
    expect(m?.kind === "status" && m.status).toMatchObject({ picker: true, pickGuard: { onHost: true, blocked: true, host: "Pat" }, autoGiven: true });
    const old = readServerMessage(JSON.stringify({ status: { player: 2 } }));
    expect(old?.kind === "status" && old.status).toMatchObject({ picker: null, needsPs: false, pickGuard: null, autoGiven: false });
    const ps = readServerMessage(JSON.stringify({ status: { player: 2, picker: true, needs_ps: true } }));
    expect(ps?.kind === "status" && ps.status.needsPs).toBe(true);
  });

  it("says never pick the host's profile while the picker may be up, firmer once a ✕ was held back", () => {
    expect(pickerBanner(tr, { picker: true, pickGuard: null, host: "Ann" }, null)).toBe(
      "Never pick Ann's profile: it ends the game for everyone. Choose Add User › Play quickly.",
    );
    expect(pickerBanner(tr, { picker: true, pickGuard: { onHost: true, blocked: true, host: "Pat" }, host: "Ann" }, null)).toBe(
      "✕ was held back: you may be on Pat's profile, and picking it ends the game for everyone. Press left a few times to reach Add User, then press ✕.",
    );
    // Their PS has not gone through: the TV asks nothing yet, so PS comes first (it was only told
    // what not to pick, on a picker nobody saw).
    expect(pickerBanner(tr, { picker: true, needsPs: true, pickGuard: null, host: "Ann" }, null)).toBe(
      "Press PS to choose who you are. Never pick Ann's profile: it ends the game for everyone.",
    );
    expect(pickerBanner(tr, { picker: true, needsPs: true, pickGuard: { onHost: true, blocked: true, host: "Pat" }, host: "Ann" }, null)).toContain("was held back");
    // No name anywhere: "the host".
    expect(pickerBanner(tr, { picker: true, pickGuard: null, host: null }, null)).toContain("Never pick the host's profile");
    expect(pickerBanner(tr, { picker: false, pickGuard: { onHost: true, blocked: true, host: "Pat" }, host: "Ann" }, "Ann")).toBeNull();
    expect(pickerBanner(tr, null, "Ann")).toBeNull();
  });
});
