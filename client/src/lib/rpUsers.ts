// The PS4 users a console is paired as, for Remote Play.
//
// A pairing (registration) is made for one PSN account, and a stream signs in the user it was made
// for. The engine keeps one pairing per user and which one is chosen (Start, Wake and Wake & sign
// in use it); `GET /api/ps4/rp/status` lists them. An engine that keeps only one pairing lists
// none, and everything about several users stays hidden.

import type { RpSignedIn, RpUser } from "../api/remotePlay";

/** The user Start plays as, or null when the console is not paired (or the engine lists none). */
export function chosenRpUser(users: readonly RpUser[]): RpUser | null {
  return users.find((u) => u.chosen) ?? null;
}

/** The name the pairing kept, or null: the engine calls one that kept none "user N". */
export function rpUserName(u: RpUser | null | undefined): string | null {
  const name = (u?.name ?? "").trim();
  return !name || /^user \d+$/i.test(name) ? null : name;
}

/** Where a paired user stands on the console:
 *  - here: a user on the PS4 has the pairing's account (`name` is the PS4's name for that user
 *    now, when it could be read);
 *  - gone: no user on the PS4 has that account any more (removed, or the PS4 was reset);
 *  - unknown: the pairing kept no account (or the engine does not say), or nothing was read. */
export type RpUserPlace = { state: "here"; uid: number; name: string | null } | { state: "gone" } | { state: "unknown" };

/** Each paired user's place on the console, by pairing id. Only users with an account count: with
 *  none at all every place is unknown, so nothing reads as gone that might not be. */
export function rpUserPlaces(users: readonly RpUser[], read: RpSignedIn | null | undefined): Map<string, RpUserPlace> {
  const out = new Map<string, RpUserPlace>();
  const withAccount = (read?.users ?? []).filter((u) => u.hasAccount);
  for (const u of users) {
    const hit = withAccount.find((x) => x.paired === u.id);
    if (hit) out.set(u.id, { state: "here", uid: hit.userId, name: hit.name.trim() || null });
    else out.set(u.id, { state: u.accountKnown && withAccount.length > 0 ? "gone" : "unknown" });
  }
  return out;
}
