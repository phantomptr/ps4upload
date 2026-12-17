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

/** The save backups on this computer while no PS4 answers: every game, its versions and when each
 *  was made. Putting one back needs the PS4. Nothing shows when there are none. */
export function OfflineBackups() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [backups, setBackups] = useState<SaveVersion[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    let gone = false;
    listSaveBackups(undefined, { quiet: true }).then(
      (r) => {
        if (!gone) setBackups(r.backups);
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [again]);
  const games = backedUpGames(backups);
  if (games.length === 0) return null;
  return (
    <Card title={tr("saves_offline_title", { n: games.length })}>
      <ul className="flex flex-col divide-y divide-[var(--color-border)]" data-testid="saves-offline">
        {games.map((g) => {
          const at = stampToDate(g.newest.created);
          return (
            <li key={g.titleId} className="flex flex-wrap items-center justify-between gap-2 py-3 text-sm">
              <div className="min-w-0">
                <p className="font-mono font-medium" dir="ltr">
                  {g.titleId}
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
          name={open}
          onClose={() => {
            setOpen(null);
            setAgain((n) => n + 1);
          }}
        />
      )}
    </Card>
  );
}
