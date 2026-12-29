/**
 * What the desktop app can do that a browser can't: native file dialogs, writing a download to the
 * path the user picked, "Show in folder", dropped files' paths. Every function is for the Tauri app
 * only; screens check `isDesktopApp()` first and offer the browser way otherwise.
 *
 * The pick functions give real paths on a phone too: a file picked there is copied into the app
 * first (lib/pickedFiles.ts), except on Android once the app may read the phone's storage: then
 * the app's own window (components/PhoneFiles.tsx) gives the file where it is, and folders too.
 * A phone's file window shows every file (it knows no .pkg or .elf
 * type to filter by); the screens and the engine check what was picked.
 */
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { open as openFile, remove as removeFile, type FileHandle } from "@tauri-apps/plugin-fs";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { EngineError } from "../api/engine";
import { pickOnPhone, type PhonePick } from "../state/phonePicker";
import { canBrowsePhone } from "./androidStorage";
import { isPhoneApp, toLocalPaths } from "./pickedFiles";

const WRITE_CHUNK = 4 * 1024 * 1024;

/** Running inside the Tauri app (not a plain browser tab). */
export function isDesktopApp(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function asList(v: string | string[] | null): string[] {
  if (!v) return [];
  return Array.isArray(v) ? v : [v];
}

/** The file window's type filter; none on a phone (see above). */
function typeFilter(name: string, extensions: string[]): { name: string; extensions: string[] }[] | undefined {
  return isPhoneApp() ? undefined : [{ name, extensions }];
}

/** Android: the app's own file window, when there is one and the person does not ask for the
 *  phone's. Null: use the system's. */
async function browsePhone(pick: PhonePick): Promise<string[] | null> {
  return canBrowsePhone() ? pickOnPhone(pick) : null;
}

/** Pick files to upload; [] when the dialog was closed. */
export async function pickFiles(title: string): Promise<string[]> {
  const here = await browsePhone({ mode: "file", title, multiple: true });
  if (here) return here;
  return toLocalPaths(asList(await open({ multiple: true, directory: false, title })));
}

/** Pick PS4 packages (.pkg) to install; [] when the dialog was closed. `parts`: also the first part of
 *  a counted set (Game.pkg.001), whose other parts lie beside it on this computer. On a phone a file of
 *  another kind is not copied: its bare name comes back, which the Install screen skips. */
export async function pickPackages(title: string, filterName: string, { parts = false } = {}): Promise<string[]> {
  const here = await browsePhone({ mode: "file", title, extensions: ["pkg"], multiple: true });
  if (here) return here;
  return toLocalPaths(
    asList(
      await open({
        multiple: true,
        directory: false,
        title,
        filters: typeFilter(filterName, ["pkg", "PKG", ...(parts ? ["000", "001", "00", "01"] : [])]),
      }),
    ),
    { accept: ["pkg"] },
  );
}

/** Pick GoldHEN cheat (.json, .shn, .mc4) and patch (.xml) files; [] when the dialog was closed. */
export async function pickCheatFiles(title: string, filterName: string): Promise<string[]> {
  const here = await browsePhone({ mode: "file", title, extensions: ["json", "shn", "mc4", "xml"], multiple: true });
  if (here) return here;
  return toLocalPaths(
    asList(
      await open({
        multiple: true,
        directory: false,
        title,
        filters: typeFilter(filterName, ["json", "shn", "mc4", "xml", "JSON", "SHN", "MC4", "XML"]),
      }),
    ),
  );
}

/** Pick one payload (.elf or .bin) to send; null when the dialog was closed. */
export async function pickPayload(title: string, filterName: string): Promise<string | null> {
  const here = await browsePhone({ mode: "file", title, extensions: ["elf", "bin"] });
  if (here) return here[0] ?? null;
  const picked = await open({
    multiple: false,
    directory: false,
    title,
    filters: typeFilter(filterName, ["elf", "bin", "ELF", "BIN"]),
  });
  if (typeof picked !== "string") return null;
  return (await toLocalPaths([picked]))[0] ?? null;
}

/** The archive picker's extensions: the last one of each name only, since the file window (and a
 *  phone's copy step) match the part after the last dot. So `.tar.gz` comes in as `gz`, which
 *  also lets a lone `.gz` through: the Files screen (lib/archive.ts) and the engine turn that one
 *  down. */
const ARCHIVE_PICK = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "zst", "tzst", "bz2", "tbz2", "tbz"];

/** Pick one archive (.zip, .7z, a multi-part .rar's first part, or a tar) to upload and extract;
 *  null when the dialog was closed. On a phone a file of another kind is not copied: its bare
 *  name comes back, which the Files screen turns down. */
export async function pickArchive(title: string, filterName: string): Promise<string | null> {
  const here = await browsePhone({ mode: "file", title, extensions: ARCHIVE_PICK });
  if (here) return here[0] ?? null;
  const picked = await open({
    multiple: false,
    directory: false,
    title,
    filters: typeFilter(filterName, [...ARCHIVE_PICK, ...ARCHIVE_PICK.map((e) => e.toUpperCase())]),
  });
  if (typeof picked !== "string") return null;
  return (await toLocalPaths([picked], { accept: ARCHIVE_PICK }))[0] ?? null;
}

/** The app has a folder window here. The iPhone app has none: its places to pick a folder show the
 *  app's own (components/BrowseEngine). */
export function canPickFolder(): boolean {
  return isDesktopApp() && (!isPhoneApp() || canBrowsePhone());
}

/** Pick a folder to upload; [] when the dialog was closed. */
export async function pickFolder(title: string): Promise<string[]> {
  const here = await browsePhone({ mode: "folder", title, multiple: true });
  if (here) return here;
  return asList(await open({ multiple: true, directory: true, title }));
}

/** One folder on this computer to save into, starting at `defaultPath`; null when the dialog was
 *  closed. */
export async function pickSaveFolder(title: string, defaultPath?: string): Promise<string | null> {
  const here = await browsePhone({ mode: "folder", title });
  if (here) return here[0] ?? null;
  const picked = await open({ multiple: false, directory: true, title, defaultPath });
  return typeof picked === "string" ? picked : null;
}

/** Where to save a download; null when the dialog was closed. */
export async function pickSavePath(defaultName: string, title: string): Promise<string | null> {
  return save({ defaultPath: defaultName, title });
}

/** Writes all of `buf`: one write may take only part of it (a disk that is almost full). */
async function writeAll(file: Pick<FileHandle, "write">, buf: Uint8Array): Promise<void> {
  for (let at = 0; at < buf.length; ) {
    const n = await file.write(at ? buf.subarray(at) : buf);
    if (!(n > 0)) throw new EngineError("http", "the disk took no more", undefined, "download_short");
    at += n;
  }
}

/** How much of a download may still be only in the computer's memory. */
const SECURE_EVERY = 64 * 1024 * 1024;

/** Has the drive really keep what was written to `path`: until then a power cut, or a USB drive
 *  pulled out, takes a file that was called done. An address from a phone's file window is no path
 *  the app could do that for. */
async function secure(path: string): Promise<void> {
  if (!path.startsWith("content:")) await invoke("sync_file", { path });
}

/** Takes away what a write that failed left at `path`. Where the app may not delete (a phone's
 *  file window gives an address, not a file of ours), it is emptied instead. */
async function dropPartial(path: string): Promise<void> {
  try {
    await removeFile(path);
  } catch {
    const file = await openFile(path, { write: true, truncate: true }).catch(() => null);
    await file?.close().catch(() => undefined);
  }
}

/** Runs `write` on a new file at `path`; one it does not finish does not stay. */
async function writeNew<T>(path: string, write: (file: FileHandle) => Promise<T>): Promise<T> {
  const file = await openFile(path, { write: true, create: true, truncate: true });
  let whole = false;
  try {
    const out = await write(file);
    await secure(path);
    whole = true;
    return out;
  } finally {
    await file.close().catch(() => undefined);
    if (!whole) await dropPartial(path);
  }
}

/** How long a download waits for a PS4 that went silent, counted from the last byte that came, and
 *  how often it asks. (The engine has waited two minutes by itself before.) */
const WAIT_FOR_PS4_MS = 30 * 60_000;
const ASK_EVERY_MS = 5_000;
/** How often a download begins with yet another file that replaced the one before on the PS4. */
const MAX_FILES = 4;

/**
 * Fetch `url` and write it to `path` piece by piece (a big file never sits in memory whole).
 * `onProgress(done, total)` follows it; total is 0 when the engine didn't say. When the PS4 goes
 * silent on the way, the part stays and the rest is asked for until it answers again
 * (`onWaiting` says so); a file that was replaced meanwhile starts over. One that fails, is
 * stopped or ends short leaves no file.
 */
export async function downloadToPath(
  url: string,
  path: string,
  onProgress: (done: number, total: number) => void,
  signal?: AbortSignal,
  onWaiting: (waiting: boolean) => void = () => undefined,
): Promise<number> {
  let answer = await startDownload(url, signal);
  for (let files = 1; ; files++) {
    const from = answer;
    const got = await writeNew(path, (file) => fill(file, path, url, from, files === MAX_FILES, onProgress, onWaiting, signal));
    if (typeof got === "number") return got;
    answer = got;
  }
}

/** Writes the file `first` begins, however often its answer breaks off: its size, or the answer
 *  with the new file when the PS4 has another one there now. */
async function fill(
  file: FileHandle,
  path: string,
  url: string,
  first: Answer,
  lastFile: boolean,
  onProgress: (done: number, total: number) => void,
  onWaiting: (waiting: boolean) => void,
  signal?: AbortSignal,
): Promise<number | Answer> {
  const { total, mark } = first;
  let done = 0;
  let heard = Date.now();
  let res = first.res;
  let secured = 0;
  for (;;) {
    // Secured on the way too: all of it at the end can take a slow drive minutes, with the bar
    // full. A drive that fails then has the disk's own words, like a write that fails.
    const broke = await pour(res, file, async (bytes) => {
      done += bytes;
      heard = Date.now();
      onProgress(done, total);
      if (done - secured < SECURE_EVERY) return;
      await secure(path);
      secured = done;
      heard = Date.now();
    });
    if (signal?.aborted) throw broke ?? signal.reason;
    if (!broke && (!total || done === total)) return done;
    if (!mark || !total || done > total) {
      if (broke) throw broke;
      wholeOrThrow(done, total);
    }
    onWaiting(true);
    let next: Answer;
    try {
      next = await askForRest(url, done, mark, heard, broke, signal);
    } finally {
      onWaiting(false);
    }
    if (next.res.status !== 206) {
      if (!lastFile) return next;
      throw new EngineError("http", "the file keeps changing", undefined, "file_keeps_changing");
    }
    res = next.res;
  }
}

/** Writes an answer's bytes: null at its end, or what broke it off (what the disk says is thrown). */
async function pour(res: Response, file: FileHandle, wrote: (bytes: number) => Promise<void>): Promise<Error | null> {
  const asError = (e: unknown) => (e instanceof Error ? e : new Error(String(e)));
  if (!res.body) {
    const buf = await res.arrayBuffer().then((b) => new Uint8Array(b), asError);
    if (buf instanceof Error) return buf;
    await writeAll(file, buf);
    await wrote(buf.length);
    return null;
  }
  // Network pieces are small; gather them into WRITE_CHUNK before each write (fewer IPC calls).
  const reader = res.body.getReader();
  let pending: Uint8Array[] = [];
  let pendingBytes = 0;
  const flush = async () => {
    if (!pendingBytes) return;
    const buf = new Uint8Array(pendingBytes);
    let at = 0;
    for (const p of pending) {
      buf.set(p, at);
      at += p.length;
    }
    pending = [];
    pendingBytes = 0;
    await writeAll(file, buf);
    await wrote(buf.length);
  };
  for (;;) {
    const piece = await reader.read().catch(asError);
    if (piece instanceof Error || piece.done) {
      await flush();
      return piece instanceof Error ? piece : null;
    }
    if (piece.value.length) {
      pending.push(piece.value);
      pendingBytes += piece.value.length;
      if (pendingBytes >= WRITE_CHUNK) await flush();
    }
  }
}

/** Asks for what comes after `done` bytes until the PS4 answers, or has been silent too long. */
async function askForRest(
  url: string,
  done: number,
  mark: string,
  heard: number,
  broke: Error | null,
  signal?: AbortSignal,
): Promise<Answer> {
  let last: unknown = broke ?? new EngineError("http", `it stopped after ${done} bytes`, undefined, "download_short");
  while (Date.now() - heard < WAIT_FOR_PS4_MS) {
    await pause(ASK_EVERY_MS, signal);
    try {
      const next = await startDownload(url, signal, { Range: `bytes=${done}-`, "If-Range": mark });
      const at = /^bytes (\d+)-/.exec(next.res.headers.get("Content-Range") ?? "")?.[1];
      if (next.res.status === 206 && Number(at ?? NaN) !== done) {
        throw new EngineError("bad_response", `asked for the rest from ${done}, got ${at ?? "?"}`);
      }
      return next;
    } catch (e) {
      if (signal?.aborted || !mayAnswerLater(e)) throw e;
      last = e;
    }
  }
  throw last;
}

/** Whether a request failed because the PS4 or the engine is away or busy, not because of the file. */
function mayAnswerLater(e: unknown): boolean {
  if (!(e instanceof EngineError)) return true; // fetch itself: the engine did not answer
  return e.reason === "busy" || e.reason === "falling_asleep" || [502, 503, 504].includes(e.status ?? 0);
}

/** Waits `ms`; a stop ends it at once. */
function pause(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(signal.reason);
    const stop = () => {
      clearTimeout(timer);
      reject(signal?.reason);
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", stop);
      resolve();
    }, ms);
    signal?.addEventListener("abort", stop, { once: true });
  });
}

/** Fetches `url` whole into memory, for what a phone's app saves by itself (lib/rpCapture). */
export async function downloadBlob(url: string, signal?: AbortSignal): Promise<Blob> {
  const { res, total } = await startDownload(url, signal);
  const blob = await res.blob();
  wholeOrThrow(blob.size, total);
  return blob;
}

/** A download that ended before all of it came (`total` 0: the engine did not say) is no file. */
function wholeOrThrow(done: number, total: number): void {
  if (total > 0 && done !== total) {
    throw new EngineError("http", `${done} of ${total} bytes arrived`, undefined, "download_short");
  }
}

/** A download's answer: its size (0 when the engine didn't say) and what marks the file as it is
 *  now ("" when it can't go on after a break, as a folder's zip). */
interface Answer {
  res: Response;
  total: number;
  mark: string;
}

/** Asks for `url`: the answer, or why there is none. */
async function startDownload(url: string, signal?: AbortSignal, headers?: Record<string, string>): Promise<Answer> {
  const res = await fetch(url, { signal, headers });
  if (!res.ok) {
    let text = "";
    let reason: string | undefined;
    try {
      const body = await res.text();
      const json = JSON.parse(body) as { error?: unknown; reason?: unknown };
      text = typeof json.error === "string" ? json.error : body.slice(0, 300);
      if (typeof json.reason === "string" && json.reason) reason = json.reason;
    } catch {
      // No readable body: the status is enough.
    }
    // As the engine's other calls fail, so the screen words it the same way (lib/errorText.ts).
    throw new EngineError("http", text || `HTTP ${res.status}`, res.status, reason);
  }
  // (Of a packed answer it is the packed size, which says nothing here.)
  const total = res.headers.get("Content-Encoding") ? 0 : Number(res.headers.get("Content-Length")) || 0;
  return { res, total, mark: res.headers.get("ETag") ?? "" };
}

/** Save a small text file (a settings backup): the save dialog in the desktop app, a browser
 *  download otherwise. Returns where it went (the browser does not say: ""), or null when the
 *  dialog was closed. */
export async function saveTextFile(defaultName: string, title: string, text: string): Promise<string | null> {
  if (!isDesktopApp()) {
    const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = defaultName;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return "";
  }
  const path = await save({ defaultPath: defaultName, title });
  if (!path) return null;
  await writeNew(path, (file) => writeAll(file, new TextEncoder().encode(text)));
  return path;
}

/** Save a small binary file (a picture): the save dialog in the desktop app, a browser download
 *  otherwise. Returns where it went (the browser does not say: ""), or null when the dialog was
 *  closed. */
export async function saveBinaryFile(defaultName: string, title: string, data: Blob): Promise<string | null> {
  if (!isDesktopApp()) {
    const url = URL.createObjectURL(data);
    const a = document.createElement("a");
    a.href = url;
    a.download = defaultName;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return "";
  }
  const path = await save({ defaultPath: defaultName, title });
  if (!path) return null;
  const bytes = new Uint8Array(await data.arrayBuffer());
  await writeNew(path, (file) => writeAll(file, bytes));
  return path;
}

/** "Show in folder" can do something here: the computer app only. A phone has no file manager
 *  the app can open at a file (the call does nothing there), and a browser tab has none at all. */
export function canShowInFolder(): boolean {
  return isDesktopApp() && !isPhoneApp();
}

/** Show the file in the computer's file manager (`canShowInFolder()` first). */
export async function showInFolder(path: string): Promise<void> {
  await revealItemInDir(path);
}

/** Open a web page in the computer's browser (desktop app); a new tab in a browser. Only the
 *  project's GitHub pages, its Discord invite, its Ko-fi page, the author's X page and the
 *  website's /join/ and /rooms/ pages are allowed by the app's capabilities
 *  (src-tauri/capabilities/default.json). */
export async function openExternal(url: string): Promise<void> {
  if (isDesktopApp()) await openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}
