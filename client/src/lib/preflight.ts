/**
 * Checks before an install, in words: what each package's warnings say, and which packages can
 * go on the list without a question. Pure; lib/preflight.test.ts covers it.
 */
import type { Preflight, PreflightItem } from "../api/engine";
import { formatBytes } from "./format";

export interface PreflightLine {
  key: string;
  params?: Record<string, string>;
  /** `warn`: something stands in the way; `unknown`: it couldn't be checked. */
  tone: "warn" | "unknown";
}

function text(v: unknown): string {
  return typeof v === "string" ? v : typeof v === "number" ? String(v) : "";
}

function bytes(v: unknown): string {
  return typeof v === "number" && Number.isFinite(v) ? formatBytes(v) : "";
}

/** What stands in the way of one package, in the order the checks came; nothing for a package
 *  that passed every check. */
export function preflightLines(item: PreflightItem): PreflightLine[] {
  const out: PreflightLine[] = [];
  const kind = item.pkg?.kind ?? "other";
  let gamesUnknown = false;
  for (const c of item.checks) {
    if (c.state === "ok") continue;
    const f = c.facts;
    switch (c.check) {
      case "package":
        out.push(
          item.reason === "later_part"
            ? { key: "pkg_later_part_alone", tone: "warn" }
            : item.pkg
            ? { key: "preflight_not_installable", tone: "warn" }
            : { key: "preflight_unreadable", tone: "warn", params: { why: item.why } },
        );
        break;
      case "space":
        out.push(
          c.state === "warn"
            ? {
                key: "preflight_space",
                tone: "warn",
                params: { need: bytes(f.need_total), free: bytes(f.free) },
              }
            : { key: "preflight_space_unknown", tone: "unknown" },
        );
        break;
      case "firmware":
        out.push(
          c.state === "warn"
            ? {
                key: "preflight_firmware",
                tone: "warn",
                params: { required: text(f.required), firmware: text(f.firmware) },
              }
            : { key: "preflight_firmware_unknown", tone: "unknown", params: { required: text(f.required) } },
        );
        break;
      case "installed":
        if (c.state === "unknown") gamesUnknown = true;
        else if (kind === "update")
          out.push({ key: "preflight_update_installed", tone: "warn", params: { version: text(f.installed_version) } });
        else if (kind === "addon") out.push({ key: "preflight_addon_installed", tone: "warn" });
        else out.push({ key: "preflight_game_installed", tone: "warn" });
        break;
      case "base_game":
        if (c.state === "unknown") gamesUnknown = true;
        else
          out.push({
            key: kind === "addon" ? "preflight_needs_game_addon" : "preflight_needs_game_update",
            tone: "warn",
          });
        break;
    }
  }
  if (gamesUnknown) out.push({ key: "preflight_games_unknown", tone: "unknown" });
  return out;
}

/** The packages that passed every check, and the ones with something to say, in order. */
export function splitPreflight(p: Preflight): { clear: string[]; flagged: PreflightItem[] } {
  const clear: string[] = [];
  const flagged: PreflightItem[] = [];
  for (const i of p.items) {
    if (i.ok) clear.push(i.path);
    else flagged.push(i);
  }
  return { clear, flagged };
}
