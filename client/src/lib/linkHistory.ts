/**
 * How a PS4's connection has been holding up, as the engine records it from the app's own status
 * checks (`GET /api/ps4/link-history`, engine `link_drops.rs`): drops, recoveries, a helper that
 * started over, USB drives appearing, the PS4's link (cable or Wi-Fi) once known, and a hint when
 * the connection keeps dropping.
 *
 * Read from the engine only: asking it sends nothing to the PS4.
 */

import { getEngineUrl } from "../state/engine";

export type LinkHintKind = "usb_wifi" | "keeps_dropping";

export interface LinkHint {
  kind: LinkHintKind;
  /** Drops in this episode. */
  drops: number;
  /** The episode's first drop (Unix ms): a dismissal is keyed on it, so a new episode shows again. */
  since_ms: number;
  last_ms: number;
  drive_at_ms?: number;
}

export interface LinkHistory {
  events: Record<string, unknown>[];
  link: { kind: "wired" | "wifi" | "vpn" | "virtual" | "unknown"; iface?: string; at_ms: number } | null;
  hint: LinkHint | null;
  up: boolean | null;
}

/** The PS4's record. Throws when the engine does not answer, or answers 404 (an engine older
 *  than this record). */
export async function fetchLinkHistory(addr: string, opts: { timeoutMs?: number } = {}): Promise<LinkHistory> {
  const q = new URLSearchParams({ addr });
  const res = await fetch(`${getEngineUrl()}/api/ps4/link-history?${q.toString()}`, {
    signal: AbortSignal.timeout(opts.timeoutMs ?? 3_000),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as LinkHistory;
}

/** The hint to show for a PS4 now, or null: none from the engine, the PS4 in rest mode (its
 *  helper is gone by design, not dropping), or the person dismissed this episode. */
export function hintToShow(
  history: LinkHistory | null | undefined,
  opts: { dismissedSince?: number; resting?: boolean },
): LinkHint | null {
  const h = history?.hint;
  if (!h || opts.resting) return null;
  if (h.kind !== "usb_wifi" && h.kind !== "keeps_dropping") return null;
  if (opts.dismissedSince !== undefined && opts.dismissedSince === h.since_ms) return null;
  return h;
}
