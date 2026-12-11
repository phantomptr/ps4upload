/** Packages already on the PS4 (Upload & Install › Already on the PS4): the pure parts. */
import type { ConsolePackage } from "../api/engine";
import { installOffer } from "./library";
import { safeGetItem, safeSetItem } from "./safeStorage";

const AUTO_REMOVE_KEY = "ps4upload.install.autoRemove.v1";

/** "Auto-delete each package from the PS4 after it installs": off until turned on. */
export const readAutoRemove = (): boolean => safeGetItem(AUTO_REMOVE_KEY) === "1";
export const writeAutoRemove = (on: boolean): void => {
  safeSetItem(AUTO_REMOVE_KEY, on ? "1" : "0");
};

/** A copy on the PS4's own storage. What is on a drive plugged into it is the person's own file:
 *  "Clear all" and the auto-delete never take it. */
export const isCopy = (path: string): boolean => path.startsWith("/data/");

/** What "Install all" adds: everything the PS4 doesn't have yet and can take, games first, then
 *  updates (oldest first), then add-ons. An update or add-on counts when its game is there or
 *  comes with it. */
export function installAllPaths(packages: readonly ConsolePackage[], listed: ReadonlySet<string>): string[] {
  const coming = new Set(packages.filter((p) => p.kind === "game" && p.onPs4 === "not_installed").map((p) => p.titleId));
  const order = { game: 0, update: 1, addon: 2, other: 3 } as const;
  // One package that is on two drives is installed once.
  const taken = new Set<string>();
  return packages
    .filter((p) => {
      if (p.unread || listed.has(p.path) || p.kind === "other") return false;
      if (p.onPs4 === "installed" || p.onPs4 === "older_or_same") return false;
      return installOffer(p) === "yes" || coming.has(p.titleId);
    })
    .sort(
      (a, b) =>
        order[a.kind] - order[b.kind] ||
        a.version.localeCompare(b.version, undefined, { numeric: true }) ||
        a.path.localeCompare(b.path),
    )
    .filter((p) => {
      const same = `${p.contentId}|${p.kind}|${p.version}`;
      if (p.contentId && taken.has(same)) return false;
      taken.add(same);
      return true;
    })
    .map((p) => p.path);
}
