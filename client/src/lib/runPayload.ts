/**
 * Run a payload that is on the PS4 (Files: double-click, or its menu). The file is read from the
 * PS4 and sent to its payload loader like any other. PS4Upload's helper never goes this way, told
 * by its name and by its bytes: Connection sends it, which waits for a running one to go first.
 * Not tested on a PS4 yet.
 */
import { downloadUrl, ENGINE_URL, EngineError, sendPayloadBytes, type SentPayload } from "../api/engine";

/** The engine's own cap on a payload. */
export const RUN_MAX_BYTES = 64 * 1024 * 1024;

/** What the helper's file carries (as the engine's `is_helper_image` looks for it). */
const HELPER_MARKS = ["PS4UPLOAD_HELPER_VERSION=", "AVA1TRUST"];

export function isPayloadName(name: string): boolean {
  return /\.(elf|bin)$/i.test(name);
}

/** A helper, by its name ("ps4upload.elf", "ps4upload-0.0.5.elf"). */
export function isHelperName(name: string): boolean {
  return isPayloadName(name) && /^ps[45]upload/i.test(name) && !/elfldr/i.test(name);
}

/** A helper, by its bytes. */
export function isHelperImage(bytes: Uint8Array): boolean {
  return HELPER_MARKS.some((m) => {
    const want = new TextEncoder().encode(m);
    outer: for (let i = bytes.indexOf(want[0]); i >= 0; i = bytes.indexOf(want[0], i + 1)) {
      for (let k = 1; k < want.length; k++) if (bytes[i + k] !== want[k]) continue outer;
      return true;
    }
    return false;
  });
}

export type RunProblem = "helper" | "not_payload" | "incomplete";

/** Why the file must not be sent, or null. `size` is what the PS4 says it has: part of a payload
 *  would run as it is, and an empty one would have the engine send its own helper. */
export function runProblem(bytes: Uint8Array, size: number): RunProblem | null {
  if (bytes.length !== size || bytes.length === 0) return "incomplete";
  if (isHelperImage(bytes)) return "helper";
  const elf = bytes[0] === 0x7f && bytes[1] === 0x45 && bytes[2] === 0x4c && bytes[3] === 0x46;
  return elf ? null : "not_payload";
}

/** A file that was not sent, and why. */
export class RunRefused extends Error {
  problem: RunProblem;
  constructor(problem: RunProblem) {
    super(problem);
    this.name = "RunRefused";
    this.problem = problem;
  }
}

/** Reads `path` from the PS4 and sends it to the loader on `port`. */
export async function runPayload(
  addr: string,
  path: string,
  size: number,
  port: number,
  fetchImpl: typeof fetch = (i, o) => fetch(i, o),
  baseUrl = ENGINE_URL,
): Promise<SentPayload> {
  const name = path.slice(path.lastIndexOf("/") + 1);
  if (isHelperName(name)) throw new RunRefused("helper");
  if (!isPayloadName(name) || size > RUN_MAX_BYTES) throw new RunRefused("not_payload");
  let bytes: Uint8Array<ArrayBuffer>;
  try {
    const res = await fetchImpl(downloadUrl(addr, path, baseUrl));
    if (!res.ok) throw new EngineError("http", `HTTP ${res.status}`, res.status, res.status === 404 ? "not_found" : undefined);
    bytes = new Uint8Array(await res.arrayBuffer());
  } catch (e) {
    if (e instanceof EngineError) throw e;
    throw new EngineError("unreachable", e instanceof Error ? e.message : String(e));
  }
  const problem = runProblem(bytes, size);
  if (problem) throw new RunRefused(problem);
  return sendPayloadBytes(addr, bytes, port, { fetchImpl: fetchImpl as never, baseUrl });
}
