import { History } from "lucide-react";
import type { CutOffRestore } from "../api/engine";
import { formatDate } from "../lib/formatDate";
import { useLangStore, useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";

/** Saves a restore was cut off in, which may not load on the PS4 now: whose they are, where the
 *  ones from before are, and the way to them. */
export function CutOffNotice({
  items,
  nameOf,
  userName,
  ps4Of,
  onVersions,
}: {
  items: readonly CutOffRestore[];
  nameOf: (titleId: string) => string;
  /** A user folder as the person knows it. */
  userName: (folder: string) => string;
  /** The PS4 it was on, "" for the one on show. */
  ps4Of: (item: CutOffRestore) => string;
  /** The game's backups, the one from before the restore among them. */
  onVersions: (titleId: string) => void;
}) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  if (items.length === 0) return null;
  return (
    <Callout tone="warn" className="mb-4" title={tr("saves_cut_off_title")}>
      <p>{tr("saves_cut_off_body", { versions: tr("versions_open"), restore: tr("versions_restore") })}</p>
      <ul className="mt-2 flex flex-col gap-2" data-testid="saves-cut-off">
        {items.map((c) => (
          <li key={`${c.console} ${c.titleId} ${c.user} ${c.save}`} className="flex flex-wrap items-center justify-between gap-2">
            <div className="min-w-0 flex-1">
              <p className="font-medium" dir="auto">
                {[nameOf(c.titleId), userName(c.user), c.save, ps4Of(c), c.atMs ? formatDate(c.atMs, "datetime", lang) : ""].filter(Boolean).join(" · ")}
              </p>
              <p className="break-all text-xs">{tr("saves_restore_kept", { folder: c.safetyBackup })}</p>
            </div>
            <Button size="sm" onClick={() => onVersions(c.titleId)} title={tr("versions_open_hint")}>
              <History className="h-4 w-4" aria-hidden />
              {tr("versions_open")}
            </Button>
          </li>
        ))}
      </ul>
    </Callout>
  );
}
