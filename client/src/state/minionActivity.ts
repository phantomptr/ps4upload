/**
 * What was done from Minion (the PS4 browser pages) goes into Activity while the app runs, like
 * the app's own actions: uninstalls, payloads sent and downloaded, cheats added, save backups and
 * restores, the helper sent, installs stopped, USB drives ejected, leftovers
 * deleted. Installs and uploads are the engine's queue, which Activity already
 * follows (state/installQueue.ts). The engine keeps the last 100 in memory
 * (`GET /api/minion/activity`); an event from before the app opened is not repeated.
 */
import { request } from "../api/engine";
import type { ActivityKind } from "../lib/activity";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useActivity } from "./activity";

const POLL_MS = 5_000;
const SEEN_KEY = "ps4upload.minionActivitySeen.v1";
/** The second line of each entry: where it was done. */
const DETAIL = "PS4Upload Minion";

export interface MinionEvent {
  id: number;
  atMs: number;
  kind: ActivityKind;
  label: string;
  addr: string;
  ok: boolean;
  error: string;
}

const KINDS: readonly ActivityKind[] = [
  "uninstall",
  "payload",
  "payload_download",
  "cheat_download",
  "save_backup",
  "save_restore",
  "helper",
  "install_cancel",
  "eject",
  "delete",
];

export function parseMinionEvents(v: unknown): MinionEvent[] {
  const list = v && typeof v === "object" ? (v as { events?: unknown }).events : null;
  if (!Array.isArray(list)) return [];
  const out: MinionEvent[] = [];
  for (const e of list) {
    if (!e || typeof e !== "object") continue;
    const o = e as Record<string, unknown>;
    const kind = KINDS.find((k) => k === o.kind);
    if (!kind || typeof o.id !== "number" || typeof o.at_ms !== "number") continue;
    out.push({
      id: o.id,
      atMs: o.at_ms,
      kind,
      label: typeof o.label === "string" ? o.label : "",
      addr: typeof o.addr === "string" ? o.addr : "",
      ok: o.ok === true,
      error: typeof o.error === "string" ? o.error : "",
    });
  }
  return out;
}

/** The events newer than `seenAt` become Activity entries; returns the newest time seen. On the
 *  first look (`seenAt` null) nothing is written: it only learns where things are. */
export function noteMinionEvents(events: MinionEvent[], seenAt: number | null): number {
  let newest = seenAt ?? 0;
  for (const e of events) {
    newest = Math.max(newest, e.atMs);
    if (seenAt === null || e.atMs <= seenAt) continue;
    const { start, finish } = useActivity.getState();
    const id = start(e.kind, e.label, { addr: e.addr || undefined, detail: DETAIL });
    if (e.ok) finish(id, "done");
    else finish(id, "failed", { error: e.error || undefined });
  }
  return newest;
}

let started = false;

/** Looks at Minion's events every 5 s while the app runs (called once at start). */
export function startMinionActivityWatch(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  const stored = Number(safeGetItem(SEEN_KEY));
  let seenAt: number | null = Number.isFinite(stored) && stored > 0 ? stored : null;
  const loop = async () => {
    try {
      const events = parseMinionEvents(await request("/api/minion/activity", { quiet: true }));
      seenAt = noteMinionEvents(events, seenAt);
      safeSetItem(SEEN_KEY, String(seenAt));
    } catch {
      // The engine is not there yet, or is an older one; try again later.
    }
    setTimeout(() => void loop(), POLL_MS);
  };
  void loop();
}
