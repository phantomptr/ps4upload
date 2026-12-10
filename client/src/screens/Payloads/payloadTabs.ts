export type PayloadTabId = "catalog" | "ps4" | "send";

/** One job each: get and update payloads, see what runs on the PS4, send a file of your own. */
export const PAYLOAD_TABS: readonly PayloadTabId[] = ["catalog", "ps4", "send"];

/** The tab a bare /payloads opens on: what runs on the PS4 once its helper answers, the library
 *  before that. */
export function defaultPayloadTab(connected: boolean): PayloadTabId {
  return connected ? "ps4" : "catalog";
}

/** Where the tabs of earlier versions are now. */
const OLD_TABS = new Map<string | null, { tab: PayloadTabId; open: string | null }>([
  ["library", { tab: "catalog", open: null }],
  ["sources", { tab: "catalog", open: "sources" }],
  ["running", { tab: "ps4", open: "processes" }],
  ["processes", { tab: "ps4", open: "processes" }],
  ["ports", { tab: "ps4", open: "processes" }],
]);

/** The tab a `?tab=` asks for (an earlier version's too) and the part of it `?open=` unfolds. */
export function resolvePayloadTab(
  tab: string | null,
  open: string | null,
  fallback: PayloadTabId,
): { tab: PayloadTabId; open: string | null } {
  const current = PAYLOAD_TABS.find((t) => t === tab);
  if (current) return { tab: current, open };
  return OLD_TABS.get(tab) ?? { tab: fallback, open };
}
