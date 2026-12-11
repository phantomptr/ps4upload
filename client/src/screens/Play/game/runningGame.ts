import { useEffect, useState } from "react";
import { getRunningApp } from "../../../api/engine";

/** How often the running game is asked about while the stream is on show. */
const POLL_MS = 5000;

/** The title ID of the game that runs on the streamed PS4, or null: none, or a helper that does
 *  not tell which. */
export function useRunningGame(host: string | null): string | null {
  const [title, setTitle] = useState<string | null>(null);
  useEffect(() => {
    setTitle(null);
    if (!host) return;
    let live = true;
    let timer = 0;
    const look = async () => {
      const app = await getRunningApp(host).catch(() => null);
      if (!live) return;
      setTitle(app?.running ? (app.titleId ?? null) : null);
      // A helper that does not tell the title never will: asked once.
      if (!app || !app.running || app.titleId) timer = window.setTimeout(() => void look(), POLL_MS);
    };
    void look();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [host]);
  return title;
}
