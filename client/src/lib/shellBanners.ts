/**
 * The pure parts of the banners above every screen (layout/ShellBanners): when each one shows.
 * lib/shellBanners.test.ts covers them.
 */
import type { UpdateCheck } from "../api/engine";
import { compareVersions } from "./version";

/** The newer version to tell about, or null: none is out, or the person closed its banner. */
export function updateToShow(check: UpdateCheck | null, dismissed: string | null): string | null {
  if (!check || !check.newer || !check.latest) return null;
  return check.latest === dismissed ? null : check.latest;
}

/** Screens that already say the helper is old, with their own Update button. */
const HELPER_PROMPT_HIDDEN_ON = ["/home", "/connection", "/first-run"];

/** Whether the "helper is older than this app" prompt shows: the helper answers with an older
 *  version than the engine (they ship together), on a screen that doesn't say so itself, and the
 *  person has not closed it for this helper version. */
export function helperPromptShows(input: {
  helperVersion: string | undefined;
  engineVersion: string | undefined;
  pathname: string;
  dismissedFor: string | null;
}): boolean {
  const { helperVersion, engineVersion, pathname, dismissedFor } = input;
  if (!helperVersion || !engineVersion) return false;
  if (HELPER_PROMPT_HIDDEN_ON.includes(pathname)) return false;
  if (dismissedFor === helperVersion) return false;
  return (compareVersions(helperVersion, engineVersion) ?? 0) < 0;
}
