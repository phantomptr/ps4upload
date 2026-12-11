/** What "Send to PS4" puts on a PS4's install list for the picked games. Pure. */
import type { CollectionLibrary, CollectionTitle } from "../api/collection";
import { isBusy, type InstallItem } from "./install";

export interface SendPlan {
  paths: string[];
  /** Games it already has, up to date. */
  upToDate: number;
  /** Games with nothing here that can be installed. */
  nothing: number;
}

/** `lib`: the Collection compared with that PS4; `items`: the install list now. */
export function sendPlan(lib: Pick<CollectionLibrary, "titles">, picked: readonly Pick<CollectionTitle, "titleId" | "copies">[], items: readonly InstallItem[], addr: string): SendPlan {
  const listed = new Set(items.filter((i) => i.addr === addr && (i.state === "waiting" || isBusy(i))).map((i) => i.path));
  const byId = new Map(lib.titles.filter((t) => t.titleId).map((t) => [t.titleId, t]));
  const out: SendPlan = { paths: [], upToDate: 0, nothing: 0 };
  for (const g of picked) {
    const t = g.titleId ? byId.get(g.titleId) : undefined;
    // A package that names no title: itself.
    const next = t ? t.installNext : g.titleId ? [] : g.copies.filter((c) => !c.folder).map((c) => c.path);
    const fresh = next.filter((p) => !listed.has(p) && !out.paths.includes(p));
    if (fresh.length > 0) out.paths.push(...fresh);
    else if (t?.installed || next.length > 0) out.upToDate += 1;
    else out.nothing += 1;
  }
  return out;
}
