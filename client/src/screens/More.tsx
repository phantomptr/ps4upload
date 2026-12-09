import { useMemo, useState } from "react";
import { Link } from "react-router";
import { ChevronRight, CloudDownload, Search } from "lucide-react";
import { EmptyState, PageHeader } from "../components";
import { t } from "../i18n";
import { FIXED_NAV_ITEMS, HELP_ITEMS, NAV_ITEMS, filterNavItems, groupNavItems, type NavItem } from "../layout/navItems";
import { useTr } from "../state/lang";
import { ConsoleSwitcher } from "../layout/ConsoleSwitcher";
import { useSettings } from "../state/settings";
import { arrangeNav } from "../layout/navPrefs";

const fieldClass =
  "min-h-12 w-full rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] ps-10 pe-4 text-sm placeholder:text-[var(--color-muted)]";

const updates: NavItem = { to: "/settings?tab=app", key: "update_title", icon: CloudDownload };

function Row({ item }: { item: NavItem }) {
  const tr = useTr();
  const Icon = item.icon;
  return (
    <li>
      <Link
        to={item.to}
        className="flex min-h-14 items-center gap-3 rounded-[var(--radius-field)] px-4 py-2 text-[0.9375rem] hover:bg-[var(--color-surface-2)]"
      >
        <Icon size={20} strokeWidth={1.7} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
        <span className="min-w-0 flex-1 truncate">{tr(item.key)}</span>
        <ChevronRight className="h-4 w-4 shrink-0 text-[var(--color-muted)] rtl:rotate-180" aria-hidden />
      </Link>
    </li>
  );
}

/** Every screen, in the sidebar's sections, for a phone (the bottom bar's More). A search finds
 *  a screen by its name in this language or in English. */
export default function More() {
  const tr = useTr();
  const [query, setQuery] = useState("");
  // Help's own screens (What's new, About, Thanks) are here too; FAQ is Help itself.
  const extras = useMemo(() => [updates, ...HELP_ITEMS.filter((i) => i.to !== "/faq")], []);
  const all = useMemo(() => [...FIXED_NAV_ITEMS, ...NAV_ITEMS, ...extras], [extras]);
  const found = useMemo(() => filterNavItems(all, query, tr, (k) => t("en", k)), [all, query, tr]);
  const searching = query.trim() !== "";
  const hiddenNav = useSettings((st) => st.hiddenNav);
  const pinnedNav = useSettings((st) => st.pinnedNav);
  const pinned = arrangeNav(hiddenNav, pinnedNav).pinned;
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_more")} description={tr("more_intro")} />
      <div className="surface-panel flex flex-col gap-2 p-2">
        <ConsoleSwitcher className="" />
      <label className="relative block">
        <span className="sr-only">{tr("more_search")}</span>
        <Search
          className="pointer-events-none absolute start-4 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
          aria-hidden
        />
        <input
          type="search"
          className={fieldClass}
          placeholder={tr("more_search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </label>
      </div>
      {found.length === 0 ? (
        <EmptyState icon={Search} title={tr("more_no_match")} />
      ) : searching ? (
        <ul className="surface-panel flex flex-col p-1.5">
          {found.map((i) => (
            <Row key={i.to} item={i} />
          ))}
        </ul>
      ) : (
        <>
          <ul className="surface-panel flex flex-col p-1.5">
            {FIXED_NAV_ITEMS.map((i) => (
              <Row key={i.to} item={i} />
            ))}
          </ul>
          {pinned.length > 0 && (
            <section aria-labelledby="more-pinned">
              <h2 id="more-pinned" className="px-1 pb-1 text-xs font-semibold tracking-wide text-[var(--color-muted)] uppercase">
                {tr("nav_section_pinned")}
              </h2>
              <ul className="surface-panel flex flex-col p-1.5">
                {pinned.map((i) => (
                  <Row key={i.to} item={i} />
                ))}
              </ul>
            </section>
          )}
          {groupNavItems(NAV_ITEMS).map((g) => (
            <section key={g.section} aria-labelledby={`more-${g.section}`}>
              <h2
                id={`more-${g.section}`}
                className="px-1 pb-1 text-xs font-semibold tracking-wide text-[var(--color-muted)] uppercase"
              >
                {tr(g.section)}
              </h2>
              <ul className="surface-panel flex flex-col p-1.5">
                {[...g.items, ...(g.section === "nav_section_app" ? extras : [])].map((i) => (
                  <Row key={i.to} item={i} />
                ))}
              </ul>
            </section>
          ))}
        </>
      )}
    </div>
  );
}
