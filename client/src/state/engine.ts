// The engine the Play Together and Rooms code talks to: the one the rest of the app uses
// (api/engine.ts ENGINE_URL; the page's own engine when the engine serves the page).
import { ENGINE_URL } from "../api/engine";

export function getEngineUrl(): string {
  return ENGINE_URL;
}
