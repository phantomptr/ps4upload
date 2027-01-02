import { Link } from "react-router";
import { AlertTriangle, CheckCircle2, Info, X, XCircle, type LucideIcon } from "lucide-react";
import { useTr } from "../state/lang";
import { shownToasts, useToasts, type Toast, type ToastTone } from "../state/toasts";

const TONES: Record<ToastTone, { color: string; Icon: LucideIcon; role: "status" | "alert" }> = {
  info: { color: "var(--color-accent)", Icon: Info, role: "status" },
  success: { color: "var(--color-good)", Icon: CheckCircle2, role: "status" },
  warn: { color: "var(--color-warn)", Icon: AlertTriangle, role: "alert" },
  critical: { color: "var(--color-bad)", Icon: XCircle, role: "alert" },
};

/** The messages: bottom-right on a desktop, at the top on a phone, also over the slides of Play my
 *  year. At most three show; newer ones wait their turn (state/toasts.ts). */
export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  if (toasts.length === 0) return null;
  return (
    <div
      data-testid="toaster"
      className="pointer-events-none fixed inset-x-3 top-[calc(0.75rem+var(--safe-top))] z-[70] flex flex-col gap-2 md:inset-x-auto md:top-auto md:end-5 md:bottom-5 md:w-96"
    >
      {shownToasts(toasts).map((t) => (
        <ToastItem key={t.id} toast={t} />
      ))}
    </div>
  );
}

function ToastItem({ toast }: { toast: Toast }) {
  const tr = useTr();
  const dismiss = useToasts((s) => s.dismiss);
  const { color, Icon, role } = TONES[toast.tone];
  const good = toast.tone === "success" || toast.tone === "info";
  const what = toast.kind ? tr(`activity_kind_${toast.kind}`) : "";
  const title = toast.text ?? tr(good ? "toast_job_done" : "toast_job_failed", { what }) + (toast.count ? ` (${toast.count})` : "");
  const error = toast.errorKey ? tr(toast.errorKey) : toast.error;
  return (
    <div
      role={role}
      data-testid="toast"
      data-tone={toast.tone}
      className="surface-panel surface-float pointer-events-auto flex items-start gap-3 p-3 shadow-[var(--shadow-2)]"
      style={{ borderColor: `color-mix(in srgb, ${color} 45%, transparent)` }}
    >
      <Icon className="mt-0.5 h-5 w-5 shrink-0" style={{ color }} aria-hidden />
      <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        <p className="text-sm font-medium">{title}</p>
        {toast.label && (
          <p className="truncate text-xs text-[var(--color-muted)]" dir="auto" title={toast.label}>
            {toast.label}
          </p>
        )}
        {!good && error && <p className="mt-1 line-clamp-2 text-xs text-[var(--color-bad)]">{error}</p>}
        {toast.action && (
          <button
            type="button"
            onClick={() => {
              toast.action?.onClick();
              dismiss(toast.id);
            }}
            className="mt-1 inline-flex text-xs font-medium underline-offset-2 hover:underline"
            style={{ color }}
          >
            {toast.action.label}
          </button>
        )}
        {toast.kind && (
          <Link
            to="/tasks"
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
