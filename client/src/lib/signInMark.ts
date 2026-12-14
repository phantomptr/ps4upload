// The offline sign-in this app last ran, per console, kept on this device.
//
// The sign-in writes its files and settings at once, but the PS4 only uses them after a restart.
// With the user and the console's start time from the moment of the run kept here, Play › Set up
// can say "restart first", and after the restart say what became of that user: still there, or
// gone from the PS4.

import type { RpSignedIn } from "../api/remotePlay";
import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.np_signin_runs.v1";

export interface SignInMark {
  /** The user the sign-in was run for. */
  uid: number;
  /** Its account slot then. */
  slot: number;
  /** Its name then (said back to the user). */
  name: string;
  /** When the console had started (Unix seconds), or null when it could not be read: then the
   *  restart can't be told and the step is not held back. */
  bootSec: number | null;
  /** Where the copy sent came from: the project's release (`project`) or a file picked (`file`). */
  from?: "project" | "file";
  /** It was the 1.4 build, which stops at once on a newer firmware than it knows. */
  build14?: boolean;
}

/** The newest firmware the 1.4 sign-in build starts on (its release notes). */
export const SIGN_IN_14_FIRMWARE = "13.50";

/** Whether `firmware` ("13.52") is newer than the 1.4 sign-in build knows; false when unread. */
export function tooNewForSignIn14(firmware: string | null | undefined): boolean {
  const number = (v: string) => {
    const m = /^(\d{1,2})\.(\d{2})/.exec(v.trim());
    return m ? Number(m[1]) * 100 + Number(m[2]) : 0;
  };
  return number(firmware ?? "") > number(SIGN_IN_14_FIRMWARE);
}

type Kept = Record<string, SignInMark>;

function load(): Kept {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    if (!v || typeof v !== "object") return {};
    const out: Kept = {};
    for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
      const e = x as Partial<SignInMark> | null;
      if (!e || typeof e.uid !== "number" || !e.uid) continue;
      out[k] = {
        uid: e.uid >>> 0,
        slot: typeof e.slot === "number" ? e.slot : 0,
        name: typeof e.name === "string" ? e.name : "",
        bootSec: typeof e.bootSec === "number" && e.bootSec > 0 ? e.bootSec : null,
        ...(e.from === "project" || e.from === "file" ? { from: e.from } : {}),
        ...(typeof e.build14 === "boolean" ? { build14: e.build14 } : {}),
      };
    }
    return out;
  } catch {
    return {};
  }
}

/** Remember the sign-in just run on this console. */
export function keepSignInMark(addr: string, mark: SignInMark): void {
  if (!addr.trim() || !mark.uid) return;
  const all = load();
  all[addr.trim()] = { ...mark, uid: mark.uid >>> 0 };
  safeSetItem(KEY, JSON.stringify(all));
}

/** The sign-in this app last ran on this console, or null. */
export function signInMark(addr: string): SignInMark | null {
  return load()[addr.trim()] ?? null;
}

/** Forget it: the step is done, the sign-in was undone, or the user said to go on without. */
export function clearSignInMark(addr: string): void {
  const all = load();
  if (!(addr.trim() in all)) return;
  delete all[addr.trim()];
  safeSetItem(KEY, JSON.stringify(all));
}

/** When a console that has been on for `uptimeS` seconds started (Unix seconds). */
export function bootSecOf(uptimeS: number | null | undefined, nowMs = Date.now()): number | null {
  return typeof uptimeS === "number" && uptimeS > 0 ? Math.round(nowMs / 1000 - uptimeS) : null;
}

/** Two readings of one start can differ by a clock correction. */
const SAME_BOOT_SLACK_S = 120;

/** What became of the last sign-in run:
 *  - `restart`: the console has not restarted since, so the sign-in is not in use yet;
 *  - `gone`: it restarted (or the restart can't be told) and that user is no longer on it;
 *  - `back`: it restarted (or the restart can't be told) and the user is still there. */
export type SignInPhase =
  | { kind: "none" }
  | { kind: "restart"; mark: SignInMark }
  | { kind: "gone"; mark: SignInMark }
  | { kind: "back"; mark: SignInMark };

export function signInPhase(mark: SignInMark | null, r: Pick<RpSignedIn, "users"> | null, bootNow: number | null): SignInPhase {
  // Nothing read yet: nothing claimed.
  if (!mark || !r) return { kind: "none" };
  if (mark.bootSec !== null && bootNow !== null && Math.abs(bootNow - mark.bootSec) <= SAME_BOOT_SLACK_S) {
    return { kind: "restart", mark };
  }
  // An empty list says nothing, so nobody is called gone on it.
  if (r.users.length > 0 && !r.users.some((u) => u.userId >>> 0 === mark.uid >>> 0)) return { kind: "gone", mark };
  return { kind: "back", mark };
}
