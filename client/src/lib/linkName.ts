/**
 * The name a link's file is saved under on the PS4 (the engine's link::save_name): the last part
 * of the link's path, without the query, with %XX decoded. Pure; lib/linkName.test.ts covers it.
 */

/** An http(s) link. */
export function isWebLink(s: string): boolean {
  const l = s.trim().toLowerCase();
  return (l.startsWith("http://") || l.startsWith("https://")) && l.length > "https://x".length;
}

/** The file name, or null when the link names no file (it ends at its host or with a "/"). */
export function linkSaveName(url: string): string | null {
  const path = url.trim().split(/[?#]/)[0];
  const rest = path.split("://")[1];
  if (!rest || path.endsWith("/") || !rest.replace(/\/+$/, "").includes("/")) return null;
  const last = rest.slice(rest.lastIndexOf("/") + 1);
  let name: string;
  try {
    name = decodeURIComponent(last);
  } catch {
    name = last;
  }
  name = name.trim();
  if (!name || name === "." || name === ".." || /[/\\\0]/.test(name) || new TextEncoder().encode(name).length > 255) return null;
  return name;
}
