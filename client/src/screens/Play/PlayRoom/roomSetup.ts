// "Create a Play Room" as stages (The room, Get your PS4 ready, Check and open): the logic, kept
// apart from the screens so it is tested on its own.
//
// Two stages the PS5 app has are not here: "Stop first" (nothing on a PS4 has to be set before
// the stream starts) and "Who will join?" (it picks the stream's video format; a PS4's is always
// H.264, which every device shows).

import type { RoomDraft } from "../../../state/roomDraft";
import { shownVisibility, type SavedRoom } from "../../../lib/room/room";

/** The checks of "Get your PS4 ready": this computer is paired with the PS4. */
export interface ReadyChecks {
  remotePlay: boolean;
  /** How many of the lines are not done yet (0: ready). */
  left: number;
}

export function readyChecks(remotePlay: boolean): ReadyChecks {
  return { remotePlay, left: remotePlay ? 0 : 1 };
}

export type SetupStage = "room" | "ready" | "check";

export function setupStages(): SetupStage[] {
  return ["room", "ready", "check"];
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
export type SetupNote = { kind: "rp" };

export function setupNotes(s: {
  /** The checks; left out: not read yet. */
  checks?: ReadyChecks;
}): SetupNote[] {
  return s.checks && !s.checks.remotePlay ? [{ kind: "rp" }] : [];
}
