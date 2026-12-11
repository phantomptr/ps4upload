import type { ReactNode } from "react";

/** A checkbox with its label and a line saying what it does. */
export function Toggle({
  checked,
  onChange,
  label,
  hint,
  disabled,
  testId,
  className = "",
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
  testId?: string;
  className?: string;
}) {
  return (
    <label className={`flex items-start gap-3 text-sm has-[:disabled]:opacity-60 ${className}`}>
      <input
        type="checkbox"
        className="mt-0.5 h-4 w-4 shrink-0 accent-[var(--color-accent)]"
        checked={checked}
        disabled={disabled}
        data-testid={testId}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span>
        {label}
        {hint && <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{hint}</span>}
      </span>
    </label>
  );
}
