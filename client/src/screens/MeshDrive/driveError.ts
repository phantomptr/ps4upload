import { EngineError } from "../../api/engine";
import { errorText } from "../../lib/errorText";
import type { Translator } from "../../state/lang";

/** Why a Mesh Drive call failed. What the engine itself turns down (a folder it cannot use, a
 *  drive that is gone) comes with its own sentence, which says more than the status does. */
export function driveErrorText(tr: Translator, e: unknown): string {
  if (e instanceof EngineError && e.status !== undefined && e.status >= 400 && e.status < 500 && e.message) return e.message;
  // One of the app's own sentences.
  if (e instanceof Error && !(e instanceof EngineError) && e.message) return e.message;
  return errorText(tr, e);
}
