import type { ReactNode } from "react";

/** Full-width heading over the sections that follow it. A sibling in the same grid (not a
 *  wrapper), so it starts a new row and the sections under it flow as their own band. */
export function GroupHeading({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <h2
      id={id}
      className="mt-4 scroll-mt-4 border-b border-[var(--color-border)] pb-1.5 text-sm font-semibold text-[var(--color-text)] first:mt-0 md:col-span-2"
    >
      {children}
    </h2>
  );
}

export function Section({
  id,
  title,
  children,
  /** Spans the whole width instead of sharing a row: for a body too tall or wide for half. */
  full = false,
  /** A tag after the title. */
  badge,
  testId,
}: {
  id?: string;
  title: string;
  children: ReactNode;
  full?: boolean;
  badge?: ReactNode;
  testId?: string;
}) {
  return (
    <section
      id={id}
      className={`surface-panel !rounded-[var(--radius-card)] flex h-full min-w-0 scroll-mt-4 flex-col p-5 ${full ? "md:col-span-2" : ""}`}
      data-testid={testId}
    >
      <h2 className="mb-3 flex flex-wrap items-center gap-2 text-xs font-semibold uppercase tracking-wide text-[var(--color-muted)]">
        {title}
        {badge}
      </h2>
      {children}
    </section>
  );
}
