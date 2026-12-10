/**
 * The pure parts of the banners above every screen (layout/ShellBanners): when each one shows.
 * lib/shellBanners.test.ts covers them.
 */
import type { UpdateCheck } from "../api/engine";
import { safeGetItem, safeSetItem } from "./safeStorage";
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

const HELPER_DISMISSED_KEY = "ps4upload.helperPrompt.dismissed.v1";

function readDismissed(): Record<string, string> {
  try {
    const v: unknown = JSON.parse(safeGetItem(HELPER_DISMISSED_KEY) ?? "{}");
    if (!v || typeof v !== "object" || Array.isArray(v)) return {};
    return Object.fromEntries(Object.entries(v).filter(([, s]) => typeof s === "string")) as Record<string, string>;
  } catch {
    return {};
  }
}

/** The helper version the person closed the "helper is older" prompt for on this PS4, or null.
 *  Kept between starts: the prompt comes back only for another helper version. */
export function helperDismissedFor(addr: string): string | null {
  return readDismissed()[addr] ?? null;
}

export function dismissHelperPrompt(addr: string, helperVersion: string): void {
  safeSetItem(HELPER_DISMISSED_KEY, JSON.stringify({ ...readDismissed(), [addr]: helperVersion }));
}

/** How long after the app opened an engine that has not answered yet is still "starting": longer
 *  than the desktop app's own 30 s wait for it (src-tauri engine.rs), so a slow first start (a
 *  fresh engine being scanned after an update) is not shown as stopped while it comes up. */
export const ENGINE_STARTUP_GRACE_MS = 35_000;
/** Misses in a row before the engine counts as down: one slow answer is not an engine gone. */
export const ENGINE_MISSES_TO_DOWN = 2;

export type EngineView = "checking" | "starting" | "up" | "down";

/** What the app makes of one answer (or miss) from its engine. */
export function engineVerdict(input: {
  up: boolean;
  /** It answered at least once since the app opened. */
  everUp: boolean;
  /** Misses in a row, this one included. */
  misses: number;
  /** Time since the app opened. */
  sinceOpenMs: number;
  before: EngineView;
}): EngineView {
  const { up, everUp, misses, sinceOpenMs, before } = input;
  if (up) return "up";
  // Not answered yet while it starts with the app: starting, not down.
  if (!everUp && sinceOpenMs < ENGINE_STARTUP_GRACE_MS) return "starting";
  if (before === "down") return "down";
  // Not confirmed yet: keep what was shown and ask again soon.
  if (misses < ENGINE_MISSES_TO_DOWN) return before === "checking" ? "starting" : before;
  return "down";
}
