import { useCallback, useEffect, useState } from "react";
import { History, Trash2 } from "lucide-react";
import { clearInstallHistory, listInstallHistory, type InstallRun, type PackageType } from "../api/engine";
import { explainReason, plainText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { formatDate } from "../lib/formatDate";
import { packageKindKey } from "../lib/install";
import { localBaseName } from "../lib/ps4Path";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { ErrorCard } from "./ErrorCard";

/** How often it is read again while the engine still checks an install. */
const CHECK_MS = 5000;

/** The installs to list: the ones that ended, and one that is all on the PS4 and being checked
 *  (the list above already says it is done). */
export function historyRows(runs: readonly InstallRun[]): InstallRun[] {
  return runs.filter((r) => r.state !== "running" || r.phase === "verify");
}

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
  const [error, setError] = useState<unknown>(null);
  const { confirm, dialog } = useConfirm();
  // An install that ended here: read again.
  const ended = useInstallQueue((s) => s.items.filter((i) => i.state === "done" || i.state === "failed").length);
  const load = useCallback(() => {
    let gone = false;
    listInstallHistory(addr, { quiet: true }).then(
      (r) => !gone && setRuns(r),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  useEffect(() => load(), [load, ended]);
  const rows = historyRows(runs);
  // The check can take a minute or two after the list above says done.
  useEffect(() => {
    if (!runs.some((r) => r.state === "running")) return;
    const t = setInterval(load, CHECK_MS);
    return () => clearInterval(t);
  }, [runs, load]);
  const endedCount = rows.filter((r) => r.state !== "running").length;
  const clear = async () => {
    const yes = await confirm({
      title: tr("activity_clear_title"),
      message: tr("activity_clear_confirm", { count: endedCount }),
      confirmLabel: tr("activity_clear"),
      destructive: true,
    });
    if (!yes) return;
    setError(null);
    try {
      await clearInstallHistory(addr);
      load();
    } catch (e) {
      setError(e ?? new Error("failed"));
    }
  };
  if (rows.length === 0) return dialog;
  return (
    <Card
      title={tr("install_history_title")}
      icon={History}
      actions={
        <Button variant="ghost" size="sm" onClick={() => void clear()} disabled={endedCount === 0} data-testid="install-history-clear">
          <Trash2 className="h-4 w-4" aria-hidden />
          {tr("activity_clear")}
        </Button>
      }
    >
      {dialog}
      {error !== null && <ErrorCard error={error} onDismiss={() => setError(null)} />}
      <ul className="flex max-h-96 flex-col divide-y divide-[var(--color-border)] overflow-y-auto" data-testid="install-history">
        {rows.map((r) => {
          const kind = packageKindKey(r.type as PackageType, r.patch);
          const facts = [kind && tr(kind), r.size > 0 ? formatBytes(r.size) : "", formatDate(r.endedAt || r.startedAt, "datetime", lang)];
          return (
            <li key={r.id} className="flex flex-col gap-0.5 py-2 text-sm">
              <span className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="min-w-0 truncate font-medium" dir="auto" title={r.src}>
                  {nameOf(r)}
                </span>
                <span className={`text-xs ${r.state === "done" ? "text-[var(--color-good)]" : r.state === "failed" ? "text-[var(--color-bad)]" : "text-[var(--color-muted)]"}`}>
                  {tr(r.state === "done" ? "install_state_done" : r.state === "failed" ? "install_state_failed" : "checking")}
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
