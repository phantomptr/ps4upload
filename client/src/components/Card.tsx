import clsx from "clsx";
import type { ReactNode } from "react";

export function Card({
  title,
  actions,
  children,
  className,
}: {
  title?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={clsx("surface-panel p-4 sm:p-5", className)}>
      {(title || actions) && (
        <header className="mb-3 flex flex-wrap items-center justify-between gap-2">
          {title && <h2 className="text-base font-semibold">{title}</h2>}
          {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        </header>
      )}
      {children}
    </section>
  );
}

export function PageHeader({ title, description }: { title: string; description?: string }) {
  return (
    <header className="mb-5">
      <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
      {description && (
        <p className="mt-1 max-w-[60ch] text-sm text-[var(--color-muted)]">{description}</p>
      )}
    </header>
  );
}

/** A small status dot with its words. */
export function StatusDot({ tone, label }: { tone: "good" | "bad" | "warn" | "idle"; label: string }) {
  const color =
    tone === "good"
      ? "bg-[var(--color-good)]"
      : tone === "bad"
        ? "bg-[var(--color-bad)]"
        : tone === "warn"
          ? "bg-[var(--color-warn)]"
          : "bg-[var(--color-muted)]";
  return (
    <span className="inline-flex items-center gap-2 text-sm">
      <span className={clsx("h-2.5 w-2.5 shrink-0 rounded-full", color)} aria-hidden />
      <span>{label}</span>
    </span>
  );
}
