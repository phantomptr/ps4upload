/**
 * When Send helper finds nothing on port 9021 (the ELF loader): with GoldHEN, the ELF loader can
 * be started by sending it to GoldHEN's own loader on 9090, then the helper goes to 9021.
 *
 * A loader port is never probed here: a connect to it counts as a send. What tells that nothing
 * runs there is the failed send itself (the engine's 502 `loader_closed`).
 */
import { EngineError, type PayloadSource } from "../api/engine";
import { ELF_LOADER_PORT, GOLDHEN_PORT } from "./payloads";

/** The payload catalog's ELF loader (engine payload_catalog.rs). */
export const ELF_LOADER_ID = "elfldr";

/** How long the PS4 gets to start the ELF loader before the helper is sent to it. */
export const LOADER_START_WAIT_MS = 5000;

/** The engine said nothing took the connection on the loader's port: nothing was sent. */
export function isLoaderClosed(e: unknown): boolean {
  return e instanceof EngineError && e.reason === "loader_closed";
}

/** Whether a failed helper send to `port` should show how to start the ELF loader. */
export function showLoaderHelp(e: unknown, port: number): boolean {
  return port === ELF_LOADER_PORT && isLoaderClosed(e);
}

export interface LoaderStartDeps {
  /** The payload sources (Payloads), to find an ELF loader downloaded before. */
  sources: () => Promise<PayloadSource[]>;
  /** Downloads the newest release of a catalog entry. */
  download: (id: string) => Promise<PayloadSource>;
  /** Sends a file on the engine's computer to the PS4's loader on `port`. */
  send: (addr: string, path: string, port: number) => Promise<unknown>;
  wait: (ms: number) => Promise<void>;
}

export type LoaderStep = "download" | "send" | "wait";

/** The ELF loader's file: the copy downloaded before when there is one, else the newest release. */
export async function elfLoaderFile(deps: Pick<LoaderStartDeps, "sources" | "download">, onStep?: (s: LoaderStep) => void): Promise<string> {
  const kept = await deps.sources().then(
    (list) => list.find((s) => s.id === ELF_LOADER_ID)?.current?.path ?? "",
    () => "",
  );
  if (kept) return kept;
  onStep?.("download");
  const got = await deps.download(ELF_LOADER_ID);
  if (!got.current?.path) throw new EngineError("bad_response", "the ELF loader's download has no file");
  return got.current.path;
}

/** Starts the ELF loader through GoldHEN: its file to port 9090, then a few seconds for the PS4 to
 *  start it. Throws as the download or the send does. */
export async function startElfLoader(addr: string, deps: LoaderStartDeps, onStep?: (s: LoaderStep) => void): Promise<void> {
  const path = await elfLoaderFile(deps, onStep);
  onStep?.("send");
  await deps.send(addr, path, GOLDHEN_PORT);
  onStep?.("wait");
  await deps.wait(LOADER_START_WAIT_MS);
}
