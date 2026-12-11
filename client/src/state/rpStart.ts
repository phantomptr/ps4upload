/**
 * Starting Remote Play from the Play Room ("Open room" starts the stream, then opens the room).
 * The stream's own screen does it, so the picture shows: it says how (`setRpStarter`); until one
 * does, its Start button is pressed for it, and with neither the engine starts the session alone.
 */
import { rpStart } from "../api/remotePlay";
import { safeGetItem } from "../lib/safeStorage";
import { QUALITIES } from "../screens/PlaySettings";

let starter: { addr: string; start: () => Promise<void> | void } | null = null;

/** The stream's screen of the PS4 at `addr` starts its stream with `start`. Returns the undo. */
export function setRpStarter(addr: string, start: () => Promise<void> | void): () => void {
  const mine = { addr, start };
  starter = mine;
  return () => {
    if (starter === mine) starter = null;
  };
}

export async function startRemotePlay(addr: string): Promise<void> {
  if (starter?.addr === addr) return starter.start();
  const button = document.querySelector<HTMLButtonElement>('[data-testid="rp-start"]');
  if (button) return button.click();
  const saved = safeGetItem("ps4upload.rp.quality.v1");
  await rpStart(addr, (QUALITIES.find((q) => q.id === saved) ?? QUALITIES[0]).q);
}
