// "Create a Play Room" as stages (The room, Get your PS4 ready, Check and open): the logic, kept
// apart from the screens so it is tested on its own.
//
// One stage the PS5 app has is not here: "Who will join?" picks the stream's video format, and a
// PS4's is always H.264, which every device shows.

import type { RoomDraft } from "../../../state/roomDraft";
import { shownVisibility, type SavedRoom } from "../../../lib/room/room";
import type { JoinGuest, ProfilesState } from "../playTogetherState";

/** One signed-in user of the PS4, as the checklist sees it. */
export interface ConsoleUserFacts {
  id: number;
  name: string;
  signedIn: boolean;
  /** In front on the PS4 (not always the host: someone may have switched users). */
  foreground: boolean;
  /** The host's own user: the one the host chose, else the one in front. Never a player's. */
  host: boolean;
}

/** The PS4's signed-in users, the host's marked. */
export function consoleUsers(join: ProfilesState | null): ConsoleUserFacts[] {
  const users = join?.users ?? [];
  const chosen = join?.hostUser?.id;
  const host = users.find((u) => u.id === chosen) ?? users.find((u) => u.foreground);
  return users.map((u) => ({ id: u.id, name: u.name, signedIn: true, foreground: u.foreground, host: u.id === host?.id }));
}

/** The checks of "Get your PS4 ready": this computer is paired with the PS4; and, with an engine
 *  that names the PS4's users (`users`), the host's user is in front ("ok"), someone else is or
 *  nobody ("switch", `other` the one in front), or the host's user is not known. */
export interface ReadyChecks {
  remotePlay: boolean;
  front: { kind: "ok"; name: string } | { kind: "switch"; name: string; other: string | null } | { kind: "unknown" } | null;
  /** How many of the lines are not done yet (0: ready). */
  left: number;
}

export function readyChecks(remotePlay: boolean, users: ConsoleUserFacts[] | null = null): ReadyChecks {
  const host = users?.find((u) => u.host);
  const front: ReadyChecks["front"] = !users
    ? null
    : !host
      ? { kind: "unknown" }
      : host.foreground
        ? { kind: "ok", name: host.name }
        : { kind: "switch", name: host.name, other: users.find((u) => u.foreground)?.name || null };
  return { remotePlay, front, left: [remotePlay, !front || front.kind === "ok"].filter((ok) => !ok).length };
}

/** One choice of a player card's "Plays as" list: a signed-in user, or one that can't be chosen
 *  now and why ("playing": another player has it, `by` their name; "signed_out": sign it in on
 *  the PS4 first). The host's own user is never in it. */
export interface AssignOption {
  id: number;
  name: string;
  why: null | { kind: "playing"; by: string } | { kind: "signed_out" };
}

/** The "Plays as" list for `guest`: signed-in users first (free ones choosable, ones in use shown
 *  with who has them), then signed-out ones greyed. Never the host's own user. */
export function assignOptions(users: ConsoleUserFacts[], guests: JoinGuest[], guest: JoinGuest): AssignOption[] {
  const holder = (id: number) => guests.find((g) => g.id !== guest.id && g.status !== "left" && g.playsAsId === id);
  const out: AssignOption[] = [];
  for (const u of users) {
    if (u.host || !u.name) continue;
    if (!u.signedIn) {
      out.push({ id: u.id, name: u.name, why: { kind: "signed_out" } });
      continue;
    }
    const h = holder(u.id);
    out.push({ id: u.id, name: u.name, why: h ? { kind: "playing", by: h.name } : null });
  }
  const rank = (o: AssignOption) => (o.why == null ? 0 : o.why.kind === "playing" ? 1 : 2);
  return out.sort((a, b) => rank(a) - rank(b));
}

/** The user offered first for `guest`: the one they played as last time here (a friend), when
 *  it is free now; else none (the host chooses). Never given without the host's confirm. */
export function preselect(options: AssignOption[], guest: JoinGuest): number | null {
  const last = guest.lastUser;
  if (!last) return null;
  return options.some((o) => o.id === last.id && o.why == null) ? last.id : null;
}

/** What a player card asks of the host about the player's user. */
export type AssignNeed =
  /** Seated in their user: nothing to do. */
  | { kind: "none" }
  /** Choose one of the free users. */
  | { kind: "choose" }
  /** Their user signed out on the PS4: sign it in again (their input is stopped). */
  | { kind: "signed_out"; name: string }
  /** Given, being seated (the helper may still be starting). */
  | { kind: "seating" };

/** For an engine before Quick Play rooms, where a player waits for the host's user. */
export function assignNeed(guest: JoinGuest): AssignNeed {
  if (guest.status === "left" || guest.streamSeat) return { kind: "none" };
  if (guest.userGone) return { kind: "signed_out", name: guest.playsAs ?? "" };
  if (!guest.waitProfile) return { kind: "none" };
  if (guest.waitWhy === "not_seated") return { kind: "seating" };
  return { kind: "choose" };
}

/** The stages of the flow. "stop" only while Remote Play runs on this PS4 and the host has not
 *  chosen to go on with it. */
export type SetupStage = "stop" | "room" | "ready" | "check";

export function setupStages(s: { streamingHere: boolean; continued: boolean } = { streamingHere: false, continued: false }): SetupStage[] {
  return s.streamingHere && !s.continued ? ["stop", "room", "ready", "check"] : ["room", "ready", "check"];
}

/** Whether the step list may go to `to` from `at`: back to an earlier stage, never ahead (Next
 *  moves forward). */
export function canGoTo(stages: SetupStage[], at: SetupStage, to: SetupStage): boolean {
  const i = stages.indexOf(at);
  const j = stages.indexOf(to);
  return j >= 0 && i >= 0 && j < i;
}

/** What the form will open: size, who can see it, a password (as the create form shows them).
 *  `most`: the most players a room takes on this PS4. */
export function draftFacts(
  d: RoomDraft,
  saved: SavedRoom | null,
  savedSize: number,
  most = 4,
): { size: number; visibility: "private" | "public"; password: boolean } {
  const pw = d.password ?? "";
  const kept = !!saved?.password && !d.password_remove && pw.length === 0;
  return {
    size: Math.min(most, d.size ?? saved?.size ?? savedSize),
    visibility: shownVisibility(d.visibility ?? saved?.visibility ?? "private"),
    password: pw.length >= 4 || kept,
  };
}

/** Why the room is not fully ready (the yellow notes of Check and open). Never a reason not to
 *  open. */
export type SetupNote =
  | { kind: "rp" }
  /** Someone other than the host is in front (or nobody): switch back before opening. */
  | { kind: "front"; name: string };

export function setupNotes(s: {
  /** Remote Play runs already. */
  streaming?: boolean;
  /** The checks; left out: not read yet. */
  checks?: ReadyChecks;
}): SetupNote[] {
  const out: SetupNote[] = [];
  const c = s.checks;
  if (!c) return out;
  if (!c.remotePlay) out.push({ kind: "rp" });
  // While streaming it already runs as the host: whoever is in front doesn't matter now.
  if (!s.streaming && c.front?.kind === "switch") out.push({ kind: "front", name: c.front.name });
  return out;
}
