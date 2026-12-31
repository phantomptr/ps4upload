import { useMemo, useState, type MouseEvent, type ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { ArrowDown, ArrowUp, ChevronRight, CloudDownload, Eye, EyeOff, LayoutGrid, Pin, PinOff, Search, X } from "lucide-react";
import { EmptyState, Input, PageHeader } from "../components";
import { t } from "../i18n";
import {
  ALL_NAV_ITEMS,
  BELOW_PINNED_NAV_ITEMS,
  HELP_ITEMS,
  NAV_ITEMS,
  TOP_NAV_ITEMS,
  filterNavItems,
  groupNavItems,
  navHref,
  navIsCurrent,
  type NavItem,
} from "../layout/navItems";
import { arrangeNav, isArrangeable, movePin, toggleHidden, togglePin } from "../layout/navPrefs";
import { focusMovedRow } from "../layout/pinFocus";
import { ReloadButton, ThemeButton } from "../layout/TopBar";
import { UpdateCheckButton } from "../layout/UpdateCheckButton";
import { isDesktopApp } from "../lib/desktop";
import { useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { useSettingsDot } from "../state/updateNoticeRuntime";

const updates: NavItem = { to: "/settings?tab=app", key: "update_title", icon: CloudDownload };

/**
 * Every screen, in the sidebar's sections, for a phone (the bottom bar's More): a search
 * on top (the PS4 on show is in the bar above), Home, Play and Rooms, the pinned screens, Bug Report
 * and Thanks, then the sections; the theme, reload and
 * updates at the foot (notifications are in the bar on top). Any screen can be pinned; the Pinned group's Edit shows arrows to
 * reorder it without dragging. Hiding a screen from the sidebar is for wide windows, which have
 * one. A search finds a screen by its name in this language or in English.
 *
 * It has no scroller of its own: the page scrolls, and the search stays on top.
 */
export default function More() {
  const tr = useTr();
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState(false);
  // Help's own screens (What's new, About, Thanks) are here too; FAQ is Help itself.
  const extras = useMemo(() => [updates, ...HELP_ITEMS.filter((i) => i.to !== "/faq" && !ALL_NAV_ITEMS.some((f) => f.to === i.to))], []);
  const all = useMemo(() => [...ALL_NAV_ITEMS, ...extras], [extras]);
  const found = useMemo(() => filterNavItems(all, query, tr, (k) => t("en", k)), [all, query, tr]);
  const searching = query.trim() !== "";
  const hiddenNav = useSettings((st) => st.hiddenNav);
  const pinnedNav = useSettings((st) => st.pinnedNav);
  const pinned = arrangeNav(hiddenNav, pinnedNav).pinned;
  // The last one unpinned ends editing (its Done is gone).
  if (editing && pinned.length === 0) setEditing(false);
  return (
    <div className="app-page pb-6!">
      <PageHeader icon={LayoutGrid} title={tr("nav_more")} description={tr("more_description")} />

      <div className="glass-float sticky top-2 z-10 flex flex-col gap-3 rounded-[var(--radius-panel)] px-3 py-3" data-testid="more-top">
        <Input
          type="search"
          inputMode="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label={tr("more_search")}
          placeholder={tr("more_search")}
          leftIcon={<Search size={18} aria-hidden />}
          // The browser's own clear button would be a second, smaller one beside ours.
          className="h-12 [&::-webkit-search-cancel-button]:appearance-none"
          rightSlot={
            query ? (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label={tr("more_search_clear")}
                className="flex h-11 w-11 items-center justify-center rounded-full text-[var(--color-muted)] hover:text-[var(--color-text)]"
              >
                <X size={18} aria-hidden />
              </button>
            ) : undefined
          }
        />
      </div>

      {found.length === 0 ? (
        <EmptyState icon={Search} title={tr("more_no_match")} body={tr("more_no_results_desc")} />
      ) : searching ? (
        <ul className="surface-panel mt-4 overflow-hidden p-1.5">
          {found.map((i) => (
            <Row key={i.to} item={i} />
          ))}
        </ul>
      ) : (
        <>
          <ul className="surface-panel mt-4 overflow-hidden p-1.5">
            {TOP_NAV_ITEMS.map((i) => (
              <Row key={i.to} item={i} />
            ))}
          </ul>
          {pinned.length > 0 && (
            <section aria-labelledby="more-pinned" className="mt-6" data-testid="more-pinned">
              <div className="flex items-center justify-between px-4 pb-1">
                <h2 id="more-pinned" className={sectionClass}>
                  {tr("nav_section_pinned")}
                </h2>
                {/* Reordering is a mode: the arrows would crowd every row for something done now
                    and then. */}
                <button
                  type="button"
                  onClick={() => setEditing((v) => !v)}
                  aria-pressed={editing}
                  className="-me-3 min-h-11 rounded-full px-3 text-sm font-medium text-[var(--color-accent)] hover:bg-[var(--color-surface-3)]"
                >
                  {editing ? tr("nav_pinned_done") : tr("nav_pinned_edit")}
                </button>
              </div>
              <ul className="surface-panel overflow-hidden p-1.5">
                {pinned.map((i, n) => (
                  <Row key={i.to} item={i} order={editing ? { first: n === 0, last: n === pinned.length - 1 } : undefined} />
                ))}
              </ul>
            </section>
          )}
          <ul className="surface-panel mt-6 overflow-hidden p-1.5">
            {BELOW_PINNED_NAV_ITEMS.map((i) => (
              <Row key={i.to} item={i} />
            ))}
          </ul>
          {groupNavItems(NAV_ITEMS).map((g) => (
            <section key={g.section} aria-labelledby={`more-${g.section}`} className="mt-6">
              <h2 id={`more-${g.section}`} className={`px-4 pb-2 ${sectionClass}`}>
                {tr(g.section)}
              </h2>
              <ul className="surface-panel overflow-hidden p-1.5">
                {[...g.items, ...(g.section === "nav_section_app" ? extras : [])].map((i) => (
                  <Row key={i.to} item={i} />
                ))}
              </ul>
            </section>
          ))}
        </>
      )}

      <div className="mt-6 flex items-center justify-between gap-2 pt-1" data-testid="more-foot">
        <ThemeButton label={tr("more_theme")} />
        <div className="flex items-center gap-2">
          <ReloadButton testId="more-reload" />
          {isDesktopApp() ? <UpdateCheckButton /> : <span className="text-xs tabular-nums text-[var(--color-muted)]">{`v${__APP_VERSION__}`}</span>}
        </div>
      </div>
    </div>
  );
}

const sectionClass = "text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]";

/** One row: the screen, whether it waits for something (an update), and its pin. */
function Row({ item, order }: { item: NavItem; order?: { first: boolean; last: boolean } }) {
  const tr = useTr();
  const { pathname, search } = useLocation();
  const hiddenNav = useSettings((s) => s.hiddenNav);
  const pinnedNav = useSettings((s) => s.pinnedNav);
  const set = useSettings((s) => s.set);
  const hasUpdate = useSettingsDot();
  const Icon = item.icon;
  const label = tr(item.key);
  const free = isArrangeable(item.to);
  const isPinned = free && pinnedNav.includes(item.to);
  const hidden = free && hiddenNav.includes(item.to);
  /** Move, then keep the keyboard on this row (the list re-orders under it). */
  const move = (delta: -1 | 1, button: Element) => {
    const list = button.closest("ul");
    set({ pinnedNav: movePin(hiddenNav, pinnedNav, item.to, delta) });
    focusMovedRow(list, item.to, delta);
  };
  const current = navIsCurrent(item.to, pathname, search);
  return (
    <li className="flex items-center" data-pin-row={order ? item.to : undefined}>
      <Link
        to={navHref(item.to)}
        aria-current={current ? "page" : undefined}
        className="flex min-h-14 w-full min-w-0 items-center gap-3 rounded-full px-4 text-[0.9375rem] transition-colors hover:bg-[var(--color-surface-3)] md:min-h-11 md:text-sm"
      >
        <Icon size={22} strokeWidth={1.75} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
        <span className="min-w-0 flex-1 leading-snug break-words">{label}</span>
        {hidden && <span className="hidden shrink-0 text-xs text-[var(--color-muted)] md:inline">{tr("nav_hidden_marker")}</span>}
        {hasUpdate && item.to === "/settings" && (
          <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--color-accent)]" aria-label={tr("update_available_short")} />
        )}
        {!order && <ChevronRight size={18} className="shrink-0 text-[var(--color-muted)] rtl:rotate-180" aria-hidden />}
      </Link>
      {/* Beside the link, not in it: a button inside a link is not valid, and would open it. */}
      {order && (
        <>
          <IconButton label={tr("nav_move_up_item", { name: label })} disabled={order.first} data-move="-1" onClick={(e) => move(-1, e.currentTarget)}>
            <ArrowUp size={16} aria-hidden />
          </IconButton>
          <IconButton label={tr("nav_move_down_item", { name: label })} disabled={order.last} data-move="1" onClick={(e) => move(1, e.currentTarget)}>
            <ArrowDown size={16} aria-hidden />
          </IconButton>
        </>
      )}
      {free && (
        <IconButton
          label={tr(isPinned ? "nav_unpin_item" : "nav_pin_item", { name: label })}
          pressed={isPinned}
          // A hidden screen that is pinned shows again: pinning it is asking for it.
          onClick={() =>
            set({
              pinnedNav: togglePin(pinnedNav, item.to),
              ...(hidden && !isPinned ? { hiddenNav: hiddenNav.filter((h) => h !== item.to) } : {}),
            })
          }
          className={isPinned ? "text-[var(--color-accent)]" : "text-[var(--color-muted)]"}
        >
          {isPinned ? <PinOff size={16} aria-hidden /> : <Pin size={16} aria-hidden />}
        </IconButton>
      )}
      {free && !order && (
        <IconButton
          label={tr(hidden ? "nav_show_item" : "nav_hide_item", { name: label })}
          pressed={!hidden}
          onClick={() => {
            const next = toggleHidden(hiddenNav, pinnedNav, item.to);
            set({ hiddenNav: next.hidden, pinnedNav: next.pinned });
          }}
          className={`max-md:hidden ${hidden ? "text-[var(--color-muted)] opacity-60 hover:opacity-100" : "text-[var(--color-accent)]"}`}
        >
          {hidden ? <EyeOff size={16} aria-hidden /> : <Eye size={16} aria-hidden />}
        </IconButton>
      )}
    </li>
  );
}

function IconButton({
  label,
  pressed,
  disabled = false,
  onClick,
  className = "text-[var(--color-muted)]",
  children,
  ...data
}: {
  label: string;
  pressed?: boolean;
  disabled?: boolean;
  onClick: (e: MouseEvent<HTMLButtonElement>) => void;
  className?: string;
  children: ReactNode;
  [data: `data-${string}`]: string | undefined;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      {...data}
      aria-pressed={pressed}
      aria-label={label}
      title={label}
      className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-[var(--color-surface-3)] disabled:opacity-35 disabled:hover:bg-transparent ${className}`}
    >
      {children}
    </button>
  );
}
