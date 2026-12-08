import { EngineError, engineErrorKey } from "../api/engine";

/** What went wrong in the user's words: our sentence for it, then the engine's own words when it
 *  sent some that add to ours (a plain failure or a bad request). */
export function errorText(tr: (key: string) => string, err: unknown): string {
  const key = engineErrorKey(err);
  const words = tr(key);
  if (err instanceof EngineError && err.kind === "http" && key === "err_request_failed" && err.message) {
    return `${words} (${err.message})`;
  }
  return words;
}

/** The engine said the helper isn't running or this PS4 isn't paired: Connection fixes both. */
export function needsConnection(err: unknown): boolean {
  return err instanceof EngineError && (err.reason === "helper_not_running" || err.reason === "not_paired");
}
