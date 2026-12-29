/** Who a save is about to go to, and whether that user is activated (lib/saveActivation.test.ts).
 *  Reported once, on a PS5: a save copied to a user who was not activated showed as damaged until
 *  they were. Not seen on a PS4, so the text says "may". */
import type { Ps4User } from "../api/engine";

/** The users in `folders` ("10c8cf6e") the PS4 says are not activated. One it does not list is left
 *  out: nothing is known about them. */
export function notActivatedIn(users: readonly Ps4User[], folders: readonly string[]): Ps4User[] {
  const ids = new Set(folders.map((f) => parseInt(f, 16)));
  return users.filter((u) => !u.activated && ids.has(u.userId >>> 0));
}

/** The users with one of `accounts` (16 hex digits) the PS4 says are not activated. */
export function notActivatedOf(users: readonly Ps4User[], accounts: readonly string[]): Ps4User[] {
  const want = new Set(accounts.map((a) => a.toLowerCase()));
  return users.filter((u) => !u.activated && u.accountId !== null && want.has(u.accountId.toLowerCase()));
}
