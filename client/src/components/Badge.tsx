import clsx from "clsx";
import type { CSSProperties, ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

/** `muted` is `neutral` by another name (lib/library's BadgeTone uses it). */
export type BadgeTone = "neutral" | "muted" | "accent" | "good" | "warn" | "bad";

export interface BadgeProps {
  children: ReactNode;
  tone?: BadgeTone;
  size?: "sm" | "md";
  /** soft: tinted (default); solid: filled, for the one thing that must stand out; outline: dense rows. */
  variant?: "soft" | "solid" | "outline";
  /** A small dot before the words (online, running). */
  dot?: boolean;
  icon?: LucideIcon;
  className?: string;
  title?: string;
}

const TONE_COLOR: Record<BadgeTone, string> = {
  neutral: "var(--color-muted)",
  muted: "var(--color-muted)",
  accent: "var(--color-accent-bright)",
  good: "var(--color-good)",
  warn: "var(--color-warn)",
  bad: "var(--color-bad)",
};

/** A short status pill: "Installed", "Update available", "2 copies". Not a button. */
export function Badge({
  children,
  tone = "neutral",
  size = "md",
  variant = "soft",
  dot = false,
  icon: Icon,
  className,
  title,
}: BadgeProps) {
  const color = TONE_COLOR[tone];
  const style: CSSProperties =
    variant === "soft"
      ? { color, background: `color-mix(in srgb, ${color} 14%, transparent)` }
      : variant === "solid"
        ? { color: "var(--color-accent-contrast)", background: color }
        : { color, border: `1px solid ${color}` };
  return (
    <span
      title={title}
      data-tone={tone}
      className={clsx(
        "inline-flex items-center gap-1 whitespace-nowrap rounded-full font-medium",
        size === "md" ? "px-2 py-0.5 text-xs" : "px-1.5 py-0.5 text-[0.625rem] leading-tight",
        className,
      )}
      style={style}
    >
      {dot && (
        <span
          aria-hidden="true"
          className="inline-block h-1.5 w-1.5 rounded-full"
          style={{ background: variant === "solid" ? "currentColor" : color }}
        />
      )}
      {Icon && <Icon size={size === "md" ? 12 : 10} aria-hidden="true" />}
      {children}
    </span>
  );
}
