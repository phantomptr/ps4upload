import clsx from "clsx";
import { createContext, createElement, useContext, type ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { CircleHelp, Loader2, type LucideIcon } from "lucide-react";
import { ALL_NAV_ITEMS, HELP_ITEMS, navMoved } from "../layout/navItems";
import { useTr } from "../state/lang";

/** A panel: the raised glass surface every screen's content sits on, with a title (and an
 *  optional icon) and the card's own actions on the right. */
export function Card({
  title,
  icon,
  actions,
  children,
  className,
}: {
  title?: ReactNode;
  icon?: LucideIcon;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={clsx(
        "elev-1 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-4 sm:p-5",
        className,
      )}
    >
      {(title || actions) && (
        <header className="mb-3 flex flex-wrap items-center justify-between gap-2">
          {title && (
            <h2 className="flex min-w-0 items-center gap-2 text-[0.9375rem] font-semibold tracking-[-0.01em]">
              {icon && createElement(icon, { size: 16, "aria-hidden": true, className: "shrink-0 text-[var(--color-accent-bright)]" })}
              <span className="min-w-0">{title}</span>
            </h2>
          )}
          {actions && <div className="ms-auto flex max-w-full flex-wrap items-center gap-2">{actions}</div>}
        </header>
      )}
      {children}
    </section>
  );
}

/** True inside a screen shown as a tab of another (Activity & Logs): its own header gives way to
 *  the host screen's. */
export const EmbeddedScreen = createContext(false);

/** The nav entry (and so the icon) of the screen at `pathname`: the longest address it starts
 *  with, so /games/CUSA00001 is Games. */
function navIconFor(pathname: string): LucideIcon | undefined {
  let best: { to: string; icon: LucideIcon } | undefined;
  for (const item of [...ALL_NAV_ITEMS, ...HELP_ITEMS]) {
    const to = navMoved(item.to);
    if ((pathname === to || pathname.startsWith(`${to}/`)) && (!best || to.length > best.to.length)) best = { to, icon: item.icon };
  }
  return best?.icon;
}

/**
 * A screen's header: an icon in a small round tile, the large bold title (with a count and a
 * spinner while it refreshes), the screen's actions on the right, and one line on what it is
 * for. The icon is the screen's own from the sidebar unless `icon` says another. `help` is a
 * FAQ question's id (lib/faq FAQ_ENTRIES): a Help link beside the title opens that answer.
 */
export function PageHeader({
  title,
  description,
  help,
  icon,
  count,
  loading,
  right,
  compact = false,
  className = "",
}: {
  title: string;
  description?: ReactNode;
  help?: string;
  /** null: no icon. */
  icon?: LucideIcon | null;
  count?: number | string;
  loading?: boolean;
  right?: ReactNode;
  /** Less room under the header, for a dense working screen. */
  compact?: boolean;
  className?: string;
}) {
  const { pathname } = useLocation();
  const embedded = useContext(EmbeddedScreen);
  const Icon = icon === null ? undefined : (icon ?? navIconFor(pathname));
  if (embedded) return null;
  return (
    <header className={clsx(compact ? "mb-1" : "mb-7", className)}>
      <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
        <div className="flex min-w-0 max-w-full items-center gap-3">
          {Icon && (
            <span className="grid h-10 w-10 shrink-0 place-items-center rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] text-[var(--color-accent-bright)] shadow-[var(--edge-highlight),var(--shadow-1)]">
              {createElement(Icon, { size: 18, "aria-hidden": true })}
            </span>
          )}
          <h1 className="min-w-0 font-display text-[1.4rem] leading-[1.2] font-semibold tracking-[-0.02em] [overflow-wrap:anywhere] sm:truncate sm:text-[1.8rem]">
            {title}
          </h1>
          {count !== undefined && (
            <span className="shrink-0 rounded-full border border-[var(--color-border-strong)] px-2.5 py-0.5 text-xs font-medium tabular-nums text-[var(--color-muted)]">
              {count}
            </span>
          )}
          {loading && <Loader2 size={14} className="shrink-0 animate-spin text-[var(--color-accent-bright)]" aria-hidden />}
          {help && <HelpLink item={help} />}
        </div>
        {right && <div className="flex max-w-full shrink-0 flex-wrap items-center gap-2 max-sm:justify-start">{right}</div>}
      </div>
      {description && <p className="mt-2 max-w-3xl text-sm leading-relaxed text-[var(--color-muted)]">{description}</p>}
    </header>
  );
}

function HelpLink({ item }: { item: string }) {
  const tr = useTr();
  return (
    <Link
      to={`/faq?item=${encodeURIComponent(item)}`}
      className="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium text-[var(--color-accent-bright)] hover:bg-[var(--color-surface-2)]"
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
