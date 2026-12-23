/** A package in parts on the PS4: which files are later parts, by their names. The helper has the last
 *  word on what belongs to a set (payload/src/pkg_parts.h). Pure. */

import { isPackagePath } from "./install";

const NAMED = /^(.*)_(\d{1,9})(\.pkg)$/i;
/** `Game.pkg.001`, `Game.pkg.1`: the package's name and its number. */
const DOTTED = /^(.+\.pkg)\.(\d{1,9})$/i;

/** `path` alone says it is the first part of a counted set (`Game.pkg.001`, `Game.pkg.000`). */
export function isCountedFirst(path: string): boolean {
  return /[^/\\]\.pkg\.0{1,8}[01]$/i.test(path.trim());
}

/** A file that installs: a package, or the first part of a counted set. Not for a network source,
 *  where parts are not put together. */
export function isInstallPath(path: string): boolean {
  return isPackagePath(path) || isCountedFirst(path);
}

/** `path` is a later part of a package whose first part is among `paths` too ("Game.pkg.002" with
 *  "Game.pkg.001", "Game.pkg.0" with "Game.pkg"). Never one that ends in .pkg: that can be a package
 *  of its own. */
export function comesWithFirstPart(path: string, paths: readonly string[]): boolean {
  const m = DOTTED.exec(path);
  if (!m || (isCountedFirst(path) && Number(m[2]) === 0)) return false;
  const width = m[2].length;
  const firsts = width > 1 ? ["0", "1"].map((n) => `${m[1]}.${n.padStart(width, "0")}`) : [];
  if (!m[2].startsWith("0") || width === 1) firsts.push(m[1]);
  return paths.some((p) => p !== path && firsts.includes(p));
}

/** `name` can be a later part ("Game_1.pkg") of a package whose first part lies beside it
 *  ("Game_0.pkg"; "Game.pkg.000" for "Game.pkg.001"). It can also be a package of its own: its header tells. */
export function mayBeLaterPart(name: string, siblings: readonly { name: string }[]): boolean {
  if (isCountedFirst(name) && name.endsWith("1")) {
    const zero = `${name.slice(0, -1)}0`;
    return siblings.some((s) => s.name === zero);
  }
  const m = NAMED.exec(name);
  if (!m || Number(m[2]) === 0) return false;
  return siblings.some((s) => {
    const first = NAMED.exec(s.name);
    return !!first && first[1] === m[1] && /^0{1,3}$/.test(first[2]);
  });
}
