/** Renaming one copy: the engine's checks on a new name, made here too so the dialog says what is
 *  wrong while it is typed, and its refusals in plain words. */
import { EngineError } from "../../api/engine";
import { errorText } from "../../lib/errorText";
import type { Translator } from "../../state/lang";

/** Characters some file systems refuse. */
const RESERVED = /[<>:"/\\|?*]/;

const hasControl = (s: string) => [...s].some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127);

/** Names Windows keeps for devices, with or without an extension. */
const DEVICE = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/** Longest file name, in UTF-8 bytes (the engine's MAX_BYTES). */
const MAX_BYTES = 255;

export type NameProblem = "empty" | "hidden" | "long" | "reserved" | "chars" | "bytes" | null;

/** What is wrong with `typed` as a new name (trimmed), as the engine sees it; null: nothing.
 *  `files`: the file names it makes, checked against the byte limit. */
export function nameProblem(typed: string, maxChars: number, files: string[] = []): NameProblem {
  const stem = typed.trim();
  if (!stem) return "empty";
  if (stem.startsWith(".")) return "hidden";
  if ([...stem].length > maxChars) return "long";
  if (DEVICE.test(stem.split(".")[0].trimEnd())) return "reserved";
  // Whitespace other than a space, two in a row, or a space or dot at the end.
  if (RESERVED.test(stem) || hasControl(stem) || /[^\S ]|\s{2}|[\s.]$/.test(stem)) return "chars";
  const bytes = new TextEncoder();
  if (files.some((f) => bytes.encode(f).length > MAX_BYTES)) return "bytes";
  return null;
}

export function nameProblemText(tr: Translator, p: NameProblem, maxChars: number): string | null {
  switch (p) {
    case "empty":
      return tr("collection.rename_empty");
    case "hidden":
      return tr("collection.rename_hidden");
    case "long":
      return tr("collection.rename_long", { n: maxChars });
    case "reserved":
      return tr("collection.rename_reserved");
    case "bytes":
      return tr("collection.rename_bytes");
    case "chars":
      return tr("collection.rename_chars");
    default:
      return null;
  }
}

/** The copy's file name with `stem` as its new name. */
export function renamedFile(stem: string, extension: string): string {
  return `${stem.trim()}${extension}`;
}

/** A failed rename in plain words. */
export function renameErrorText(tr: Translator, e: unknown, o: { name: string; server?: string | null }): string {
  const code = e instanceof EngineError && e.kind === "http" ? e.reason : undefined;
  const server = o.server;
  switch (code) {
    case "exists":
      return tr("collection.rename_exists");
    case "changed":
      return tr("collection.rename_changed", { name: o.name });
    case "in_use":
      return tr("collection.remove_in_use", { name: o.name });
    case "holds_others":
      return tr("collection.rename_holds_others", { name: o.name });
    case "not_allowed":
      return tr("collection.rename_not_allowed");
    case "read_only":
      return server ? tr("collection.rename_read_only_server", { server }) : tr("collection.rename_read_only");
    case "offline":
      return server ? tr("collection.remove_offline", { server }) : tr("collection.rename_offline");
    case "busy":
      return tr("collection.rename_busy");
    case "bad_name":
      return e instanceof Error ? e.message : String(e);
    default:
      return errorText(tr, e);
  }
}
