// Starting a game while another one is running.
//
// Asking the console to start a second game over a running one does not work from here, so the
// running one is closed first: the app's own Stop, a wait until it is gone, and a few seconds for
// the console to settle. The PS4 asks before closing a game for another one, and so does this.

/** The game or app running: its title, or null when the helper can't tell which. */
export interface RunningGame {
  titleId: string | null;
}

/** How long the console is given after the old game is gone. */
export const SETTLE_AFTER_CLOSE_MS = 8_000;
/** How long the closed game has to go. */
const GONE_POLL_MS = 500;
const GONE_TRIES = 30;
/** How often the first look is tried. */
const FIRST_READ_TRIES = 3;

export interface SwapDeps {
  /** What runs now, or null for nothing. */
  running: () => Promise<RunningGame | null>;
  /** Ask the user whether to close `other`. */
  confirm: (other: RunningGame) => Promise<boolean>;
  /** Close what runs; false when it could not be closed. */
  close: () => Promise<boolean>;
  sleep: (ms: number) => Promise<void>;
}

export type SwapOutcome =
  /** Nothing was running: launch. */
  | "clear"
  /** The game asked for runs already: nothing to launch. */
  | "running"
  /** The other game was closed and the console has settled: launch. */
  | "closed"
  /** The user kept the running game: do not launch. */
  | "cancelled"
  /** The running game would not close: do not launch over it. */
  | "close_failed";

/** Makes way for `titleId`. Launch only on "clear" or "closed". */
export async function closeRunningGameFirst(titleId: string, deps: SwapDeps): Promise<SwapOutcome> {
  // A read that keeps failing goes ahead: the launch itself will say what is wrong. A single
  // blip must not, because launching over a running game closes both.
  let other: RunningGame | null = null;
  for (let i = 0; i < FIRST_READ_TRIES; i++) {
    try {
      other = await deps.running();
      break;
    } catch {
      if (i + 1 < FIRST_READ_TRIES) await deps.sleep(GONE_POLL_MS);
    }
  }
  if (!other) return "clear";
  if (other.titleId === titleId) return "running";
  if (!(await deps.confirm(other))) return "cancelled";
  if (!(await deps.close())) return "close_failed";
  for (let i = 0; i < GONE_TRIES; i++) {
    // A failed read says nothing about the game: it counts as a try, never as "gone".
    const left = await deps.running().catch(() => other);
    if (!left) {
      await deps.sleep(SETTLE_AFTER_CLOSE_MS);
      return "closed";
    }
    await deps.sleep(GONE_POLL_MS);
  }
  return "close_failed";
}
