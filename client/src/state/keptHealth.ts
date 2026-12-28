import type { HealthCheck } from "../lib/hardware";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

/** The last whole health check of a PS4, kept past a restart of the app: what it said is wanted
 *  most when the PS4 is off or has crashed since. On this device only. */
export interface KeptHealth {
  checks: HealthCheck[];
  at: number;
}

export const KEPT_HEALTH_KEY = "ps4upload.health.last.v1";
/** PS4s remembered; the oldest check goes first. */
const KEPT_MAX = 8;

function readKept(): Record<string, KeptHealth> {
  try {
    const all: unknown = JSON.parse(safeGetItem(KEPT_HEALTH_KEY) ?? "{}");
    if (!all || typeof all !== "object") return {};
    return Object.fromEntries(
      Object.entries(all as Record<string, Partial<KeptHealth> | null>).filter(
        ([, k]) =>
          typeof k?.at === "number" &&
          Array.isArray(k.checks) &&
          k.checks.every((c: unknown) => !!c && typeof (c as HealthCheck).id === "string" && typeof (c as HealthCheck).key === "string"),
      ),
    ) as Record<string, KeptHealth>;
  } catch {
    return {};
  }
}

/** Lines that stay grey on a PS4 where all is well: they are no reason to wait. */
const MAY_BE_IDLE = new Set<HealthCheck["id"]>(["loader_port", "helper_version"]);

/** The helper answered, and so did everything asked of it: not one still being looked at, nor one
 *  the PS4 stopped answering in the middle of. */
export function isWhole(checks: HealthCheck[]): boolean {
  return (
    checks.some((c) => c.id === "helper" && c.tone === "good") &&
    checks.every((c) => c.tone !== "idle" || MAY_BE_IDLE.has(c.id))
  );
}

/** Keeps `checks`, unless they are not whole: that must not take the place of one that says something. */
export function keepHealth(addr: string, checks: HealthCheck[], at: number = Date.now()): void {
  if (!isWhole(checks)) return;
  const all = { ...readKept(), [addr]: { checks, at } };
  const newest = Object.entries(all).sort(([, a], [, b]) => b.at - a.at);
  safeSetItem(KEPT_HEALTH_KEY, JSON.stringify(Object.fromEntries(newest.slice(0, KEPT_MAX))));
}

export function keptHealth(addr: string): KeptHealth | null {
  return readKept()[addr] ?? null;
}

/** What needed attention, without the buttons that would act on a PS4 that is not there. */
export function keptProblems(kept: KeptHealth): HealthCheck[] {
  return kept.checks.filter((c) => c.tone === "warn" || c.tone === "bad").map((c) => ({ ...c, action: undefined }));
}
