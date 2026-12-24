/** Paths on the PS4: always "/"-separated and absolute. */

/** `/a//b/` → `/a/b`; empty → `/`. */
export function normalize(path: string): string {
  const parts = path.split("/").filter((p) => p && p !== ".");
  const out: string[] = [];
  for (const p of parts) {
    if (p === "..") out.pop();
    else out.push(p);
  }
  return `/${out.join("/")}`;
}

export function join(dir: string, name: string): string {
  return normalize(`${dir}/${name}`);
}

/** The folder holding `path` (`/` for `/` itself). */
export function parent(path: string): string {
  return normalize(`${normalize(path)}/..`);
}

export function baseName(path: string): string {
  const n = normalize(path);
  return n === "/" ? "/" : n.slice(n.lastIndexOf("/") + 1);
}

/** Whether something put into `dest` can show in the list of `folder`: there, above it (a folder sent
 *  that `folder` is in) or below it. A place nobody named counts as anywhere. */
export function touchesFolder(dest: string | undefined, folder: string): boolean {
  if (!dest) return true;
  const inside = (a: string, b: string) => a === b || b === "/" || a.startsWith(`${b}/`);
  const d = normalize(dest);
  const f = normalize(folder);
  return inside(d, f) || inside(f, d);
}

/** The breadcrumb trail: `/data/pkg` → [{name:"/",path:"/"},{name:"data",path:"/data"},…]. */
export function crumbs(path: string): { name: string; path: string }[] {
  const n = normalize(path);
  const out = [{ name: "/", path: "/" }];
  let acc = "";
  for (const part of n.split("/").filter(Boolean)) {
    acc += `/${part}`;
    out.push({ name: part, path: acc });
  }
  return out;
}

/** Outside the folders the helper reads for anyone (its path_policy.c WRITE_ROOTS: the data folder,
 *  USB and extended storage): the PS4's own files, games and saves, read only when that is allowed. */
export function needsSystemRead(path: string): boolean {
  return !/^\/(?:data|user\/data|mnt\/usb[0-7]|mnt\/ext[01])(?:\/|$)/.test(normalize(path));
}

/** What was typed as a folder on the PS4 (a missing first slash is added), or null for what is none:
 *  nothing, `C:\\games`, `smb://nas`. */
export function typedPath(raw: string): string | null {
  const t = raw.trim();
  if (!t || t.includes("\\") || /^[a-z][a-z0-9+.-]*:/i.test(t)) return null;
  return normalize(t);
}

/** A new name for a file or folder: not empty, no "/", not "." or "..". */
export function validName(name: string): boolean {
  const t = name.trim();
  return t.length > 0 && t.length <= 255 && !t.includes("/") && t !== "." && t !== ".." && !t.includes("\0");
}

/** The last part of a path on this computer (either separator). */
export function localBaseName(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  return trimmed.slice(Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\")) + 1) || trimmed;
}

/** Folders first, then by name (case-insensitive, numbers in order). */
export function sortEntries<T extends { name: string; kind: string }>(entries: T[]): T[] {
  return [...entries].sort((a, b) => {
    const ad = a.kind === "dir" ? 0 : 1;
    const bd = b.kind === "dir" ? 0 : 1;
    if (ad !== bd) return ad - bd;
    return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" });
  });
}
