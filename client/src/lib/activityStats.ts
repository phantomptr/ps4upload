/** Activity's figures over a time span (lib/activityStats.test.ts). */
import type { ActivityEntry } from "./activity";

export const STATS_DAYS = 30;

export interface ActivityStats {
  done: number;
  failed: number;
  stopped: number;
  /** Bytes the finished jobs moved. */
  bytes: number;
  /** The kind done most often, or null with none done. */
  topKind: ActivityEntry["kind"] | null;
}

/** The finished entries that started in the last `days` days before `now`. */
export function activityStats(entries: readonly ActivityEntry[], now: number, days = STATS_DAYS): ActivityStats {
  const since = now - days * 86_400_000;
  const out: ActivityStats = { done: 0, failed: 0, stopped: 0, bytes: 0, topKind: null };
  const kinds = new Map<ActivityEntry["kind"], number>();
  for (const e of entries) {
    if (e.outcome === "running" || e.startedAt < since) continue;
    out[e.outcome]++;
    if (e.outcome === "done") {
      out.bytes += e.totalBytes || e.bytes || 0;
      kinds.set(e.kind, (kinds.get(e.kind) ?? 0) + 1);
    }
  }
  let best = 0;
  for (const [k, n] of kinds) {
    if (n > best) [best, out.topKind] = [n, k];
  }
  return out;
}
