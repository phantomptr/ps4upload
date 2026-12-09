/**
 * Files picked in a browser (the web UI) sent to the engine first, like the sibling app's web UI:
 * a browser has no path to give, so the engine keeps a copy (`POST /api/upload/stage`) and the
 * app uploads or installs that copy, the same as a file picked in the desktop app.
 */
import { ENGINE_URL, EngineError } from "../api/engine";

export interface Staged {
  uploadId: string;
  /** Each file's path on the engine's computer. */
  paths: string[];
  /** A folder sent file by file: the folder's path there. */
  root: string | null;
}

/** One request: the files, with an earlier upload to add to and the place in a folder. */
function send(
  files: File[],
  query: string,
  onBytes: (sent: number) => void,
  base = ENGINE_URL,
): Promise<{ upload_id: string; files: { path: string }[]; root: string | null }> {
  return new Promise((resolve, reject) => {
    const form = new FormData();
    for (const f of files) form.append("file", f, f.name);
    const xhr = new XMLHttpRequest();
    xhr.open("POST", `${base}/api/upload/stage${query}`);
    xhr.upload.onprogress = (e) => onBytes(e.loaded);
    xhr.onerror = () => reject(new EngineError("unreachable", "the engine did not answer"));
    xhr.onload = () => {
      let doc: unknown;
      try {
        doc = JSON.parse(xhr.responseText);
      } catch {
        doc = null;
      }
      if (xhr.status >= 200 && xhr.status < 300 && doc && typeof doc === "object") {
        resolve(doc as { upload_id: string; files: { path: string }[]; root: string | null });
        return;
      }
      const o = (doc ?? {}) as { error?: unknown; reason?: unknown };
      reject(
        new EngineError(
          "http",
          typeof o.error === "string" ? o.error : `HTTP ${xhr.status}`,
          xhr.status,
          typeof o.reason === "string" ? o.reason : undefined,
        ),
      );
    };
    xhr.send(form);
  });
}

/** The folder path of a file picked with a folder picker ("Game/sce_sys/param.sfo"), or "". */
export function relPathOf(f: File): string {
  return (f as File & { webkitRelativePath?: string }).webkitRelativePath ?? "";
}

/**
 * Sends `files` to the engine and says how far it got (0..1). Files picked from a folder go one
 * per request with their place in it, so the engine rebuilds the folder (`root`).
 */
export async function stageFiles(files: File[], onProgress: (fraction: number) => void): Promise<Staged> {
  const total = files.reduce((n, f) => n + f.size, 0) || 1;
  const folder = files.length > 0 && files.every((f) => relPathOf(f) !== "");
  if (!folder) {
    const r = await send(files, "", (sent) => onProgress(Math.min(1, sent / total)));
    onProgress(1);
    return { uploadId: r.upload_id, paths: r.files.map((f) => f.path), root: null };
  }
  let id = "";
  let done = 0;
  let root: string | null = null;
  const paths: string[] = [];
  for (const f of files) {
    const q = `?relpath=${encodeURIComponent(relPathOf(f))}${id ? `&upload_id=${id}` : ""}`;
    const r = await send([f], q, (sent) => onProgress(Math.min(1, (done + sent) / total)));
    id = r.upload_id;
    root = r.root;
    paths.push(...r.files.map((x) => x.path));
    done += f.size;
  }
  onProgress(1);
  return { uploadId: id, paths, root };
}
