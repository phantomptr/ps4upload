/**
 * Settings and the list of saved PS4s, the same on a person's devices: the phone and the computer
 * each have their own engine, and meet at the PS4's helper.
 *
 * Only through a PS4 that is marked as used by nobody else (state/ownConsoles; off as the app
 * comes): whoever uses a PS4 can read what is kept on it and change it. Any other PS4 is neither
 * read nor written, and what this device put there before is taken out (takeBack): all of it where
 * sharing was on, also when the PS4 leaves the list.
 *
 * Each such PS4 keeps one document, "state": a last-writer-wins map stamped with hybrid logical clocks
 * (lib/meshCrdt.ts). Keys:
 *   p:<setting>           a shared setting's value (null: as the app comes);
 *   c:<address>           whether that PS4 is in the list (1, or null once removed);
 *   c:<address>:name      its name.
 * A removal is a stamped register, so a PS4 removed on one device stays removed whichever PS4
 * another device syncs through next.
 *
 * Every device keeps its own copy of the map. A change made here is stamped when it happens (or
 * found and stamped before the next sync); a sync merges this copy with the PS4's, applies what
 * changed to this device, and writes the merge back when the PS4's copy lacked something. Merging
 * is order-independent, so the copies on every device and PS4 converge.
 *
 * Nothing that wakes a PS4 or signs in to it is here: the engine keeps that. A PS4 with an older
 * helper has no documents: nothing is shared through it.
 */
import { meshDocGet, meshDocPut } from "../api/mesh";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useConsoleStatusStore } from "../state/consoleStatus";
import { isOwnConsole, useOwnConsoles } from "../state/ownConsoles";
import { hostIdOf } from "./movedConsole";
import { asMap, Clock, maxHlc, merge, pruneTombstones, sameMap, type LwwMap } from "./meshCrdt";
import { onStorageWrite, safeGetItem, safeSetItem, storageClosed } from "./safeStorage";
import { backupBeforeChange, removeConsoleBackup } from "./settingsBackup";
import { pushNotice } from "../state/toasts";
import { trStatic } from "./trStatic";
import { isSharedKey, MESH_SHARED, readShared, tellChanged, writeShared, type SharedSetting } from "./sharedPrefs";

const STATE_KEY = "ps4upload.mesh_state.v1";
const DOC = "state";

interface Persisted {
  device: string;
  clock: { t: number; c: number };
  m: LwwMap;
}

function randomId(): string {
  // randomUUID is missing on a page opened over plain http.
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return "d_" + Math.random().toString(36).slice(2) + Date.now().toString(36);
}

export function loadState(): Persisted {
  try {
    const p = JSON.parse(safeGetItem(STATE_KEY) ?? "null") as Partial<Persisted> | null;
    if (p && typeof p.device === "string" && p.device && p.clock && typeof p.clock.t === "number") {
      return { device: p.device, clock: { t: p.clock.t, c: p.clock.c ?? 0 }, m: asMap(p.m) };
    }
  } catch {
    // A bad copy starts over: the PS4s' copies bring everything back.
  }
  return { device: randomId(), clock: { t: 0, c: 0 }, m: {} };
}

function saveState(s: Persisted) {
  safeSetItem(STATE_KEY, JSON.stringify(s));
}

/** This app's sync id, kept from the first time it is asked for (also names its settings backup
 *  on the PS4s, lib/settingsBackup). */
export function syncId(): string {
  const st = loadState();
  if (!safeGetItem(STATE_KEY)) saveState(st);
  return st.device;
}

// ---- this device's values, as map keys ----

const P = "p:";
const C = "c:";

export const settingKey = (id: string) => P + id;
export const consoleKey = (addr: string) => C + addr;
export const nameKey = (addr: string) => `${C}${addr}:name`;
const isConsoleKey = (k: string) => k.startsWith(C) && !k.endsWith(":name");

/** What this device has now. */
export function localView(consoles: readonly SavedConsole[], read: (id: string) => string | null): Map<string, unknown> {
  const out = new Map<string, unknown>();
  for (const s of MESH_SHARED) out.set(settingKey(s.id), read(s.id));
  for (const c of consoles) {
    out.set(consoleKey(c.addr), 1);
    out.set(nameKey(c.addr), c.name ?? null);
  }
  return out;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/**
 * Stamps what changed here since the map last saw it; a PS4 that left this device's list
 * gets a removal. `baseline` is the look taken when sharing starts: a value the map has never had
 * then is the set-up from before sharing and gets the lowest stamp (it loses to any change made
 * anywhere since, and to what the PS4s already hold, see adoptBaseline). Any other new value
 * is a change made now.
 */
export function stampLocal(m: LwwMap, view: Map<string, unknown>, clock: Clock, baseline = false): LwwMap {
  const out: LwwMap = { ...m };
  // PS4s added on this device since the last look: adding one is a change (it must beat an
  // old removal), but its fields are only this device's defaults; the name
  // and settings the other devices already gave that PS4 must win over them.
  const added = new Set<string>();
  for (const k of view.keys()) if (isConsoleKey(k) && !(m[k] && m[k].v !== null)) added.add(k);
  const ofAdded = (k: string) => {
    return k.startsWith(C) && k.endsWith(":name") && added.has(k.slice(0, -":name".length));
  };
  for (const [k, v] of view) {
    const cur = out[k];
    if (!cur) {
      if (v === null) continue; // nothing here and nothing known: nothing to say
      out[k] = { v, h: baseline || ofAdded(k) ? { t: 0, c: 0, d: clock.device } : clock.now() };
    } else if (!same(cur.v, v)) {
      out[k] = { v, h: clock.now() };
    }
  }
  // PS4s this map lists that are no longer here: removed on this device.
  for (const [k, r] of Object.entries(m)) {
    if (isConsoleKey(k) && r.v !== null && !view.has(k)) out[k] = { v: null, h: clock.now() };
  }
  return out;
}

/** The list of PS4s this map describes, starting from this device's (its order kept): those removed
 *  elsewhere go, names given elsewhere are taken, those added elsewhere come last. */
export function consolesFrom(m: LwwMap, local: readonly SavedConsole[]): SavedConsole[] {
  const named = (addr: string, or?: string): SavedConsole => {
    const r = m[nameKey(addr)];
    const name = r ? (typeof r.v === "string" ? r.v : undefined) : or;
    return name ? { addr, name } : { addr };
  };
  const next: SavedConsole[] = [];
  const seen = new Set<string>();
  for (const c of local) {
    const r = m[consoleKey(c.addr)];
    if (seen.has(c.addr) || (r && r.v === null)) continue;
    seen.add(c.addr);
    next.push(named(c.addr, c.name));
  }
  for (const [k, r] of Object.entries(m)) {
    const addr = k.slice(C.length);
    if (!isConsoleKey(k) || r.v === null || !addr || seen.has(addr)) continue;
    seen.add(addr);
    next.push(named(addr));
  }
  return next;
}

/** What this device must change to match the map: settings to write, and the new list of PS4s
 *  (null when it is the same). */
export function plan(
  m: LwwMap,
  view: Map<string, unknown>,
  consoles: readonly SavedConsole[],
): { settings: [SharedSetting, string | null][]; consoles: SavedConsole[] | null } {
  const settings: [SharedSetting, string | null][] = [];
  for (const s of MESH_SHARED) {
    const r = m[settingKey(s.id)];
    if (r && !same(r.v, view.get(settingKey(s.id)))) settings.push([s, typeof r.v === "string" ? r.v : null]);
  }
  const next = consolesFrom(m, consoles);
  const flat = (l: readonly SavedConsole[]) => l.map((c) => [c.addr, c.name ?? ""]);
  return { settings, consoles: same(flat(next), flat(consoles)) ? null : next };
}

/**
 * A device's set-up from before sharing (stamp time 0) does not compete with what the PS4s already
 * hold: it takes theirs. Which of two untouched set-ups "wins" would otherwise come down to
 * comparing random device ids. The first device to share a value sets it; real changes still win
 * by time.
 */
export function adoptBaseline(local: LwwMap, remote: LwwMap): LwwMap {
  const out: LwwMap = { ...local };
  for (const [k, r] of Object.entries(local)) {
    const theirs = remote[k];
    if (r.h.t === 0 && theirs && theirs.h.d !== r.h.d) delete out[k];
  }
  return out;
}

// ---- running it ----

/** Set while this module writes settings or the list, so those writes are not stamped as changes
 *  made here. */
let applying = false;

const viewNow = () =>
  localView(useConsolesStore.getState().consoles, (id) => {
    const s = MESH_SHARED.find((x) => x.id === id);
    return s ? readShared(s) : null;
  });

/** Stamps this device's changes into its copy. Returns the copy, and whether anything changed. */
function stampNow(baseline = false): { st: Persisted; changed: boolean } {
  const st = loadState();
  const clock = new Clock(st.device, st.clock);
  const m = stampLocal(st.m, viewNow(), clock, baseline);
  const changed = !sameMap(m, st.m);
  if (changed) saveState({ device: st.device, clock: clock.last, m });
  return { st: { device: st.device, clock: clock.last, m }, changed };
}

/** One sync through the PS4 at `addr`. */
export async function syncWith(addr: string): Promise<void> {
  const got = await meshDocGet(addr, DOC, { quiet: true });
  if (!got.supported) return;
  let rev = got.rev;
  let remote = asMap(got.doc?.m);
  for (let attempt = 0; attempt < 4; attempt++) {
    // Stamped after every wait, never before: a change made while a request was out is part of
    // this round instead of being undone by it.
    const { st } = stampNow();
    const clock = new Clock(st.device, st.clock);
    clock.observe(maxHlc(remote));
    const merged = pruneTombstones(merge(adoptBaseline(st.m, remote), remote), Date.now());
    const consoles = useConsolesStore.getState().consoles;
    const todo = plan(merged, viewNow(), consoles);
    // Several settings about to change at once, or PS4s about to go: keep a copy of how they were.
    if (
      todo.settings.length >= 3 ||
      (todo.consoles && (todo.settings.length > 0 || todo.consoles.length < consoles.length))
    ) {
      void backupBeforeChange("before-sync");
    }
    applying = true;
    try {
      for (const [s, v] of todo.settings) writeShared(s, v);
      if (todo.consoles) useConsolesStore.getState().replaceAll(todo.consoles);
      tellChanged(todo.settings.map(([s]) => s));
    } finally {
      applying = false;
    }
    saveState({ device: st.device, clock: clock.last, m: merged });
    if (sameMap(merged, remote)) return;
    const put = await meshDocPut(addr, DOC, rev, { v: 2, m: merged }, { quiet: true });
    if (!put.supported || put.saved) return;
    // Another device wrote in between: merge theirs in too and try again.
    rev = put.rev;
    remote = asMap(put.doc?.m);
  }
}

/** What is left of a PS4's map without what the device `me` put there: what it stamped, and the
 *  PS4s of its list (`saved`, whichever of the person's devices named them), apart from the PS4
 *  itself. The entries just go: a removal would take them off other devices' lists. */
export function withoutMine(m: LwwMap, me: string, saved: readonly string[], addr: string): LwwMap {
  const others = saved.filter((a) => a !== addr);
  const mine = new Set(others.flatMap((a) => [consoleKey(a), nameKey(a)]));
  // Each PS4's own settings are one value for all of them, by address.
  const names = (r: LwwMap[string]) => typeof r.v === "string" && others.some((a) => (r.v as string).includes(JSON.stringify(a)));
  return Object.fromEntries(Object.entries(m).filter(([k, r]) => r.h.d !== me && !mine.has(k) && !names(r)));
}

/** Address → when this device's things were last taken off the PS4 there, or one of the two below. */
const TAKEN_KEY = "ps4upload.mesh_taken_back.v1";
/** It is shared through: all that is there is this person's, and goes when that ends. */
const SHARED = 0;
/** It left the list without answering: all goes once it is on the list again. */
const LEFT = -1;
/** Another device of this person may have put back what this one took (an app from before 14.0.8,
 *  or one that still shares through it): looked at again after this long. */
const LOOK_AGAIN_MS = 24 * 60 * 60 * 1000;

function takenBack(): Record<string, number> {
  try {
    const v: unknown = JSON.parse(safeGetItem(TAKEN_KEY) ?? "null");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, number>) : {};
  } catch {
    return {};
  }
}

function setTaken(addr: string, at: number | null) {
  const { [addr]: was, ...rest } = takenBack();
  if ((was ?? null) !== at) safeSetItem(TAKEN_KEY, JSON.stringify(at === null ? rest : { ...rest, [addr]: at }));
}

/** Address → the ID of the PS4 that was shared through there, until its things are off it. */
const SHARED_IDS_KEY = "ps4upload.mesh_shared_ids.v1";

function sharedIds(): Record<string, string> {
  try {
    const v: unknown = JSON.parse(safeGetItem(SHARED_IDS_KEY) ?? "null");
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, string>) : {};
  } catch {
    return {};
  }
}

function setSharedId(addr: string, id: string | undefined) {
  const { [addr]: was, ...rest } = sharedIds();
  if (was !== id) safeSetItem(SHARED_IDS_KEY, JSON.stringify(id ? { ...rest, [addr]: id } : rest));
}

/** `addr` is shared through now. */
function setShared(addr: string) {
  setTaken(addr, SHARED);
  const id = hostIdOf(addr);
  if (id) setSharedId(addr, id);
}

/** Whether another PS4 than the one shared through may be at `addr` now: the router gave the
 *  address away, or it was put on the list again. What is kept there can be somebody else's. */
function maybeAnother(addr: string, was: number | undefined): boolean {
  const id = sharedIds()[addr];
  if (!id) return false;
  const now = hostIdOf(addr);
  return now ? now !== id : was === LEFT;
}

/** Takes what this device kept on the PS4 at `addr` out again, at most once a day; everything
 *  there when it was shared through. An older helper keeps nothing. False when others kept
 *  writing: the next look tries again. */
export async function takeBack(addr: string): Promise<boolean> {
  const was = takenBack()[addr];
  const now = Date.now();
  if (was > 0 && was <= now && now - was < LOOK_AGAIN_MS) return true;
  // Not when the switch is on for another PS4 that had this address: this one was not shared through.
  const all = (was === SHARED || was === LEFT) && useOwnConsoles.getState().own[addr] === undefined && !maybeAnother(addr, was);
  const me = syncId();
  for (let attempt = 0; ; attempt++) {
    const got = await meshDocGet(addr, DOC, { quiet: true });
    if (!got.supported) return true;
    const m = asMap(got.doc?.m);
    const left = all ? {} : withoutMine(m, me, useConsolesStore.getState().consoles.map((c) => c.addr), addr);
    if (sameMap(left, m)) break;
    const put = await meshDocPut(addr, DOC, got.rev, { v: 2, m: left }, { quiet: true });
    if (!put.supported) return true;
    if (put.saved) break;
    if (attempt >= 3) return false;
  }
  const gone = await removeConsoleBackup(addr, me);
  if (gone) {
    setTaken(addr, now);
    setSharedId(addr, undefined);
  }
  return gone;
}

/** PS4s that were shared through and are no longer on the list, removed here or on another device:
 *  what is there goes now, or the person is told that it is still there. */
async function leaveRemoved(): Promise<void> {
  const listed = (addr: string) => useConsolesStore.getState().consoles.some((c) => c.addr === addr);
  for (const addr of Object.keys(useOwnConsoles.getState().own)) if (!listed(addr)) useOwnConsoles.getState().set(addr, false);
  for (const [addr, at] of Object.entries(takenBack())) {
    if (at !== SHARED || listed(addr)) continue;
    if (await takeBack(addr).catch(() => false)) setTaken(addr, null);
    else {
      setTaken(addr, LEFT);
      pushNotice("warn", trStatic("own_ps4_still_there", "Your settings are still on the PS4 at {addr}: it didn't answer. Add it again when it is on, and the app takes them off.", { addr }));
    }
  }
}

const answers = (addr: string) => useConsoleStatusStore.getState().byAddr[addr]?.light === "up";

/** The PS4 on show, when its helper answers. */
function shownPs4(): string | null {
  const addr = useConsolesStore.getState().selected;
  return addr && answers(addr) ? addr : null;
}

const PULL_MS = 60_000;
const PUSH_MS = 800;

/** Starts sharing; returns a stop. */
export function startMeshShare(): () => void {
  // The baseline: what this device has now is "from before" (lowest stamp, the first time a key
  // is seen), so a change made from here on is stamped as a change.
  stampNow(true);
  // Shared through before this version noted it.
  for (const c of useConsolesStore.getState().consoles) if (isOwnConsole(c.addr)) setShared(c.addr);
  let running: Promise<void> = Promise.resolve();
  const run = () => {
    running = running
      .then(async () => {
        if (storageClosed()) return;
        const addr = shownPs4();
        useOwnConsoles.getState().learnIds();
        if (addr && isOwnConsole(addr)) {
          setShared(addr);
          await syncWith(addr);
        } else stampNow(); // keep the change's real time for when a PS4 to share through is reachable
        for (const c of useConsolesStore.getState().consoles)
          if (!isOwnConsole(c.addr) && answers(c.addr)) await takeBack(c.addr);
        await leaveRemoved();
      })
      .catch((e: unknown) => console.warn("[mesh-share]", e instanceof Error ? e.message : String(e)));
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(run, PUSH_MS);
  };
  const stopWrites = onStorageWrite((key) => {
    if (!applying && isSharedKey(key) && stampNow().changed) soon();
  });
  const stopConsoles = useConsolesStore.subscribe((s, prev) => {
    if (!applying && s.consoles !== prev.consoles && stampNow().changed) soon();
  });
  // A PS4 came on show: sync now.
  let last: string | null = null;
  const onShow = () => {
    const addr = shownPs4();
    if (addr === last) return;
    last = addr;
    if (addr) run();
  };
  const stopSelected = useConsolesStore.subscribe(onShow);
  const stopStatus = useConsoleStatusStore.subscribe(onShow);
  const stopOwn = useOwnConsoles.subscribe(run);
  onShow();
  const pull = () => {
    if (document.visibilityState === "visible") run();
  };
  const every = setInterval(pull, PULL_MS);
  window.addEventListener("focus", pull);
  return () => {
    stopWrites();
    stopConsoles();
    stopSelected();
    stopStatus();
    stopOwn();
    clearTimeout(timer);
    clearInterval(every);
    window.removeEventListener("focus", pull);
  };
}
