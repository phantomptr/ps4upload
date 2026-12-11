/**
 * What TV mode's console card shows, from what the app knows (ported from PS5Upload, trimmed):
 *
 * - `none`: no PS4 added yet (Add your PS4);
 * - `checking`: the Remote Play pairing is being read;
 * - `playing`: a Remote Play session runs (Resume);
 * - `setup`: the PS4 is not paired for Remote Play (Set up Remote Play);
 * - `ready`: paired, and Remote Play starts it (a PS4 in rest mode is woken first).
 */
export type TvCardState = "none" | "checking" | "playing" | "setup" | "ready";

export function tvCardState(s: {
  hasConsole: boolean;
  /** null: not known yet. */
  paired: boolean | null;
  streaming: boolean;
}): TvCardState {
  if (!s.hasConsole) return "none";
  if (s.streaming) return "playing";
  if (s.paired === null) return "checking";
  return s.paired ? "ready" : "setup";
}

/** The card's main button: what it does, and so which one takes the focus. */
export type TvPrimary = "add" | "resume" | "setup" | "play";

export function tvPrimary(state: TvCardState): TvPrimary {
  if (state === "none") return "add";
  if (state === "playing") return "resume";
  if (state === "setup") return "setup";
  return "play";
}

/** The test id of the button the remote starts on. */
export function tvFocusTarget(primary: TvPrimary): string {
  return `tv-${primary}`;
}

/** Where the main button goes: Remote Play, its setup, or adding a PS4. */
export function tvPrimaryRoute(primary: TvPrimary): string {
  return primary === "add" ? "/connection" : primary === "setup" ? "/play/setup" : "/play";
}
