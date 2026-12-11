import { useCallback, useEffect, useState } from "react";
import { listGames } from "../../api/engine";
import { useConsoleStatusStore } from "../../state/consoleStatus";

/** What another saved PS4 has of a game, and when that was read. */
export interface OnConsole {
  /** Its version; null when it is not on that PS4. */
  version: string | null;
  at: number;
}

/** A game on the saved PS4s in `addrs`: read once for each one whose helper answers, and again
 *  with `read`. */
export function useOnConsoles(titleId: string, addrs: readonly string[]): { known: Record<string, OnConsole>; read: (addr: string, refresh?: boolean) => Promise<void> } {
  const [known, setKnown] = useState<Record<string, OnConsole>>({});
  const read = useCallback(
    async (addr: string, refresh = false) => {
      const g = (await listGames(addr, refresh, { quiet: true })).find((x) => x.titleId === titleId);
      setKnown((k) => ({ ...k, [addr]: { version: g ? g.version : null, at: Date.now() } }));
    },
    [titleId],
  );
  const up = useConsoleStatusStore((s) => addrs.filter((a) => s.byAddr[a]?.light === "up").join(" "));
  useEffect(() => {
    for (const a of up.split(" ").filter(Boolean)) void read(a).catch(() => undefined);
  }, [up, read]);
  return { known, read };
}
