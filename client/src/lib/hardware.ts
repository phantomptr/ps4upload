/**
 * Hardware's pure parts (lib/hardware.test.ts): the temperature history kept while the screen is
 * open, its graph's points, and the health checks with what to do about each.
 */
import type { Temps } from "../api/engine";
import { compareVersions } from "./version";

/** One temperature reading: when (ms) and the PS4's numbers. */
export interface TempSample {
  at: number;
  cpu: number | null;
  soc: number | null;
}

/** Readings kept: every 5 s for 5 minutes. */
export const HISTORY_SAMPLES = 60;

export function pushSample(history: TempSample[], at: number, t: Temps, max = HISTORY_SAMPLES): TempSample[] {
  const next = [...history, { at, cpu: t.cpu, soc: t.soc }];
  return next.length > max ? next.slice(next.length - max) : next;
}

/** The lowest and highest reading, widened to at least 10 °C so a steady line stays flat. */
export function tempRange(history: TempSample[]): { min: number; max: number } | null {
  const all = history.flatMap((s) => [s.cpu, s.soc]).filter((v): v is number => v !== null);
  if (all.length === 0) return null;
  let min = Math.min(...all);
  let max = Math.max(...all);
  if (max - min < 10) {
    const mid = (min + max) / 2;
    min = Math.floor(mid - 5);
    max = Math.ceil(mid + 5);
  }
  return { min, max };
}

/** An SVG polyline's points for one series (a gap where the PS4 said nothing is skipped). */
export function linePoints(
  values: (number | null)[],
  width: number,
  height: number,
  range: { min: number; max: number },
  slots = HISTORY_SAMPLES,
): string {
  const step = slots > 1 ? width / (slots - 1) : 0;
  const offset = slots - values.length;
  const span = range.max - range.min || 1;
  return values
    .map((v, i) => {
      if (v === null) return null;
      const x = (offset + i) * step;
      const y = height - ((v - range.min) / span) * height;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .filter((p): p is string => p !== null)
    .join(" ");
}

export type CheckTone = "good" | "warn" | "bad" | "idle";

/** What a check's Fix button does from here: set the PS4's clock to this computer's, or list
 *  the leftover files and delete them once asked. */
export type HealthFixAction = "sync_clock" | "clean_junk";

/** One line of the health list: its words (i18n key and params), and a fix with where to do it. */
export interface HealthCheck {
  id: "helper" | "helper_version" | "space" | "goldhen" | "loader_port" | "clock" | "junk";
  tone: CheckTone;
  key: string;
  params?: Record<string, string | number>;
  fixKey?: string;
  fixTo?: string;
  /** A one-click fix. */
  action?: HealthFixAction;
}

export interface HealthInput {
  /** null while the status is not known. */
  helper: { up: boolean; needsPairing: boolean; version?: string } | null;
  engineVersion?: string;
  /** Free bytes on the internal drive; null when not known. */
  internalFree: number | null;
  lowSpaceBytes: number;
  /** How full the internal drive is, 0..100, and from where its bar is red (lib/drives): the line
   *  says "nearly full" there, so the words and the bar agree. Left out: only `lowSpaceBytes` counts. */
  internalUsedPct?: number;
  nearlyFullPct?: number;
  /** /data/GoldHEN: true there, false not there, null not known. */
  goldhen: boolean | null;
  /** The loader port saved for this PS4, or null. */
  savedPort: number | null;
  defaultPort: number;
  /** Seconds the PS4's clock is ahead of this computer's: null not known; left out: no line. */
  clockOffsetS?: number | null;
  /** The leftover files: how many and their size; null not known; left out: no line. */
  junk?: { count: number; size: string } | null;
}

/** A clock this far off is worth fixing (the engine's `off`). */
export const CLOCK_OFF_S = 120;

export function healthChecks(i: HealthInput): HealthCheck[] {
  const out: HealthCheck[] = [];
  const h = i.helper;
  if (!h) out.push({ id: "helper", tone: "idle", key: "health_helper_unknown" });
  else if (!h.up)
    out.push({ id: "helper", tone: "bad", key: "health_helper_down", fixKey: "health_fix_send_helper", fixTo: "/home" });
  else if (h.needsPairing)
    out.push({ id: "helper", tone: "warn", key: "health_helper_pair", fixKey: "health_fix_pair", fixTo: "/connection" });
  else out.push({ id: "helper", tone: "good", key: "health_helper_ok" });

  const cmp = h?.up && h.version && i.engineVersion ? compareVersions(h.version, i.engineVersion) : null;
  if (cmp === null)
    out.push({ id: "helper_version", tone: "idle", key: "health_version_unknown" });
  else if (cmp < 0)
    out.push({
      id: "helper_version",
      tone: "warn",
      key: "health_version_old",
      params: { helper: h?.version ?? "", app: i.engineVersion ?? "" },
      fixKey: "health_fix_update_helper",
      fixTo: "/home",
    });
  else if (cmp > 0)
    out.push({
      id: "helper_version",
      tone: "warn",
      key: "health_version_new",
      params: { helper: h?.version ?? "", app: i.engineVersion ?? "" },
      fixKey: "health_fix_update_app",
      fixTo: "/faq?tab=whats-new",
    });
  else out.push({ id: "helper_version", tone: "good", key: "health_version_ok", params: { version: h?.version ?? "" } });

  if (i.internalFree === null) out.push({ id: "space", tone: "idle", key: "health_space_unknown" });
  else if (i.internalFree < i.lowSpaceBytes)
    out.push({ id: "space", tone: "warn", key: "health_space_low", fixKey: "health_fix_space", fixTo: "/games" });
  else if (i.internalUsedPct !== undefined && i.nearlyFullPct !== undefined && i.internalUsedPct >= i.nearlyFullPct)
    out.push({
      id: "space",
      tone: "warn",
      key: "health_space_tight",
      params: { pct: i.internalUsedPct },
      fixKey: "health_fix_space",
      fixTo: "/games",
    });
  else out.push({ id: "space", tone: "good", key: "health_space_ok" });

  if (i.goldhen === null) out.push({ id: "goldhen", tone: "idle", key: "health_goldhen_unknown" });
  else if (!i.goldhen)
    out.push({ id: "goldhen", tone: "warn", key: "health_goldhen_missing", fixKey: "health_fix_goldhen" });
  else out.push({ id: "goldhen", tone: "good", key: "health_goldhen_ok" });

  if (i.savedPort === null)
    out.push({
      id: "loader_port",
      tone: "idle",
      key: "health_port_default",
      params: { port: i.defaultPort },
      fixKey: "health_fix_port",
      fixTo: "/payloads?tab=send",
    });
  else out.push({ id: "loader_port", tone: "good", key: "health_port_saved", params: { port: i.savedPort } });

  if (i.clockOffsetS !== undefined) {
    if (i.clockOffsetS === null) out.push({ id: "clock", tone: "idle", key: "health_clock_unknown" });
    else if (Math.abs(i.clockOffsetS) > CLOCK_OFF_S) {
      const minutes = Math.round(Math.abs(i.clockOffsetS) / 60);
      out.push({
        id: "clock",
        tone: "warn",
        key: i.clockOffsetS > 0 ? "health_clock_ahead" : "health_clock_behind",
        params: { minutes },
        fixKey: "health_fix_clock",
        action: "sync_clock",
      });
    } else out.push({ id: "clock", tone: "good", key: "health_clock_ok" });
  }

  if (i.junk !== undefined) {
    if (i.junk === null) out.push({ id: "junk", tone: "idle", key: "health_junk_unknown" });
    else if (i.junk.count > 0)
      out.push({
        id: "junk",
        tone: "warn",
        key: "health_junk_found",
        params: { count: i.junk.count, size: i.junk.size },
        fixKey: "health_fix_junk",
        action: "clean_junk",
      });
    else out.push({ id: "junk", tone: "good", key: "health_junk_ok" });
  }
  return out;
}
