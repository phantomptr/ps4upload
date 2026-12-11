// Where each of a console's paired users stands on it, for Play's "Play as": read once from the
// PS4 when the page shows the console, never while a stream runs.

import { useEffect, useMemo, useState } from "react";

import { rpSignedIn, type RpSignedIn, type RpUser } from "../../api/remotePlay";
import { rpUserPlaces, type RpUserPlace } from "../../lib/rpUsers";

const NONE = new Map<string, RpUserPlace>();

/** Each paired user's place (lib/rpUsers.ts rpUserPlaces), by pairing id. Empty until read and
 *  while `enabled` is false. A helper that can't be reached leaves every place unknown. */
export function useRpUserPlaces(addr: string, users: readonly RpUser[], enabled: boolean): Map<string, RpUserPlace> {
  const [read, setRead] = useState<{ addr: string; r: RpSignedIn | null } | null>(null);
  const any = users.length > 0;
  useEffect(() => {
    if (!enabled || !any) return;
    let live = true;
    void rpSignedIn(addr, { quiet: true })
      .catch(() => null)
      .then((r) => {
        if (live) setRead({ addr, r });
      });
    return () => {
      live = false;
    };
  }, [enabled, addr, any]);
  return useMemo(() => (read && read.addr === addr ? rpUserPlaces(users, read.r) : NONE), [read, addr, users]);
}
