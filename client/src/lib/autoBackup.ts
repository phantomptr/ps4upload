/**
 * The automatic save backups' pure parts: the choices, a pass in words, a backup's date.
 * lib/autoBackup.test.ts covers them.
 */
import type { AutoBackupPass, AutoBackupState } from "../api/engine";
import { explainReason, type PlainError } from "./errorText";

/** How often, in minutes: every 15 minutes, hour, 6 hours, day. */
export const INTERVAL_CHOICES: readonly number[] = [15, 60, 360, 1440];
export const KEEP_CHOICES: readonly number[] = [1, 3, 5, 10, 20, 50];

/** The i18n key that names an interval. */
export function intervalKey(minutes: number): string {
  switch (minutes) {
    case 15:
      return "auto_backup_every_15m";
    case 60:
      return "auto_backup_every_1h";
    case 360:
      return "auto_backup_every_6h";
    case 1440:
      return "auto_backup_every_24h";
    default:
      return "auto_backup_every_minutes";
  }
}

export function sameHost(a: string, b: string): boolean {
  const h = (x: string) => x.trim().toLowerCase().replace(/:\d+$/, "");
  return h(a) === h(b);
}

/** Whether this PS4's saves are backed up by themselves. */
export function isOnFor(state: AutoBackupState, addr: string): boolean {
  return state.settings.enabled && state.settings.consoles.some((c) => sameHost(c, addr));
}

/** The engine's view of this PS4 (its last pass, the next one). */
export function consoleOf(state: AutoBackupState, addr: string) {
  return state.consoles.find((c) => sameHost(c.addr, addr));
}

/** A backup folder's date (`20261208-093000`, UTC) as a Date; null when it doesn't read. */
export function stampToDate(created: string): Date | null {
  const m = /^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})/.exec(created);
  if (!m) return null;
  const [y, mo, d, h, mi, s] = m.slice(1).map(Number);
  const t = Date.UTC(y, mo - 1, d, h, mi, s);
  return Number.isNaN(t) ? null : new Date(t);
}

/** What a pass did, as sentences: what went wrong, else what it backed up and what waits. */
export function passWords(pass: AutoBackupPass): PlainError[] {
  if (pass.error) return [explainReason(pass.reason, pass.error)];
  const out: PlainError[] = [];
  if (pass.backedUp.length > 0)
    out.push({ key: "auto_backup_did", params: { n: pass.backedUp.length }, details: "" });
  else out.push({ key: "auto_backup_nothing_new", details: "" });
  const open = pass.waiting.filter((w) => w.why === "game_open").length;
  if (open > 0) out.push({ key: "auto_backup_waiting_game", params: { n: open }, details: "" });
  const notSent = pass.backedUp.filter((b) => b.server && !b.server.ok);
  if (notSent.length > 0)
    out.push({
      key: "auto_backup_server_failed",
      params: { n: notSent.length },
      details: notSent.map((b) => `${b.titleId}: ${b.server?.error ?? ""}`).join(", "),
    });
  const failed = pass.waiting.filter((w) => w.why !== "game_open");
  if (failed.length > 0)
    out.push({
      key: "auto_backup_some_failed",
      params: { n: failed.length },
      details: failed.map((w) => `${w.titleId}: ${w.why}`).join(", "),
    });
  return out;
}
