/**
 * The saved PS4s are the same in every app and browser that uses one engine: the engine keeps the
 * list (`/api/consoles/shared`) and this keeps the app's own copy (state/consoles.ts) like it.
 * Which PS4 is selected stays each one's own.
 *
 * The last list both had is remembered, so that what changed on either side since (a PS4 added,
 * removed, renamed) is told apart and both keep their changes.
 */
import { EngineError, request } from "../api/engine";
import { isDesktopApp } from "../lib/desktop";
import { safeGetItem, safeSetItem, storageClosed } from "../lib/safeStorage";
import { useConsolesStore, type SavedConsole } from "./consoles";
import { getEngineUrl } from "./engine";

const KEY = "ps4upload.consoles.shared.v1";
const LOOK_MS = 20_000;

export interface SharedList {
  rev: number;
  consoles: SavedConsole[];
}

/** The engine's side (tests bring their own). */
export interface ShareApi {
  get: () => Promise<SharedList>;
  /** The new revision, or null when someone else saved since. */
  put: (baseRev: number, consoles: SavedConsole[]) => Promise<number | null>;
}

const same = (a: SavedConsole[], b: SavedConsole[]) =>
  a.length === b.length && a.every((c, i) => c.addr === b[i].addr && (c.name ?? "") === (b[i].name ?? ""));

/** Their list with my changes since `base`: what I added, removed, renamed and reordered. */
export function mergeConsoles(base: SavedConsole[], mine: SavedConsole[], theirs: SavedConsole[]): SavedConsole[] {
  const inBase = new Map(base.map((c) => [c.addr, c]));
  const inMine = new Map(mine.map((c) => [c.addr, c]));
  const inTheirs = new Set(theirs.map((c) => c.addr));
  const out = theirs
    .filter((c) => !(inBase.has(c.addr) && !inMine.has(c.addr)))
    .map((c) => {
      const m = inMine.get(c.addr);
      const b = inBase.get(c.addr);
      return m && (b ? m.name !== b.name : !!m.name) ? m : c;
    });
  out.push(...mine.filter((c) => !inBase.has(c.addr) && !inTheirs.has(c.addr)));
  // Moved here: my order, for the ones on both sides.
  const order = (list: SavedConsole[], other: Map<string, SavedConsole>) =>
    list.map((c) => c.addr).filter((a) => other.has(a));
  if (order(mine, inBase).join(" ") === order(base, inMine).join(" ")) return out;
  const at = new Map(mine.map((c, i) => [c.addr, i]));
  const moved = out.filter((c) => at.has(c.addr)).sort((a, b) => at.get(a.addr)! - at.get(b.addr)!);
  return out.map((c) => (at.has(c.addr) ? moved.shift()! : c));
}

/** The engine's answer, checked: a misread one must never empty someone's list. */
export function asList(v: unknown): SharedList {
  const o = v as Partial<SharedList> | null;
  const ok =
    !!o &&
    Number.isInteger(o.rev) &&
    Array.isArray(o.consoles) &&
    o.consoles.every((c) => !!c && typeof c.addr === "string" && c.addr !== "");
  if (!ok) throw new Error("this engine keeps no list of PS4s");
  return { rev: o.rev!, consoles: o.consoles! };
}

function lastShared(): SharedList | null {
  try {
    const kept = JSON.parse(safeGetItem(KEY) ?? "null") as { engine?: unknown } | null;
    // Another engine's list says nothing about this one's. (An older app noted none.)
    if (typeof kept?.engine === "string" && kept.engine !== getEngineUrl()) return null;
    return asList(kept);
  } catch {
    return null;
  }
}

const engineApi: ShareApi = {
  get: async () => asList(await request("/api/consoles/shared", { quiet: true })),
  put: async (base_rev, consoles) => {
    try {
      const r = await request<{ rev?: unknown }>("/api/consoles/shared", {
        method: "PUT",
        json: { base_rev, consoles },
        quiet: true,
      });
      return typeof r.rev === "number" ? r.rev : null;
    } catch (e) {
      if (e instanceof EngineError && e.status === 409) return null;
      throw e;
    }
  },
};

/** Makes the two lists the same, once. */
export async function shareOnce(api: ShareApi = engineApi): Promise<void> {
  for (let tries = 0; tries < 3; tries++) {
    const theirs = await api.get();
    const last = lastShared();
    // An engine that lost its list (or is another one) says nothing about what was removed.
    const known = !!last && theirs.rev > 0 && theirs.rev >= last.rev;
    const mine = useConsolesStore.getState().consoles;
    const merged = mergeConsoles(known ? last.consoles : [], mine, theirs.consoles);
    if (!same(merged, mine)) useConsolesStore.getState().replaceAll(merged);
    let rev: number | null = theirs.rev;
    if (!same(merged, theirs.consoles)) rev = await api.put(theirs.rev, merged);
    if (rev === null) continue;
    safeSetItem(KEY, JSON.stringify({ rev, consoles: merged, engine: getEngineUrl() }));
    return;
  }
}

/** Keeps them the same while the app runs. Resolves once the first look is over. */
export function startConsolesShare(api: ShareApi = engineApi): Promise<void> {
  let running = false;
  let again = false;
  const go = async () => {
    if (storageClosed()) return;
    if (running) {
      again = true;
      return;
    }
    running = true;
    try {
      await shareOnce(api);
    } catch {
      // The engine does not answer (or is too old for this): the app has its own list.
    }
    running = false;
    if (again) {
      again = false;
      void go();
    }
  };
  useConsolesStore.subscribe((now, was) => {
    if (now.consoles !== was.consoles) void go();
  });
  setInterval(() => {
    if (document.visibilityState === "visible") void go();
  }, LOOK_MS);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") void go();
  });
  return go();
}

/** Before the app shows: a browser with no PS4s takes the engine's list first (waiting a moment at
 *  most), so it does not open on the steps that set up a first one. An app's own engine may still
 *  be starting: it shows at once. */
export async function openConsolesShare(api?: ShareApi): Promise<void> {
  const first = startConsolesShare(api);
  if (isDesktopApp() || useConsolesStore.getState().consoles.length > 0) return;
  await Promise.race([first, new Promise((r) => setTimeout(r, 1500))]);
}
