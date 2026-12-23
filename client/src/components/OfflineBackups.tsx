import { useEffect, useState } from "react";
import { History } from "lucide-react";
import { listSaveBackups, type SaveVersion } from "../api/engine";
import { stampToDate } from "../lib/autoBackup";
import { formatDate } from "../lib/formatDate";
import { backedUpGames } from "../lib/saves";
import { useLangStore, useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { VersionsDialog } from "./VersionsDialog";

/** The save backups on this computer that no row of the PS4's own saves leads to: every game's while
 *  no PS4 answers, and with one that does (`onPs4`: the games it has saves of) those of the games it
 *  has none of. They went away at the moment the PS4 connected, right after "connect the PS4 to put
 *  one back". Putting one back needs a save of the game there; the card says how. Nothing shows when
 *  there are none. `only`: one game's, on its page. */
export function OfflineBackups({ only, onPs4, nameOf = (id) => id }: { only?: string; onPs4?: readonly string[]; nameOf?: (titleId: string) => string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [backups, setBackups] = useState<SaveVersion[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    let gone = false;
    listSaveBackups(only, { quiet: true }).then(
      (r) => {
        if (!gone) setBackups(r.backups);
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [again, only]);
  const games = backedUpGames(backups).filter((g) => (!only || g.titleId === only) && !onPs4?.includes(g.titleId));
  if (games.length === 0) return null;
  return (
    <Card title={onPs4 ? tr("saves_missing_title", { n: games.length }, `Backed up, not on this PS4 (${games.length})`) : tr("saves_offline_title", { n: games.length })}>
      {onPs4 && (
        <p className="mb-2 text-sm text-[var(--color-muted)]">
          {tr("saves_missing_hint", undefined, "To put one back, start the game on the PS4 and save once. It then shows in the list above, with its Restore button.")}
        </p>
      )}
      <ul className="flex flex-col divide-y divide-[var(--color-border)]" data-testid={onPs4 ? "saves-missing" : "saves-offline"}>
        {games.map((g) => {
          const at = stampToDate(g.newest.created);
          const name = nameOf(g.titleId);
          return (
            <li key={g.titleId} className="flex flex-wrap items-center justify-between gap-2 py-3 text-sm">
              <div className="min-w-0">
                <p className={name === g.titleId ? "font-mono font-medium" : "font-medium"} dir={name === g.titleId ? "ltr" : "auto"}>
                  {name}
                </p>
                <p className="text-xs text-[var(--color-muted)]">{at ? formatDate(at, "datetime", lang) : g.newest.created}</p>
              </div>
              <Button onClick={() => setOpen(g.titleId)} title={tr("versions_open_hint")}>
                <History className="h-4 w-4" aria-hidden />
                {tr("versions_open")} ({g.count})
              </Button>
            </li>
          );
        })}
      </ul>
      {open && (
        <VersionsDialog
          titleId={open}
          name={nameOf(open)}
          onClose={() => {
            setOpen(null);
            setAgain((n) => n + 1);
          }}
        />
      )}
    </Card>
  );
}
