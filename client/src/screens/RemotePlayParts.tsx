// Pieces of the Play screen (screens/RemotePlay.tsx): a state that could not be read, and the last
// tries at pairing.

import { useEffect, useState } from "react";
import { ErrorCard } from "../components/ErrorCard";
import { rpPairAttempts, type RpPairAttempt } from "../api/remotePlay";
import { formatDate } from "../lib/formatDate";
import { useTr } from "../state/lang";

/** Remote Play's state could not be read: why, and a Retry, so the screen is never stuck on the
 *  error alone. */
export function StatusFailed({ error, retrying, onRetry }: { error: string; retrying: boolean; onRetry: () => void }) {
  return <ErrorCard words={error} onRetry={onRetry} retrying={retrying} />;
}

/** The last pairing tries since the engine started (never a PIN or a key). */
export function PairAttempts({ addr, refresh }: { addr: string; refresh: number }) {
  const tr = useTr();
  const [list, setList] = useState<RpPairAttempt[]>([]);
  useEffect(() => {
    let live = true;
    rpPairAttempts()
      .then((a) => {
        if (live) setList(a.filter((x) => x.addr === addr));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [addr, refresh]);
  if (list.length === 0) return null;
  return (
    <div className="text-sm" data-testid="rp-pair-attempts">
      <h3 className="mb-1 font-semibold">{tr("rp_attempts_title")}</h3>
      <ul className="flex flex-col gap-0.5">
        {list
          .slice()
          .reverse()
          .map((a, i) => (
            <li key={`${a.atMs}-${i}`} className={a.ok ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"}>
              <time dateTime={new Date(a.atMs).toISOString()}>{formatDate(a.atMs, "time")}</time>
              {" · "}
              {a.ok ? tr("rp_attempt_ok") : tr("rp_attempt_failed")}
              {!a.ok && a.reason && ` (${tr(`rp_attempt_${a.reason}`)})`}
              {a.code && (
                <span className="font-mono text-xs" dir="ltr">
                  {" "}
                  {a.code}
                </span>
              )}
            </li>
          ))}
      </ul>
    </div>
  );
}

