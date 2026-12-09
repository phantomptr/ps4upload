import clsx from "clsx";
import type { ReactNode } from "react";
import { Link } from "react-router";
import { CircleHelp } from "lucide-react";
import { useTr } from "../state/lang";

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

/** A screen's title and what it is for. `help` is a FAQ question's id (lib/faq FAQ_ENTRIES): a
 *  Help link beside the title opens that answer (`/faq?item=<id>`). */
export function PageHeader({ title, description, help }: { title: string; description?: string; help?: string }) {
  return (
    <header className="mb-5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        {help && <HelpLink item={help} />}
      </div>
      {description && (
        <p className="mt-1 max-w-[60ch] text-sm text-[var(--color-muted)]">{description}</p>
      )}
    </header>
  );
}

function HelpLink({ item }: { item: string }) {
  const tr = useTr();
  return (
    <Link
      to={`/faq?item=${encodeURIComponent(item)}`}
      className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium text-[var(--color-accent-bright)] hover:bg-[var(--color-surface-2)]"
      data-testid="page-help"
    >
      <CircleHelp className="h-3.5 w-3.5" aria-hidden />
      {tr("page_help")}
    </Link>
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
