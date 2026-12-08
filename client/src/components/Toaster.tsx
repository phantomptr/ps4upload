import { Link } from "react-router";
import { CheckCircle2, X, XCircle } from "lucide-react";
import { useTr } from "../state/lang";
import { useToasts, type Toast } from "../state/toasts";

/** The job messages: bottom-right on a desktop, at the top on a phone. */
export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  if (toasts.length === 0) return null;
  return (
    <div className="pointer-events-none fixed inset-x-3 top-[calc(0.75rem+var(--safe-top))] z-50 flex flex-col gap-2 md:inset-x-auto md:top-auto md:end-5 md:bottom-5 md:w-96">
      {toasts.map((t) => (
        <ToastItem key={t.id} toast={t} />
      ))}
    </div>
  );
}

function ToastItem({ toast }: { toast: Toast }) {
  const tr = useTr();
  const dismiss = useToasts((s) => s.dismiss);
  const good = toast.tone === "good";
  const Icon = good ? CheckCircle2 : XCircle;
  const what = toast.kind ? tr(`activity_kind_${toast.kind}`) : "";
  const title = toast.text ?? tr(good ? "toast_job_done" : "toast_job_failed", { what });
  const error = toast.errorKey ? tr(toast.errorKey) : toast.error;
  return (
    <div
      role={good ? "status" : "alert"}
      className="surface-panel surface-float pointer-events-auto flex items-start gap-3 p-3 shadow-[var(--shadow-2)]"
    >
      <Icon
        className={good ? "mt-0.5 h-5 w-5 shrink-0 text-[var(--color-good)]" : "mt-0.5 h-5 w-5 shrink-0 text-[var(--color-bad)]"}
        aria-hidden
      />
      <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        <p className="text-sm font-medium">{title}</p>
        {toast.label && (
          <p className="truncate text-xs text-[var(--color-muted)]" dir="auto" title={toast.label}>
            {toast.label}
          </p>
        )}
        {!good && error && <p className="mt-1 line-clamp-2 text-xs text-[var(--color-bad)]">{error}</p>}
        {toast.kind && (
          <Link
            to="/activity"
            onClick={() => dismiss(toast.id)}
            className="mt-1 inline-flex text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
          >
            {tr("open_activity")}
          </Link>
        )}
      </div>
      <button
        type="button"
        onClick={() => dismiss(toast.id)}
        aria-label={tr("dismiss")}
        className="shrink-0 rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
      >
        <X className="h-4 w-4" aria-hidden />
      </button>
    </div>
  );
}
