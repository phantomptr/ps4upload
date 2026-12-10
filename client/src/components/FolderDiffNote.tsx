import { useEffect, useState } from "react";
import { diffFolder, type FolderDiff } from "../api/engine";
import { formatBytes } from "../lib/format";
import { localBaseName } from "../lib/ps4Path";
import { useTr } from "../state/lang";
import { Spinner } from "./Spinner";

/** How many files of a comparison are named. */
const SHOWN = 8;

/** A folder about to go over one on the PS4: how many of its files are new there, how many replace
 *  one that differs, and how many stay. A comparison that can't be made only says so: the upload
 *  does not need it. */
export function FolderDiffNote({ addr, src, dest }: { addr: string; src: string; dest: string }) {
  const tr = useTr();
  const [diff, setDiff] = useState<FolderDiff | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let gone = false;
    diffFolder(addr, src, dest, { quiet: true, timeoutMs: 30_000 }).then(
      (d) => !gone && setDiff(d),
      () => !gone && setFailed(true),
    );
    return () => {
      gone = true;
    };
  }, [addr, src, dest]);
  const changed = diff?.toSend.filter((f) => f.changed) ?? [];
  return (
    <section className="rounded-[var(--radius-field)] border border-[var(--color-border)] p-3 text-xs" data-testid="folder-diff">
      <h4 className="flex items-center gap-2 font-semibold">
        <span className="truncate" dir="auto">
          {`${tr("folder_diff_title")}: ${localBaseName(src)}`}
        </span>
        {!diff && !failed && <Spinner size={12} />}
      </h4>
      {failed && <p className="mt-1 text-[var(--color-muted)]">{tr("folder_diff_unavailable")}</p>}
      {diff && (
        <p className="mt-1 text-[var(--color-muted)]">
          {tr("folder_diff_counts", {
            added: diff.toSend.length - changed.length,
            changed: changed.length,
            same: diff.same,
            kept: diff.onlyOnPs4,
          })}
          {diff.truncated && " (…)"}
        </p>
      )}
      {changed.length > 0 && (
        <ul className="mt-1 max-h-28 overflow-y-auto font-mono text-[var(--color-muted)]" dir="ltr">
          {changed.slice(0, SHOWN).map((f) => (
            <li key={f.path} className="break-all">
              {f.path} · {formatBytes(f.size)}
            </li>
          ))}
          {changed.length > SHOWN && <li>… +{changed.length - SHOWN}</li>}
        </ul>
      )}
    </section>
  );
}
