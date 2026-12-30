import { useEffect, useState } from "react";
import { getRunningApp } from "../../../api/engine";

/** How often the running game is asked about while the stream is on show. */
const POLL_MS = 5000;
/** And after a second look in a row without an answer (the helper is not running, the PS4 is away):
 *  one missed answer is none of that. */
const NO_ANSWER_MS = 30_000;

/** Tells `on` the title ID of the game that runs on `host`, or null: none, or a helper that does not
 *  tell which. Quiet: nobody asked for these looks, and with the helper off one every few seconds
 *  pushed everything else out of the app's log. Returns the end of it. */
export function followRunningGame(host: string, on: (title: string | null) => void): () => void {
  let live = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let missed = 0;
  const look = async () => {
    const app = await getRunningApp(host, { quiet: true }).catch(() => null);
    if (!live) return;
    missed = app ? 0 : missed + 1;
    on(app?.running ? (app.titleId ?? null) : null);
    // A helper that does not tell the title never will: asked once.
    if (app?.running && !app.titleId) return;
    timer = setTimeout(() => void look(), missed > 1 ? NO_ANSWER_MS : POLL_MS);
  };
  void look();
  return () => {
    live = false;
    clearTimeout(timer);
  };
}

/** The title ID of the game that runs on the streamed PS4, or null ({@link followRunningGame}). */
export function useRunningGame(host: string | null): string | null {
  const [title, setTitle] = useState<string | null>(null);
  useEffect(() => {
    setTitle(null);
    return host ? followRunningGame(host, setTitle) : undefined;
  }, [host]);
  return title;
}
