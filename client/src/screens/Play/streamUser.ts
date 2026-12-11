// Which PS4 user a stream plays as, and playing on the PS4 itself while it streams.
//
// A pairing is made for one PS4 user, and a stream always signs in as that user. When a controller
// at the PS4 picks the same user, the PS4 ends the stream ("Server shutting down"). So to play on
// the couch while friends watch (Go live) or join (a Play Room), the stream has to run as a second
// paired user. Pure, so the Play page, Set up and the tests agree.

import type { RpSignedIn, RpUser } from "../../api/remotePlay";
import { chosenRpUser, rpUserName } from "../../lib/rpUsers";

/** The name to show for "Streams as", or null when the pairing has none: the label is then left
 *  out. */
export function streamsAsName(users: readonly RpUser[]): string | null {
  return rpUserName(chosenRpUser(users));
}

/** Where the "Add another PS4 user" guide stands, from who the PS4 says is using it:
 *  - unknown: it can't be read (no helper, an older engine);
 *  - nobody: nobody is in front on the PS4;
 *  - no_account: the user in front has no account ID yet (Set up's own steps cover it);
 *  - paired_in_front: the user in front is already paired (`name` when the pairing has one);
 *    switch to the other user on the PS4;
 *  - new_in_front: a user not paired yet is in front: pair now;
 *  - added: the user in front was paired since the guide opened (`before`). */
export type AddUserStep =
  | { kind: "unknown" }
  | { kind: "nobody" }
  | { kind: "no_account" }
  | { kind: "paired_in_front"; name: string | null }
  | { kind: "new_in_front" }
  | { kind: "added"; name: string | null };

export function addUserStep(read: RpSignedIn | null | undefined, users: readonly RpUser[], before: readonly string[]): AddUserStep {
  if (!read) return { kind: "unknown" };
  if (!read.signedIn) return { kind: "nobody" };
  if (!read.hasAccount) return { kind: "no_account" };
  const u = users.find((x) => x.id === read.paired);
  if (!u) return { kind: "new_in_front" };
  const name = rpUserName(u) ?? (read.name.trim() || null);
  return before.includes(u.id) ? { kind: "paired_in_front", name } : { kind: "added", name };
}

/** The heads-up before someone picks the stream's user on the couch: the engine saw that user in
 *  front on the PS4 when the stream started, the picture is off here (the way to play on the TV),
 *  and a Play Room or Go live is open on this stream. Only ever a note: nothing waits on it. */
export function showSameUserHeadsUp(o: { sameUserInFront: boolean; pictureHere: boolean; couch: boolean }): boolean {
  return o.sameUserInFront && !o.pictureHere && o.couch;
}

/** Play › Set up, opened at the "Add another PS4 user" guide. */
export const ADD_USER_PATH = "/play/setup?add=user";
