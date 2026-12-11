// Ending friends' game (stopping Play while a Play Room has friends in): a question the app already
// asked counts for a few seconds, so the engine's own guard is not answered twice.

let confirmedUntil = 0;

/** The person just said yes to ending friends' game in the app's own question: the next guarded
 *  calls go through without asking again. */
export function friendsConfirmed(forMs = 5000): void {
  confirmedUntil = Date.now() + forMs;
}

/** The person said yes to ending friends' game a moment ago (the stop then carries
 *  `confirm_friends`). */
export function friendsRecentlyConfirmed(): boolean {
  return Date.now() < confirmedUntil;
}
