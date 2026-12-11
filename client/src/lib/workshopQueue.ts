/**
 * The Workshop's queue: games made one after another on the engine's computer. Pure: what the
 * queue holds and how it changes (state/workshopQueue.ts runs it).
 */
export type QueueStatus = "pending" | "running" | "done" | "failed" | "cancelled";
export type QueueMake = "pkg" | "folder";

/** What a game in the queue becomes. */
export interface QueueChoices {
  make: QueueMake;
  /** Where it goes; "": beside the game. */
  outputDir: string;
  gentle: boolean;
  /** Install the package on this PS4 once it is made; "": keep it. */
  installOn: string;
}

export interface QueueGame extends QueueChoices {
  id: string;
  source: string;
  update?: string;
  wholeGame?: boolean;
  status: QueueStatus;
  /** The engine's build, while it runs and after. */
  buildId?: string;
  /** What was made. */
  output?: string;
  error?: string;
}

/** The queue as it was kept, anything unreadable left out. */
export function parseQueue(raw: string | null): QueueGame[] {
  if (!raw) return [];
  let v: unknown;
  try {
    v = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(v)) return [];
  const out: QueueGame[] = [];
  for (const x of v) {
    if (!x || typeof x !== "object") continue;
    const o = x as Record<string, unknown>;
    const text = (k: string) => (typeof o[k] === "string" ? (o[k] as string) : "");
    if (!text("id") || !text("source")) continue;
    const status = (["pending", "running", "done", "failed", "cancelled"] as const).find((s) => s === o.status) ?? "pending";
    out.push({
      id: text("id"),
      source: text("source"),
      ...(text("update") ? { update: text("update") } : {}),
      ...(o.wholeGame === true ? { wholeGame: true } : {}),
      make: o.make === "folder" ? "folder" : "pkg",
      outputDir: text("outputDir"),
      gentle: o.gentle === true,
      installOn: text("installOn"),
      // Being started when the app closed, with no build to follow: it waits.
      status: status === "running" && !text("buildId") ? "pending" : status,
      ...(text("buildId") ? { buildId: text("buildId") } : {}),
      ...(text("output") ? { output: text("output") } : {}),
      ...(text("error") ? { error: text("error") } : {}),
    });
  }
  return out;
}

/** The same game with the same update is waiting or being made already. */
export function isQueued(items: readonly QueueGame[], source: string, update?: string): boolean {
  return items.some((i) => i.source === source && (i.update ?? "") === (update ?? "") && (i.status === "pending" || i.status === "running"));
}

/** `id` moved one place up (-1) or down (1). */
export function moved(items: readonly QueueGame[], id: string, delta: -1 | 1): QueueGame[] {
  const from = items.findIndex((i) => i.id === id);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= items.length) return [...items];
  const out = [...items];
  [out[from], out[to]] = [out[to], out[from]];
  return out;
}

/** Without the ones that ended. */
export function withoutFinished(items: readonly QueueGame[]): QueueGame[] {
  return items.filter((i) => i.status === "pending" || i.status === "running");
}

/** The file's or folder's name in a path. */
export function nameOf(path: string): string {
  return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? path;
}
