/**
 * The app's own recent log: what the user did and every engine call that failed. Kept in memory
 * (the last MAX_LINES), and sent with a bug report as `app_log` (one JSON object per line, the
 * engine writes them to logs/app.jsonl).
 */
import { onEngineFailure } from "../api/engine";

export type AppLogLevel = "info" | "warn" | "error";

export interface AppLogLine {
  ts: number;
  level: AppLogLevel;
  message: string;
}

export const MAX_LINES = 500;

const lines: AppLogLine[] = [];

export function appLog(level: AppLogLevel, message: string, now = Date.now()): void {
  lines.push({ ts: now, level, message: message.slice(0, 1000) });
  if (lines.length > MAX_LINES) lines.splice(0, lines.length - MAX_LINES);
}

/** Something the user did ("upload: 2 items to /data"). */
export function logAction(message: string): void {
  appLog("info", message);
}

/** Copies of the kept lines, oldest first. */
export function recentAppLog(): AppLogLine[] {
  return lines.slice();
}

/** The kept lines as JSON lines, for a bug report. */
export function appLogForReport(): string[] {
  return lines.map((l) => JSON.stringify(l));
}

/** For tests. */
export function clearAppLog(): void {
  lines.length = 0;
}

// Every failed engine call lands here.
onEngineFailure((method, path, err) => {
  const reason = err.reason ? ` [${err.reason}]` : "";
  appLog("error", `${method} ${path} → ${err.kind}${err.status ? ` ${err.status}` : ""}${reason}: ${err.message}`);
});
