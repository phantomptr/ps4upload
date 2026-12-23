/** Packages picked on the PS4 in install order (lib/installOrder.ts): each one's header says what it
 *  is. One that could not be read goes last. */
import { consolePackageNames, EngineError, type LibraryKind } from "../api/engine";
import { installOrder, type OrderFacts } from "./installOrder";
import { mayBeLaterPart } from "./pkgParts";
import { join } from "./ps4Path";

const KINDS: readonly string[] = ["game", "update", "addon", "other"];

export async function consoleInstallOrder(addr: string, paths: string[]): Promise<string[]> {
  if (paths.length < 2) return paths;
  const facts = new Map<string, OrderFacts>();
  for (const p of paths) {
    try {
      const i = await consolePackageNames(addr, p, [], { quiet: true });
      facts.set(p, { kind: KINDS.includes(i.kind) ? (i.kind as LibraryKind) : "other", titleId: i.titleId, version: i.version });
    } catch {
      // Last in line; its install says what is wrong with it.
    }
  }
  // None could be read (the PS4 went away): the order they were picked in.
  return facts.size === 0 ? paths : installOrder(paths, (p) => facts.get(p));
}

/** The names picked in the folder `dir` without the later parts of a package in parts: those install
 *  with their first part. A file that only looks like one (it has a package header of its own) stays,
 *  and so does one the PS4 could not say anything about. */
export async function withoutLaterParts(
  addr: string,
  dir: string,
  names: string[],
  siblings: readonly { name: string }[],
): Promise<string[]> {
  const out: string[] = [];
  for (const name of names) {
    if (mayBeLaterPart(name, siblings)) {
      try {
        await consolePackageNames(addr, join(dir, name), [], { quiet: true });
      } catch (e) {
        if (e instanceof EngineError && (e.reason === "not_a_package" || e.reason === "later_part")) continue;
      }
    }
    out.push(name);
  }
  return out;
}
