import { formatAgo } from "../../lib/formatDate";
import type { Translator } from "../../state/lang";

/** "5 minutes ago", for how long ago (ms) something was; "now" for less than a minute. */
export function agoText(_tr: Translator, ms: number): string {
  const now = Date.now();
  return formatAgo(Math.max(1, now - Math.max(0, ms)), undefined, now);
}
