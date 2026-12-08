import clsx from "clsx";
import type { ButtonHTMLAttributes } from "react";

type Variant = "primary" | "secondary" | "ghost" | "danger";

const VARIANTS: Record<Variant, string> = {
  primary:
    "bg-[image:var(--accent-fill)] text-[var(--color-accent-contrast)] hover:brightness-110",
  secondary:
    "bg-[var(--color-surface-3)] text-[var(--color-text)] hover:bg-[var(--color-pill)]",
  ghost: "text-[var(--color-text)] hover:bg-[var(--color-surface-2)]",
  danger: "text-[var(--color-bad)] hover:bg-[var(--color-bad-soft)]",
};

export function Button({
  variant = "secondary",
  className,
  type = "button",
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      type={type}
      className={clsx(
        "inline-flex min-h-9 items-center justify-center gap-2 rounded-[var(--radius-control)] px-4 py-1.5 text-sm font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        VARIANTS[variant],
        className,
      )}
      {...rest}
    />
  );
}
