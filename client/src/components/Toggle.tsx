import type { ReactNode } from "react";
import { haptic } from "../lib/haptics";

/** A switch with its label and a line saying what it does. */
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
    <label className={`flex items-center gap-3 text-sm has-[:disabled]:opacity-60 ${className}`}>
      <input
        type="checkbox"
        className="switch"
        checked={checked}
        disabled={disabled}
        data-testid={testId}
        onChange={(e) => {
          haptic("selection");
          onChange(e.target.checked);
        }}
      />
      <span>
        {label}
        {hint && <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{hint}</span>}
      </span>
    </label>
  );
}
