import { Loader2 } from "lucide-react";

export interface SpinnerProps {
  /** 12 inline with text, 16 in a control (default), 20 standalone, 32 in the middle of a screen. */
  size?: number;
  tone?: "muted" | "accent" | "inherit";
  className?: string;
}

const TONE_CLASS: Record<NonNullable<SpinnerProps["tone"]>, string> = {
  muted: "text-[var(--color-muted)]",
  accent: "text-[var(--color-accent)]",
  inherit: "",
};

/** The one loading spinner, so size and colour match everywhere. Decorative: the region around
 *  it says it is busy (`aria-busy`, or words next to it), so the icon is hidden from screen
 *  readers. */
export function Spinner({ size = 16, tone = "muted", className = "" }: SpinnerProps) {
  return <Loader2 size={size} aria-hidden="true" className={`animate-spin ${TONE_CLASS[tone]} ${className}`} />;
}
