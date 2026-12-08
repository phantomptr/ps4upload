import { X } from "lucide-react";
import { formatBytes, percent } from "../lib/format";
import { cancelPreparing, usePickedFiles } from "../lib/pickedFiles";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

/** Phone app: a file picked there being copied into the app (how far, and a Stop button), or why
 *  a copy failed. Nothing on a computer. */
export function PickedFilesBar() {
  const tr = useTr();
  const preparing = usePickedFiles((s) => s.preparing);
  const problem = usePickedFiles((s) => s.problem);
  const dismiss = usePickedFiles((s) => s.dismiss);
  if (!preparing && !problem) return null;

  return (
    <div
      className="surface-panel fixed inset-x-3 z-30 flex flex-col gap-2 p-4 text-sm md:start-auto md:end-6 md:w-96"
      style={{ bottom: "calc(var(--float-bottom) + 0.75rem)" }}
    >
      {preparing ? (
        <div role="status" className="flex flex-col gap-2">
          <p className="font-medium">
            {tr("picked_preparing", { name: preparing.name || "…" })}
            {preparing.count > 1 && (
              <span className="text-[var(--color-muted)]">
                {" "}
                {tr("picked_count", { index: preparing.index, count: preparing.count })}
              </span>
            )}
          </p>
          <ProgressBar
            value={preparing.total > 0 ? percent(preparing.done, preparing.total) : null}
            label={tr("picked_preparing", { name: preparing.name || "…" })}
          />
          <div className="flex items-center justify-between gap-3">
            <span className="text-xs text-[var(--color-muted)]">
              {preparing.total > 0
                ? tr("picked_progress", { done: formatBytes(preparing.done), total: formatBytes(preparing.total) })
                : formatBytes(preparing.done)}
            </span>
            <Button onClick={() => void cancelPreparing()}>{tr("cancel")}</Button>
          </div>
        </div>
      ) : (
        problem && (
          <div role="alert" className="flex items-start justify-between gap-3 text-[var(--color-bad)]">
            <p>{tr(problem.key, { error: problem.error })}</p>
            <Button variant="ghost" onClick={dismiss} title={tr("dismiss")} aria-label={tr("dismiss")}>
              <X className="h-4 w-4" aria-hidden />
            </Button>
          </div>
        )
      )}
    </div>
  );
}
