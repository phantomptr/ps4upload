import { safeGetItem, safeSetItem } from "./safeStorage";

/** Where each log was last cleared on this device: the end of what it said then (for the engine's
 *  log, the time of its newest line). */
const KEY = "ps4upload.logs.cleared.v1";
/** How much of a log's end is kept to find the place again. */
const MARK_CHARS = 400;

function marks(): Record<string, string> {
  try {
    const v: unknown = JSON.parse(safeGetItem(KEY) ?? "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** The mark of a log, or "" when it was not cleared. */
export function clearMark(log: string): string {
  const m = marks()[log];
  return typeof m === "string" ? m : "";
}

/** Clears a log that says `text` now; the mark to show it from. */
export function setClearMark(log: string, text: string): string {
  const mark = text.slice(-MARK_CHARS);
  safeSetItem(KEY, JSON.stringify({ ...marks(), [log]: mark }));
  return mark;
}

/** What a log said after its mark; all of it when the mark is gone (a new log, or one that moved
 *  on past it). */
export function afterMark(text: string, mark: string): string {
  if (!mark) return text;
  const at = text.lastIndexOf(mark);
  return at < 0 ? text : text.slice(at + mark.length).replace(/^\r?\n/, "");
}
