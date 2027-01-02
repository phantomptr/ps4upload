/**
 * Files picked in a browser (the web UI) sent to the engine first, like the sibling app's web UI:
 * a browser has no path to give, so the engine keeps a copy (`POST /api/upload/stage`) and the
 * app uploads or installs that copy, the same as a file picked in the desktop app.
 */
import { ENGINE_URL, EngineError } from "../api/engine";

/** The engine's computer has no room for what was picked. */
export class NoRoomError extends EngineError {
  readonly need: number;
  readonly free: number;
  constructor(message: string, need: number, free: number) {
    // Not the engine's "no_space", which is about where a package being made goes.
    super("http", message, 507, "no_room_here");
    this.need = need;
    this.free = free;
  }
}

/** The person stopped the sending. */
export class SendCancelled extends Error {}

interface Answer {
  upload_id: string;
  files: { path: string }[];
  root: string | null;
}

/** One request: a file, or none for the size of what will come. */
function send(file: File | null, query: string, onBytes: (sent: number) => void, signal?: AbortSignal): Promise<Answer> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    const stop = () => xhr.abort();
    const over = () => signal?.removeEventListener("abort", stop);
    xhr.open("POST", `${ENGINE_URL}/api/upload/stage${query}`);
    xhr.upload.onprogress = (e) => onBytes(e.loaded);
    xhr.onabort = () => {
      over();
      reject(new SendCancelled("cancelled"));
    };
    xhr.onerror = () => {
      over();
      reject(new EngineError("unreachable", "the engine did not answer"));
    };
    xhr.onload = () => {
      over();
      let doc: unknown;
      try {
        doc = JSON.parse(xhr.responseText);
      } catch {
        doc = null;
      }
      if (xhr.status >= 200 && xhr.status < 300 && doc && typeof doc === "object") {
        resolve(doc as Answer);
        return;
      }
      const o = (doc ?? {}) as { error?: unknown; reason?: unknown; need?: unknown; free?: unknown };
      const words = typeof o.error === "string" ? o.error : `HTTP ${xhr.status}`;
      reject(
        typeof o.need === "number" && typeof o.free === "number"
          ? new NoRoomError(words, o.need, o.free)
          : new EngineError("http", words, xhr.status, typeof o.reason === "string" ? o.reason : undefined),
      );
    };
    signal?.addEventListener("abort", stop);
    if (!file) {
      xhr.send();
      return;
    }
    const form = new FormData();
    form.append("file", file, file.name);
    xhr.send(form);
  });
}

/** Removes one upload, as a whole, from the engine's computer. */
async function removeUpload(id: string): Promise<void> {
  await fetch(`${ENGINE_URL}/api/upload/stage/${id}`, { method: "DELETE" });
}

/** The folder path of a file picked with a folder picker ("Game/sce_sys/param.sfo"), or "". */
export function relPathOf(f: File): string {
  return (f as File & { webkitRelativePath?: string }).webkitRelativePath ?? "";
}

export interface StageDeps {
  send: typeof send;
  remove: (id: string) => Promise<void>;
}

export interface StageOptions {
  signal?: AbortSignal;
  /** How far it got (0..1). */
  onProgress?: (fraction: number) => void;
  /** What to keep of what arrived whole when the rest does not; else all of it is removed. */
  keepWhole?: KeepWhole;
}

/** `always`, or `on_failure`: not when the person stops it, who then wants none of it. */
export type KeepWhole = "always" | "on_failure";

export interface StageResult {
  /** The engine's own paths: a loose file's, or a folder's. */
  paths: string[];
  /** Why the rest did not get there ({@link SendCancelled} for a cancel); null when all did. */
  error: unknown;
}

interface Upload {
  id: string;
  paths: string[];
}

/**
 * Sends `groups` to the engine: loose files, or one folder's files with their place in it
 * ({@link relPathOf}), one file per request. The size of everything goes first, so an engine
 * without the room says so before the first file. A folder that is not whole is always removed.
 *
 * Loose files share an upload, so the parts of an archive or a package lie side by side; one whose
 * name was sent already gets an upload of its own.
 */
export async function stageGroups(
  groups: readonly File[][],
  { signal, onProgress, keepWhole }: StageOptions = {},
  deps: StageDeps = { send, remove: removeUpload },
): Promise<StageResult> {
  const total = groups.flat().reduce((n, f) => n + f.size, 0);
  let done = 0;
  const say = (sent: number) => onProgress?.(total > 0 ? Math.min(1, sent / total) : 0);
  const check = () => {
    if (signal?.aborted) throw new SendCancelled("cancelled");
  };
  /** The uploads made, and what arrived whole in each. */
  const uploads: Upload[] = [];
  /** The one the size of everything started, until the first file goes into it. */
  let first: Upload | null = null;
  const start = (id: string): Upload => {
    const u = { id, paths: [] };
    uploads.push(u);
    return u;
  };
  const add = async (file: File, to: Upload | null, rel: string): Promise<{ to: Upload; answer: Answer }> => {
    check();
    const into = to ?? first;
    first = null;
    const q = new URLSearchParams();
    if (into) q.set("upload_id", into.id);
    if (rel) q.set("relpath", rel);
    const query = q.toString();
    const answer = await deps.send(file, query && `?${query}`, (sent) => say(done + Math.min(sent, file.size)), signal);
    done += file.size;
    say(done);
    return { to: into ?? start(answer.upload_id), answer };
  };
  try {
    check();
    first = start((await deps.send(null, `?total_bytes=${total}`, () => {}, signal)).upload_id);
    for (const files of groups) {
      if (files.length === 0) continue;
      let to: Upload | null = null;
      if (files.every((f) => relPathOf(f) !== "")) {
        let root: string | null = null;
        for (const f of files) {
          const r = await add(f, to, relPathOf(f));
          to = r.to;
          root = r.answer.root;
        }
        if (to && root) to.paths.push(root);
        continue;
      }
      let names = new Set<string>();
      for (const f of files) {
        const name = f.name.toLowerCase();
        if (names.has(name)) {
          to = null;
          names = new Set();
        }
        names.add(name);
        const r = await add(f, to, "");
        to = r.to;
        to.paths.push(...r.answer.files.map((x) => x.path));
      }
    }
    check();
    onProgress?.(1);
    return { paths: uploads.flatMap((u) => u.paths), error: null };
  } catch (error) {
    const keep = keepWhole === "always" || (keepWhole === "on_failure" && !(error instanceof SendCancelled));
    const gone = uploads.filter((u) => !keep || u.paths.length === 0);
    await Promise.allSettled(gone.map((u) => deps.remove(u.id)));
    return { paths: keep ? uploads.flatMap((u) => u.paths) : [], error };
  }
}

/** Sends loose files, all or none of them; the engine's paths. */
export async function stageFiles(files: File[]): Promise<string[]> {
  const { paths, error } = await stageGroups([files]);
  if (error) throw error;
  return paths;
}
