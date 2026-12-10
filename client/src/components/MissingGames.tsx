import { useState } from "react";
import { Loader2, SearchCheck } from "lucide-react";
import { findMissingGames, type MissingGame } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { ErrorCard } from "./ErrorCard";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";

/** Installed games the home screen does not list (after Rebuild Database): a read-only report. */
export function MissingGames({ addr }: { addr: string }) {
  const tr = useTr();
  const [list, setList] = useState<MissingGame[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const check = async () => {
    setBusy(true);
    setError(null);
    try {
      setList(await findMissingGames(addr));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card
      title={tr("missing_title")}
      actions={
        <Button onClick={() => void check()} disabled={busy}>
          {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <SearchCheck className="h-4 w-4" aria-hidden />}
          {tr("missing_check")}
        </Button>
      }
    >
      <div className="flex flex-col gap-2 text-sm">
        <p className="text-[var(--color-muted)]">{tr("missing_hint")}</p>
        {error && (
          <ErrorCard words={error} onRetry={() => void check()} retrying={busy} />
        )}
        {list && list.length === 0 && <p className="text-[var(--color-good)]">{tr("missing_none")}</p>}
        {list && list.length > 0 && (
          <>
            <p>{tr("missing_found", { n: list.length })}</p>
            <ul className="flex flex-wrap gap-2" dir="ltr">
              {list.map((g) => (
                <li
                  key={`${g.location}-${g.titleId}`}
                  className="rounded-[var(--radius-control)] bg-[var(--color-surface-3)] px-2 py-1 font-mono text-xs"
                >
                  {g.titleId}
                </li>
              ))}
            </ul>
            <p className="text-[var(--color-muted)]">{tr("missing_fix")}</p>
          </>
        )}
      </div>
    </Card>
  );
}
