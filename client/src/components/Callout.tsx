import clsx from "clsx";
import type { ReactNode } from "react";
import { AlertCircle, AlertTriangle, CheckCircle, Info, X } from "lucide-react";
import { useTr } from "../state/lang";

export type CalloutTone = "error" | "warn" | "success" | "info";

export interface CalloutProps {
  tone: CalloutTone;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  /** Adds an × that clears the banner. */
  onDismiss?: () => void;
  className?: string;
}

const TONES: Record<CalloutTone, { color: string; soft: string; Icon: typeof Info }> = {
  error: { color: "var(--color-bad)", soft: "var(--color-bad-soft)", Icon: AlertCircle },
  warn: { color: "var(--color-warn)", soft: "var(--color-warn-soft)", Icon: AlertTriangle },
  success: { color: "var(--color-good)", soft: "var(--color-good-soft)", Icon: CheckCircle },
  info: { color: "var(--color-accent)", soft: "var(--color-accent-soft)", Icon: Info },
};

/**
 * An inline banner in four tones. `error` is announced at once (role="alert"); the others wait
 * their turn (role="status"). The body keeps line breaks, so an errorText() sentence shows its
 * details line under it.
 */
export function Callout({ tone, title, children, action, onDismiss, className }: CalloutProps) {
  const tr = useTr();
  const { color, soft, Icon } = TONES[tone];
  const isAlert = tone === "error";
  return (
    <div
      role={isAlert ? "alert" : "status"}
      aria-live={isAlert ? "assertive" : "polite"}
      data-tone={tone}
      className={clsx(
        "flex items-start gap-3 rounded-[var(--radius-card)] border px-4 py-3 text-sm text-[var(--color-text)]",
        className,
      )}
      style={{
        borderColor: `color-mix(in srgb, ${color} 34%, transparent)`,
        backgroundColor: "var(--color-surface-raised)",
        backgroundImage: `linear-gradient(${soft}, ${soft})`,
      }}
    >
      <span
        className="grid h-6 w-6 shrink-0 place-items-center rounded-full"
        style={{ backgroundColor: soft, color }}
        aria-hidden="true"
      >
        <Icon size={14} />
      </span>
      <div className="min-w-0 flex-1 pt-0.5">
        <div className="whitespace-pre-line break-words font-semibold">{title}</div>
        {children && (
          <div className="mt-1 whitespace-pre-line break-words text-xs leading-relaxed text-[var(--color-muted)]">
            {children}
          </div>
        )}
        {action && <div className="mt-2">{action}</div>}
      </div>
      {onDismiss && (
        <button
          type="button"
          onClick={onDismiss}
          aria-label={tr("dismiss")}
          className="grid h-7 w-7 shrink-0 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
        >
          <X size={14} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
