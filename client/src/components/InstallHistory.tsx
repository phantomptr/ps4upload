import { useCallback, useEffect, useState } from "react";
import { History } from "lucide-react";
import { listInstallHistory, type InstallRun, type PackageType } from "../api/engine";
import { explainReason, plainText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { formatDate } from "../lib/formatDate";
import { packageKindKey } from "../lib/install";
import { localBaseName } from "../lib/ps4Path";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { Card } from "./Card";

/** A package's name from where it came from: a file's, or a link's last part. */
function nameOf(r: InstallRun): string {
  const last = localBaseName(r.src.split(/[?#]/)[0]);
  try {
    return decodeURIComponent(last) || r.titleId || r.src;
  } catch {
    return last;
  }
}

/** What this engine installed on the PS4, newest first: kept after the list above is cleared, and
 *  the same in every app and browser that uses it. Nothing until there was one. */
export function InstallHistory({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [runs, setRuns] = useState<InstallRun[]>([]);
  // An install that ended here: read again.
  const ended = useInstallQueue((s) => s.items.filter((i) => i.state === "done" || i.state === "failed").length);
  const load = useCallback(() => {
    let gone = false;
    listInstallHistory(addr, { quiet: true }).then(
      (r) => !gone && setRuns(r.filter((x) => x.state !== "running")),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  useEffect(() => load(), [load, ended]);
  if (runs.length === 0) return null;
  return (
    <Card title={tr("install_history_title")} icon={History}>
      <ul className="flex max-h-96 flex-col divide-y divide-[var(--color-border)] overflow-y-auto" data-testid="install-history">
        {runs.map((r) => {
          const kind = packageKindKey(r.type as PackageType, r.patch);
          const facts = [kind && tr(kind), r.size > 0 ? formatBytes(r.size) : "", formatDate(r.endedAt || r.startedAt, "datetime", lang)];
          return (
            <li key={r.id} className="flex flex-col gap-0.5 py-2 text-sm">
              <span className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="min-w-0 truncate font-medium" dir="auto" title={r.src}>
                  {nameOf(r)}
                </span>
                <span className={r.state === "done" ? "text-xs text-[var(--color-good)]" : "text-xs text-[var(--color-bad)]"}>
                  {tr(r.state === "done" ? "install_state_done" : "install_state_failed")}
                </span>
              </span>
              <span className="text-xs text-[var(--color-muted)]">{facts.filter(Boolean).join(" · ")}</span>
              {r.state === "failed" && (r.error || r.reason) && (
                <span className="error-text text-xs text-[var(--color-muted)]">
                  {plainText(tr, explainReason(r.reason, r.error, r.ps4Code || undefined))}
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
