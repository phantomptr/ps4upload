import { useMemo, useState } from "react";
import { Link } from "react-router";
import { ChevronRight, CloudDownload, Search } from "lucide-react";
import { EmptyState, PageHeader } from "../components";
import { t } from "../i18n";
import { FIXED_NAV_ITEMS, HELP_ITEMS, NAV_ITEMS, filterNavItems, groupNavItems, type NavItem } from "../layout/navItems";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-11 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] ps-9 pe-3 text-sm placeholder:text-[var(--color-muted)]";

const updates: NavItem = { to: "/settings?tab=app", key: "update_title", icon: CloudDownload };

function Row({ item }: { item: NavItem }) {
  const tr = useTr();
  const Icon = item.icon;
  return (
    <li>
      <Link
        to={item.to}
        className="flex min-h-12 items-center gap-3 rounded-[var(--radius-field)] px-3 py-2 text-sm hover:bg-[var(--color-surface-2)]"
      >
        <Icon className="h-5 w-5 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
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
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_more")} description={tr("more_intro")} />
      <label className="relative block">
        <span className="sr-only">{tr("more_search")}</span>
        <Search
          className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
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
