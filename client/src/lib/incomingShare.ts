// "Send to PS4Upload" on Android: what another app shared (a link, a file), or a .pkg opened with
// PS4Upload. The app's ShareIntake.kt (scripts/release/android-postinit-patch.sh, step 13) queues
// it and the page drains the queue through window.PS4UploadShare.take(), on load and on each
// 'ps4upload-share' window event. Nothing starts by itself: a package lands on Install's checks,
// an archive on Files' question (layout/OpenedWithApp.ts).
import { isArchivePath } from "./archive";
import { isPackagePath } from "./install";
import { localBaseName } from "./ps4Path";

export const SHARE_EVENT = "ps4upload-share";

export type Shared =
  /** Words, with the link in them when there is one. */
  | { kind: "text"; link: string | null }
  /** A file this phone's engine can read where it is. */
  | { kind: "path"; path: string; name: string }
  /** A file only readable as a stream: copied into the app as a picked one is. */
  | { kind: "uri"; uri: string; name: string };

/** Where a file goes, by its name. */
export type SharedFile = "package" | "archive" | "unsupported";

export function sharedFile(name: string): SharedFile {
  if (isPackagePath(name)) return "package";
  return isArchivePath(name) ? "archive" : "unsupported";
}

/** The first http(s) address in shared text ("Look at this: https://… (mirror)"), without
 *  the punctuation a sentence puts after it. */
export function extractLink(text: string): string | null {
  const m = /https?:\/\/[^\s<>"'`]+/i.exec(text);
  if (!m) return null;
  let url = m[0];
  // A closing bracket belongs to the address only when it opens one too.
  for (;;) {
    const last = url.slice(-1);
    if (/[.,;:!?'"]/.test(last)) url = url.slice(0, -1);
    else if (last === ")" && !url.includes("(")) url = url.slice(0, -1);
    else if (last === "]" && !url.includes("[")) url = url.slice(0, -1);
    else break;
  }
  try {
    const u = new URL(url);
    return u.protocol === "http:" || u.protocol === "https:" ? url : null;
  } catch {
    return null;
  }
}

const str = (v: unknown): string => (typeof v === "string" ? v : "");

function parse(raw: unknown): Shared | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  const value = str(r.value);
  if (!value) return null;
  switch (r.kind) {
    case "text":
      return { kind: "text", link: extractLink(value) };
    case "path":
      return value.startsWith("/") ? { kind: "path", path: value, name: localBaseName(value) } : null;
    case "uri":
      return value.startsWith("content://") ? { kind: "uri", uri: value, name: str(r.name) } : null;
    default:
      return null;
  }
}

/** The app's queue as it comes from take(): a JSON array. */
export function parseShared(json: string): Shared[] {
  try {
    const list: unknown = JSON.parse(json);
    return Array.isArray(list) ? list.map(parse).filter((s): s is Shared => s !== null) : [];
  } catch {
    return [];
  }
}

/** What was shared since the last look; nothing anywhere but the Android app. */
export function takeShared(): Shared[] {
  if (typeof window === "undefined") return [];
  const b = (window as unknown as { PS4UploadShare?: { take(): string } }).PS4UploadShare;
  if (!b) return [];
  try {
    return parseShared(b.take());
  } catch {
    return [];
  }
}
