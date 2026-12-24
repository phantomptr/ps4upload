// Setting up Play: the steps from a fresh console to a picture in the app, and which of them are
// done, from what the app can read. Pure, so the checklist, Home's Play card and the tests agree
// on every state.

import { signInThere, type NpState } from "../../../api/npSignin";
import type { RpSignedIn } from "../../../api/remotePlay";
import { firmwareNumber } from "../../../lib/loaderStart";

export type SetupKey = "connect" | "user" | "account" | "signin" | "service" | "rest" | "pair" | "play";

/** ok: done. todo: the next thing to do here. wait: can't be checked or done until an earlier
 *  step is. manual: only the console can show it; the user ticks it. optional: not needed to
 *  play (only the console can show it; the user may tick it). */
export type SetupState = "ok" | "todo" | "wait" | "manual" | "optional";

export const SETUP_ORDER: readonly SetupKey[] = ["connect", "user", "account", "signin", "service", "rest", "pair", "play"];

export interface SetupInput {
  /** The engine and the PS4's helper both answer. */
  connected: boolean;
  /** Who uses the PS4, or null while unread. */
  read: RpSignedIn | null;
  /** The signed-in user's PlayStation Network state, or null when unread. */
  np: NpState | null;
  /** This app is paired with the console. */
  paired: boolean;
  /** It was, and the PS4 no longer takes that pairing: the pair step opens whatever the steps
   *  before it say (it was the way out of the stream's error, and had no Pair button). */
  stale?: boolean;
  /** The user ticked that Remote Play is on in the PS4's settings. */
  on: boolean;
  /** The user ticked the rest-mode settings for this console. */
  restOk: boolean;
  /** A picture has come through from this console. */
  played: boolean;
  /** The offline sign-in was run for this user and the console has not restarted since
   *  (lib/signInMark.ts): its files are there, but the PS4 does not use them yet. */
  signInWaitsRestart?: boolean;
}

export function setupStates(i: SetupInput): Record<SetupKey, SetupState> {
  const r = i.connected ? i.read : null;
  // A step is judged once the one before it is done; until then it waits.
  const after = (prev: SetupState, ok: boolean | undefined): SetupState =>
    prev !== "ok" || ok === undefined ? "wait" : ok ? "ok" : "todo";

  const connect: SetupState = i.connected ? "ok" : "todo";
  const user = after(connect, r ? r.signedIn : undefined);
  const account = after(user, r ? r.hasAccount : undefined);
  // Only after a restart: the sign-in writes its files at once, the PS4 uses them from the next
  // start.
  const signin = after(account, i.np ? signInThere(i.np) && !i.signInWaitsRestart : undefined);
  // The app can't read this setting: ticked by hand, or a pairing shows it was on (the PS4 gives
  // the number to pair with only while it is), also one the PS4 has since forgotten.
  const service: SetupState = i.on || i.paired || i.stale ? "ok" : signin === "ok" ? "manual" : "wait";
  // Only for starting Play while the PS4 is in rest mode: someone who turns the console on
  // themselves never needs it, so it is never the step in the way.
  const rest: SetupState = i.restOk ? "ok" : "optional";
  // Pairing needs Remote Play on; a pairing kept from before still counts when the console is away.
  const pair: SetupState = i.paired ? "ok" : service === "ok" ? "todo" : "wait";
  const play: SetupState = i.played ? "ok" : pair === "ok" ? "todo" : "wait";
  return { connect, user, account, signin, service, rest, pair, play };
}

/** A PS4 below firmware 8.00 speaks an older Remote Play, which was never tried on one. Not known:
 *  not said. */
export function untestedForPlay(firmware: string | null | undefined): boolean {
  const fw = firmwareNumber(firmware);
  return fw !== null && fw < 800;
}

/** The step to open: the first one that is not done (a manual one counts as not done, an
 *  optional one is skipped). */
export function nextStep(s: Record<SetupKey, SetupState>): SetupKey | null {
  return SETUP_ORDER.find((k) => s[k] !== "ok" && s[k] !== "optional") ?? null;
}

/** Done out of the steps that count: an optional step not taken is left out. */
export function setupProgress(s: Record<SetupKey, SetupState>): { done: number; total: number } {
  const counted = SETUP_ORDER.filter((k) => s[k] !== "optional");
  return { done: counted.filter((k) => s[k] === "ok").length, total: counted.length };
}

/** Ready to play: paired (the rest of the list is how you get there, and a pairing kept from
 *  before still works). */
export function playReady(s: Record<SetupKey, SetupState>): boolean {
  return s.pair === "ok";
}

/** What the PS4 said of its user, for the screen and a bug report: never a name or an account. */
export function userFacts(r: RpSignedIn): string {
  return `signed_in=${r.signedIn ? "yes" : "no"} account=${r.hasAccount ? "yes" : "no"} users=${r.users.length}`;
}

/** What the PS4 holds of the account's sign-in, for the screen and a bug report: never the online
 *  ID itself. */
export function signInFacts(np: NpState | null): string {
  if (!np) return "sign-in state=unread";
  const yn = (b: boolean) => (b ? "yes" : "no");
  return [
    `slot=${np.slot}`,
    `online_id=${yn(!!np.onlineId.trim())}`,
    `auth.dat=${yn(np.files.authDat)}`,
    `config.dat=${yn(np.files.configDat)}`,
    `np_sub_account=${np.subAccount ?? "?"}`,
  ].join(" ");
}
