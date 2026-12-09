import type { ComponentType, ReactNode } from "react";
import { X } from "lucide-react";

/** One action of the selection bar. */
export interface SelectionAction {
  label: string;
  icon: ComponentType<{ className?: string; "aria-hidden"?: boolean }>;
  onClick: () => void;
  disabled?: boolean;
  danger?: boolean;
}

const ACTION =
  "flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-1 hover:bg-[var(--color-surface-2)] disabled:opacity-50";

/**
 * The bar over the Files list while rows are selected: "N selected", what can be done with them,
 * and a button to clear the selection. On a computer or tablet it sits over the list; on a phone
 * (narrow window) it takes the bottom navigation's place, as a bar of icon-and-word buttons.
 */
export function SelectionBar({
  countLabel,
  clearLabel,
  onClear,
  actions,
  barLabel,
}: {
  countLabel: string;
  clearLabel: string;
  onClear: () => void;
  actions: SelectionAction[];
  /** The bar's name for screen readers. */
  barLabel: string;
}) {
  return (
    <>
      <div
        role="toolbar"
        aria-label={barLabel}
        data-testid="files-selection-bar"
        className="flex items-center gap-2 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] p-2 text-xs max-md:hidden"
      >
        <span className="shrink-0 whitespace-nowrap font-medium" aria-live="polite">
          {countLabel}
        </span>
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
          {actions.map((a) => (
            <button
              key={a.label}
              type="button"
              onClick={a.onClick}
              disabled={a.disabled}
              className={a.danger ? `${ACTION} text-[var(--color-bad)]` : ACTION}
            >
              <a.icon className="h-3.5 w-3.5" aria-hidden />
              {a.label}
            </button>
          ))}
        </div>
        <ClearButton label={clearLabel} onClear={onClear} />
      </div>
      <PhoneBar>
        <div className="flex items-center justify-between gap-2 px-3 pt-2 text-xs">
          <span className="font-medium">{countLabel}</span>
          <ClearButton label={clearLabel} onClear={onClear} />
        </div>
        <div className="flex items-stretch overflow-x-auto px-1 pb-1">
          {actions.map((a) => (
            <button
              key={a.label}
              type="button"
              onClick={a.onClick}
              disabled={a.disabled}
              className={`flex min-h-12 min-w-16 flex-1 flex-col items-center justify-center gap-0.5 rounded-xl px-2 text-[11px] hover:bg-[var(--color-surface-2)] disabled:opacity-40 ${a.danger ? "text-[var(--color-bad)]" : ""}`}
            >
              <a.icon className="h-5 w-5" aria-hidden />
              {a.label}
            </button>
          ))}
        </div>
      </PhoneBar>
    </>
  );
}

/** A bar over the bottom navigation, on a narrow window only. */
export function PhoneBar({ children }: { children: ReactNode }) {
  return (
    <div
      data-testid="files-phone-bar"
      className="glass-bar fixed inset-x-3 bottom-[calc(0.75rem+var(--safe-bottom))] z-30 rounded-[1.5rem] border border-[var(--glass-edge)] bg-[var(--color-surface)] shadow-[var(--shadow-2)] md:hidden"
    >
      {children}
    </div>
  );
}

function ClearButton({ label, onClear }: { label: string; onClear: () => void }) {
  return (
    <button
      type="button"
      onClick={onClear}
      aria-label={label}
      title={label}
      className="ms-auto shrink-0 rounded-full border border-[var(--color-border)] bg-[var(--color-surface)] p-1.5 hover:bg-[var(--color-surface-2)]"
    >
      <X className="h-3.5 w-3.5" aria-hidden />
    </button>
  );
}
