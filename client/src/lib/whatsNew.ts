/** For a few days after an update Home says so (components/WhatsNewNotice.tsx). */

export const WHATS_NEW_KEY = "ps4upload.whatsNewSeen.v1";
/** How long after an update Home mentions it, unless dismissed first. */
export const WHATS_NEW_SHOW_MS = 7 * 24 * 3600 * 1000;

export interface WhatsNewSeen {
  version: string;
  since: number;
  dismissed?: boolean;
}

export function parseSeen(raw: string | null): WhatsNewSeen | null {
  try {
    const v = JSON.parse(raw ?? "null") as Partial<WhatsNewSeen> | null;
    return v && typeof v.version === "string" && typeof v.since === "number"
      ? { version: v.version, since: v.since, dismissed: v.dismissed === true }
      : null;
  } catch {
    return null;
  }
}

/** Whether Home should say the app was updated, and what to remember now. A first run is not an
 *  update: it remembers the version and says nothing. */
export function whatsNewState(
  seen: WhatsNewSeen | null,
  version: string,
  now: number,
): { show: boolean; next: WhatsNewSeen } {
  if (!seen) return { show: false, next: { version, since: now, dismissed: true } };
  if (seen.version !== version) return { show: true, next: { version, since: now } };
  return { show: !seen.dismissed && now - seen.since < WHATS_NEW_SHOW_MS, next: seen };
}
