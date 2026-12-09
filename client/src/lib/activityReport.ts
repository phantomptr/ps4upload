/**
 * Activity › Stats, as on the sibling app: totals over the activity the app keeps (the last
 * entries, not a lifetime count). Pure, so a test checks it.
 */
import type { ActivityEntry, ActivityKind } from "./activity";
import { toCsv } from "./csv";

export interface KindStats {
  kind: ActivityKind;
  done: number;
  failed: number;
  stopped: number;
}

export interface ActivityReport {
  total: number;
  done: number;
  failed: number;
  /** Bytes moved by uploads and archive uploads that finished. */
  uploaded: number;
  /** Average time of the ones that ended, in ms (0 when none). */
  avgMs: number;
  byKind: KindStats[];
  /** Ended per day for the last `days` days, oldest first (local days). */
  daily: { day: string; count: number }[];
  /** The fastest finished uploads, by bytes per second. */
  fastest: { label: string; bytes: number; bps: number; at: number }[];
}

const MOVES: ActivityKind[] = ["upload", "extract"];

function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function activityReport(entries: readonly ActivityEntry[], now = Date.now(), days = 30): ActivityReport {
  const ended = entries.filter((e) => e.outcome !== "running" && e.endedAt);
  const kinds = new Map<ActivityKind, KindStats>();
  let uploaded = 0;
  let spent = 0;
  for (const e of ended) {
    const k = kinds.get(e.kind) ?? { kind: e.kind, done: 0, failed: 0, stopped: 0 };
    if (e.outcome === "done") k.done++;
    else if (e.outcome === "failed") k.failed++;
    else k.stopped++;
    kinds.set(e.kind, k);
    spent += Math.max(0, (e.endedAt ?? 0) - e.startedAt);
    if (e.outcome === "done" && MOVES.includes(e.kind)) uploaded += e.bytes ?? e.totalBytes ?? 0;
  }
  const counts = new Map<string, number>();
  for (const e of ended) counts.set(dayKey(e.endedAt as number), (counts.get(dayKey(e.endedAt as number)) ?? 0) + 1);
  const daily: { day: string; count: number }[] = [];
  for (let i = days - 1; i >= 0; i--) {
    const key = dayKey(now - i * 86_400_000);
    daily.push({ day: key, count: counts.get(key) ?? 0 });
  }
  const fastest = ended
    .filter((e) => e.outcome === "done" && MOVES.includes(e.kind) && (e.bytes ?? 0) > 0)
    .map((e) => {
      const secs = Math.max(1, ((e.endedAt as number) - e.startedAt) / 1000);
      return { label: e.label, bytes: e.bytes as number, bps: (e.bytes as number) / secs, at: e.endedAt as number };
    })
    .sort((a, b) => b.bps - a.bps)
    .slice(0, 5);
  return {
    total: ended.length,
    done: ended.filter((e) => e.outcome === "done").length,
    failed: ended.filter((e) => e.outcome === "failed").length,
    uploaded,
    avgMs: ended.length ? Math.round(spent / ended.length) : 0,
    byKind: [...kinds.values()].sort((a, b) => b.done + b.failed + b.stopped - (a.done + a.failed + a.stopped)),
    daily,
    fastest,
  };
}

/** Every ended entry as CSV: kind, label, detail, outcome, started, ended (ISO), seconds, bytes. */
export function activityCsv(entries: readonly ActivityEntry[]): string {
  const rows: (string | number)[][] = [["kind", "label", "detail", "outcome", "started", "ended", "seconds", "bytes"]];
  for (const e of entries) {
    if (e.outcome === "running" || !e.endedAt) continue;
    rows.push([
      e.kind,
      e.label,
      e.detail ?? "",
      e.outcome,
      new Date(e.startedAt).toISOString(),
      new Date(e.endedAt).toISOString(),
      Math.round((e.endedAt - e.startedAt) / 1000),
      e.bytes ?? "",
    ]);
  }
  return toCsv(rows);
}
