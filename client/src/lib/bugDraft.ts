/**
 * Bug Report's pure parts: the saved draft (what the person wrote, kept until the report is made
 * or thrown away) and which pictures can go in (lib/bugDraft.test.ts).
 */

export const BUG_DRAFT_KEY = "ps4upload.bugReportDraft.v1";

/** The most pictures a report takes, and the largest (the engine keeps the same limits). */
export const MAX_SHOTS = 5;
export const MAX_SHOT_BYTES = 3 * 1024 * 1024;

/** A stored draft as read back: its text, "" for anything else. */
export function parseDraft(raw: string | null): string {
  if (!raw) return "";
  try {
    const v: unknown = JSON.parse(raw);
    if (v && typeof v === "object" && typeof (v as { what?: unknown }).what === "string") {
      return (v as { what: string }).what.slice(0, 5000);
    }
  } catch {
    // Not JSON: no draft.
  }
  return "";
}

export function draftJson(what: string): string {
  return JSON.stringify({ what });
}

export interface ShotFile {
  name: string;
  type: string;
  size: number;
}

/** Why a picked file is left out, or null when it can go in next to the `have` already added. */
export function shotProblem(f: ShotFile, have: number): "not_image" | "too_big" | "too_many" | null {
  if (!/^image\/(png|jpeg|webp|gif)$/.test(f.type)) return "not_image";
  if (f.size > MAX_SHOT_BYTES) return "too_big";
  if (have >= MAX_SHOTS) return "too_many";
  return null;
}

/** What a report holds, as the chips above Create report name them (i18n keys). */
export function includedParts(hasConsole: boolean, shots: number): string[] {
  return [
    "bug_part_app_log",
    "bug_part_engine_log",
    "bug_part_crashes",
    ...(hasConsole ? ["bug_part_ps4_logs", "bug_part_ps4_status"] : []),
    "bug_part_sources",
    ...(shots > 0 ? ["bug_part_shots"] : []),
  ];
}
