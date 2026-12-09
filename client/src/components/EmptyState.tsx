import clsx from "clsx";
import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

export interface EmptyStateProps {
  /** An icon on a soft disc above the title. */
  icon?: LucideIcon;
  /** Richer art in place of the icon (a picture). */
  hero?: ReactNode;
  title?: string;
  /** What to do about it ("Add a folder to see your games here."). */
  body?: ReactNode;
  /** compact: a card in a list's place (default); hero: a taller card for a whole screen. */
  size?: "compact" | "hero";
  /** Fill the area (at least 55% of the window's height) and centre. `hero` implies it. */
  fill?: boolean;
  /** One action (a Button). More than one belongs in an OverflowMenu. */
  action?: ReactNode;
  /** status (default) waits its turn; alert interrupts, for an empty caused by a failure. */
  role?: "status" | "alert";
  /** h3 inside a card (default); h2 for a screen's own empty. */
  headingTag?: "h2" | "h3";
}

/** "Nothing here yet": a screen or list that loaded fine and has nothing to show. A failure is an
 *  ErrorCard instead, and still loading is a Spinner. */
export function EmptyState({
  icon: Icon,
  hero,
  title,
  body,
  size = "compact",
  fill = false,
  action,
  role = "status",
  headingTag: Heading = "h3",
}: EmptyStateProps) {
  const big = size === "hero" || fill;
  const art =
    hero ??
    (Icon ? (
      <span
        aria-hidden
        className={clsx(
          "mx-auto grid place-items-center rounded-full bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]",
          big ? "mb-5 h-16 w-16" : "mb-3 h-11 w-11",
        )}
      >
        <Icon size={big ? 26 : 18} />
      </span>
    ) : null);
  return (
    <div
      role={role}
      data-testid="empty-state"
      className={clsx(
        "surface-panel text-center",
        big ? "flex min-h-[55vh] flex-col items-center justify-center p-12" : "p-6 text-sm text-[var(--color-muted)]",
      )}
    >
      {art}
      {title && (
        <Heading
          className={clsx(
            "mb-1.5 font-semibold text-[var(--color-text)]",
            big ? "text-xl tracking-tight" : "text-base",
          )}
        >
          {title}
        </Heading>
      )}
      {body && (
        <div className={clsx("mx-auto max-w-xl leading-relaxed text-[var(--color-muted)]", big && "text-sm")}>{body}</div>
      )}
      {action && <div className={clsx("flex justify-center", big ? "mt-5" : "mt-3")}>{action}</div>}
    </div>
  );
}
