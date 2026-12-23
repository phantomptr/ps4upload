// After the restart: did the offline sign-in take, and if not, why most likely.
//
// The sign-in writes its files at once, and the PS4 uses them from the next start. Most people
// whose sign-in "didn't work" are at one of a few points the app can read: the helper isn't back
// after the restart, the PS4 hasn't restarted yet, another user (or nobody) is signed in, or the
// account lost its account ID. This reads them in that order. Pure, so the checklist and the
// tests agree.

import { signInThere, type NpState } from "../api/npSignin";
import type { RpSignedIn } from "../api/remotePlay";
import { tooNewForSignIn14, type SignInMark, type SignInPhase } from "./signInMark";

export type SignInCheckRow = "helper" | "restarted" | "user" | "account" | "signed_in";

/** Each cause the app can tell, most likely first. */
export type SignInCause =
  /** The helper does not answer: after the restart the jailbreak and the helper go again. */
  | "helper_away"
  /** The console has not restarted since the sign-in ran. */
  | "not_restarted"
  /** Nobody is signed in on the PS4. */
  | "no_user"
  /** Someone other than the user the sign-in was run for is signed in. */
  | "other_user"
  /** The account lost its account ID (a restart can drop it). */
  | "not_activated"
  /** The copy sent was a file picked by hand: its version can't be told. */
  | "file_version"
  /** The sign-in build does not start on this PS4's firmware: nothing was signed in. */
  | "firmware"
  /** None of the above: the PS4 dropped it. */
  | "not_kept";

export interface SignInCheckInput {
  mark: SignInMark;
  /** The engine and the helper both answer. */
  connected: boolean;
  phase: SignInPhase;
  /** Who uses the PS4 now, or null when unread. */
  read: RpSignedIn | null;
  /** The signed-in user's sign-in state now, or null when unread. */
  np: Pick<NpState, "signedIn" | "activated" | "files"> | null;
  /** The PS4's firmware ("13.52"), when known. */
  firmware?: string | null;
}

export interface SignInCheck {
  /** Each row: true done, false not, null can't be told yet. */
  rows: Record<SignInCheckRow, boolean | null>;
  causes: SignInCause[];
  /** The PS4 restarted and shows the account as signed in: nothing left to check. */
  done: boolean;
}

export const SIGN_IN_CHECK_ROWS: readonly SignInCheckRow[] = ["helper", "restarted", "user", "account", "signed_in"];

export function signInCheck({ mark, connected, phase, read: r, np, firmware }: SignInCheckInput): SignInCheck {
  const read = connected ? r : null;
  const restarted = !connected || phase.kind === "none" ? null : phase.kind !== "restart";
  const user = !read ? null : read.signedIn && (read.userId ?? 0) >>> 0 === mark.uid >>> 0;
  const account = !read || !read.signedIn ? null : read.hasAccount;
  // The state read is the signed-in user's: about the sign-in run only when that is its user.
  const signedIn = restarted !== true || !np || user !== true ? null : signInThere(np);
  const rows = { helper: connected, restarted, user, account, signed_in: signedIn };

  const causes: SignInCause[] = [];
  // (A mark from before the app kept which build it was: 1.4 was the only one then.)
  const neverRan = mark.build14 !== false && tooNewForSignIn14(firmware) && !(np && signInThere(np));
  if (!connected) causes.push("helper_away");
  // No restart, user or other file changes that: nothing else is worth trying.
  else if (neverRan) causes.push("firmware");
  else if (restarted === false) causes.push("not_restarted");
  else if (restarted === true) {
    if (read && !read.signedIn) causes.push("no_user");
    else if (user === false) causes.push("other_user");
    if (account === false) causes.push("not_activated");
    // A cause above explains it already: the sign-in can't be judged until it is fixed.
    if (signedIn === false && causes.length === 0) {
      if (mark.from === "file") causes.push("file_version");
      causes.push("not_kept");
    }
  }
  return { rows, causes, done: restarted === true && signedIn === true };
}
