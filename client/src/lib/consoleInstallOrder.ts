/** Packages picked on the PS4 in install order (lib/installOrder.ts): each one's header says what it
 *  is. One that could not be read goes last. */
import { consolePackageNames, type LibraryKind } from "../api/engine";
import { installOrder, type OrderFacts } from "./installOrder";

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
