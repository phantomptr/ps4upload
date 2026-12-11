/**
 * The app's own recent log: what the user did and every engine call that failed. Kept in memory
 * (the last MAX_LINES), and sent with a bug report as `app_log` (one JSON object per line, the
 * engine writes them to logs/app.jsonl).
 */
import { onEngineFailure } from "../api/engine";
import { setLogSink } from "../state/logs";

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
export function appLogForReport(sinceMs?: number): string[] {
  return lines.filter((l) => sinceMs === undefined || l.ts >= sinceMs).map((l) => JSON.stringify(l));
}

/** Bug Report's "when did it happen?" choices: how far back the logs go. */
export const REPORT_RANGES = [
  { key: "br_range_15m", ms: 15 * 60_000 },
  { key: "br_range_1h", ms: 60 * 60_000 },
  { key: "br_range_6h", ms: 6 * 3600_000 },
  { key: "br_range_24h", ms: 24 * 3600_000 },
  { key: "br_range_7d", ms: 7 * 24 * 3600_000 },
] as const;
export type ReportRange = (typeof REPORT_RANGES)[number]["key"];

/** For tests. */
export function clearAppLog(): void {
  lines.length = 0;
}

// Play's own lines (state/logs.ts); its debug ones are left out.
setLogSink((level, message) => {
  if (level !== "debug") appLog(level, message);
});

// Every failed engine call lands here.
onEngineFailure((method, path, err) => {
  const reason = err.reason ? ` [${err.reason}]` : "";
  appLog("error", `${method} ${path} → ${err.kind}${err.status ? ` ${err.status}` : ""}${reason}: ${err.message}`);
});
