import clsx from "clsx";
import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { Spinner } from "./Spinner";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  ref?: Ref<HTMLButtonElement>;
  variant?: ButtonVariant;
  /** sm: inline row actions; md: the default; lg: a screen's one big action. */
  size?: ButtonSize;
  /** Shows a spinner in place of the left icon and disables the button. */
  loading?: boolean;
  leftIcon?: ReactNode;
  rightIcon?: ReactNode;
}

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    "bg-[image:var(--accent-fill)] text-[var(--color-accent-contrast)] hover:brightness-110",
  secondary:
    "bg-[var(--color-surface-3)] text-[var(--color-text)] hover:bg-[var(--color-pill)]",
  ghost: "text-[var(--color-text)] hover:bg-[var(--color-surface-2)]",
  danger: "text-[var(--color-bad)] hover:bg-[var(--color-bad-soft)]",
};

const SIZES: Record<ButtonSize, string> = {
  sm: "min-h-8 gap-1.5 px-3 py-1 text-xs",
  md: "min-h-9 gap-2 px-4 py-1.5 text-sm",
  lg: "min-h-11 gap-2 px-6 py-2.5 text-sm",
};

const SPINNER: Record<ButtonSize, number> = { sm: 12, md: 14, lg: 16 };

/** The app's button. Four variants (primary for a screen's main action, secondary for the rest,
 *  ghost for quiet ones, danger for deletes) and three sizes. `loading` keeps the label and swaps
 *  the left icon for a spinner while the action runs. */
export function Button({
  variant = "secondary",
  size = "md",
  loading = false,
  leftIcon,
  rightIcon,
  className,
  type = "button",
  disabled,
  children,
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      className={clsx(
        "inline-flex items-center justify-center rounded-[var(--radius-control)] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        SIZES[size],
        VARIANTS[variant],
        className,
      )}
      {...rest}
    >
      {loading ? <Spinner size={SPINNER[size]} tone="inherit" /> : leftIcon}
      {children}
      {!loading && rightIcon}
    </button>
  );
}
