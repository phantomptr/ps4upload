/**
 * The devices that use each PS4: who is connected, what each is doing, who asks to be let in, and
 * the events they cause. Read for the PS4 on show while the app is open (layout/useMeshSync).
 * Against an older helper or engine everything here stays empty and nothing is shown.
 */
import { create } from "zustand";
import {
  fetchMeshState,
  postMeshActivity,
  type MeshActivityItem,
  type MeshDevice,
  type MeshEvent,
  type MeshJoin,
  type MeshState,
} from "../api/mesh";
import type { ActivityEntry } from "../lib/activity";

export interface ConsoleMesh {
  /** null until the first answer; false for an older helper or engine. */
  supported: boolean | null;
  state: MeshState | null;
  error: unknown;
  /** When the last answer came. */
  at: number;
}

const EMPTY: ConsoleMesh = { supported: null, state: null, error: null, at: 0 };

export const useMeshStore = create<{ byAddr: Record<string, ConsoleMesh> }>(() => ({ byAddr: {} }));

function put(addr: string, patch: Partial<ConsoleMesh>) {
  useMeshStore.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: { ...(s.byAddr[addr] ?? EMPTY), ...patch } } }));
}

export function meshFor(addr: string): ConsoleMesh {
  return useMeshStore.getState().byAddr[addr] ?? EMPTY;
}

export function useMesh(addr: string | null | undefined): ConsoleMesh {
  return useMeshStore((s) => (addr ? (s.byAddr[addr] ?? EMPTY) : EMPTY));
}

/** One id per window: each browser tab of one engine is its own. */
export const meshClientId: string = `${Math.random().toString(36).slice(2, 12)}${Date.now().toString(36)}`;

type EventListener = (addr: string, e: MeshEvent, state: MeshState) => void;
const listeners = new Set<EventListener>();

/** Called once for every event another device caused, as it arrives. */
export function onMeshEvent(fn: EventListener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

const cursors = new Map<string, { rev: number; ev: number; primed: boolean }>();
const polling = new Map<string, Promise<void>>();

/** Reads one PS4's devices. Callers at the same time share one read. */
export function pollMesh(addr: string): Promise<void> {
  const running = polling.get(addr);
  if (running) return running;
  const p = pollOnce(addr).finally(() => polling.delete(addr));
  polling.set(addr, p);
  return p;
}

async function pollOnce(addr: string): Promise<void> {
  const cur = cursors.get(addr) ?? { rev: 0, ev: 0, primed: false };
  try {
    const a = await fetchMeshState(addr, cur.rev, cur.ev, meshClientId);
    if (!a.supported) {
      cursors.delete(addr);
      put(addr, { supported: false, state: null, error: null, at: Date.now() });
      return;
    }
    if (a.same) {
      put(addr, { supported: true, error: null, at: Date.now() });
      return;
    }
    // The helper restarted: its event numbers start again.
    const seen = cur.primed && a.ev < cur.ev ? 0 : cur.ev;
    put(addr, { supported: true, state: a, error: null, at: Date.now() });
    cursors.set(addr, { rev: a.rev, ev: a.ev, primed: true });
    // Not the backlog the first read brings, and not what this device did itself.
    if (!cur.primed) return;
    for (const e of a.events) {
      if (e.seq <= seen || e.by === a.you) continue;
      for (const fn of listeners) fn(addr, e, a);
    }
  } catch (error) {
    put(addr, { error, at: Date.now() });
  }
}

/** Reads everything again (after a change made here). */
export async function refreshMesh(addr: string): Promise<void> {
  // A read already on its way may be from before the change.
  await polling.get(addr);
  const cur = cursors.get(addr);
  if (cur) cursors.set(addr, { ...cur, rev: 0 });
  await pollMesh(addr);
}

/** This window's work on `addr`, as the other devices see it. Kinds go as the app's own tokens
 *  (`upload`), so each device words them in its own language. */
export function presenceItems(entries: readonly ActivityEntry[], addr: string): MeshActivityItem[] {
  return entries
    .filter((e) => e.outcome === "running" && e.addr === addr)
    .slice(0, 8)
    .map((e) => ({
      kind: e.kind,
      title: e.label.slice(0, 80),
      pct: e.totalBytes ? Math.max(0, Math.min(100, Math.round(((e.bytes ?? 0) / e.totalBytes) * 100))) : null,
    }));
}

const lastPosted = new Map<string, { json: string; at: number }>();

/** Sends this window's work when it changed, or every `refreshMs` to say it is still here. */
export async function publishPresence(addr: string, items: MeshActivityItem[], refreshMs = 8000): Promise<void> {
  if (meshFor(addr).supported !== true) return;
  const json = JSON.stringify(items);
  const last = lastPosted.get(addr);
  if (last && last.json === json && Date.now() - last.at < refreshMs) return;
  lastPosted.set(addr, { json, at: Date.now() });
  try {
    await postMeshActivity(addr, meshClientId, items);
  } catch {
    lastPosted.delete(addr); // Try again next time.
  }
}

export function deviceName(d: Pick<MeshDevice, "nick" | "name">): string {
  return d.nick || d.name || "PS4Upload";
}

/** The other devices online now with work on this PS4. */
export function othersBusy(state: MeshState | null): { device: MeshDevice; items: MeshActivityItem[] }[] {
  if (!state) return [];
  return state.devices
    .filter((d) => d.online && d.id !== state.you)
    .map((device) => ({ device, items: device.activity.filter((a) => a.kind !== "browsers") }))
    .filter((x) => x.items.length > 0);
}

/** The presence kind of a device that plays Remote Play on the PS4. */
export const RP_ACTIVITY = "Remote Play";

/** The other devices playing Remote Play on this PS4 right now (it takes one at a time). */
export function othersRemotePlaying(state: MeshState | null): MeshDevice[] {
  return othersBusy(state)
    .filter((x) => x.items.some((a) => a.kind === RP_ACTIVITY))
    .map((x) => x.device);
}

/** The other devices playing Remote Play that take a phone as a controller, and where. */
export function remotePlayPads(state: MeshState | null): Array<{ device: MeshDevice; pad: string }> {
  return othersBusy(state).flatMap((x) => {
    const pad = x.items.find((a) => a.kind === RP_ACTIVITY)?.pad;
    return typeof pad === "string" && pad.startsWith("ws://") ? [{ device: x.device, pad }] : [];
  });
}

/** The other devices hosting a Play Room, each once; never this app's own engine (`ownWs`: the
 *  socket this app publishes). */
export function nearbyJoins(state: MeshState | null, ownWs: string | null = null): Array<{ device: MeshDevice; join: MeshJoin }> {
  const seen = new Set<string>();
  return othersBusy(state).flatMap((x) => {
    const join = x.items.find((a) => a.kind === RP_ACTIVITY)?.join;
    if (!join || !/^wss?:\/\//.test(join.ws) || join.ws === ownWs || seen.has(join.ws)) return [];
    seen.add(join.ws);
    return [{ device: x.device, join }];
  });
}

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** "Upload Game.pkg 42%" */
export function itemText(tr: Tr, a: MeshActivityItem): string {
  const key = `activity_kind_${a.kind}`;
  const kind = tr(key);
  return [kind === key ? a.kind : kind, a.title, typeof a.pct === "number" ? `${a.pct}%` : ""].filter(Boolean).join(" ");
}
