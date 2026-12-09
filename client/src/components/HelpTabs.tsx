import clsx from "clsx";
import { NavLink } from "react-router";
import { HELP_ITEMS } from "../layout/navItems";
import { useTr } from "../state/lang";

/** Help's screens (FAQ, What's new, About, Thanks) as a row of links at the top of each. */
export function HelpTabs() {
  const tr = useTr();
  return (
    <nav aria-label={tr("nav_help")} className="-mt-2 mb-1">
      <ul className="flex flex-wrap gap-1">
        {HELP_ITEMS.map((item) => {
          const Icon = item.icon;
          return (
            <li key={item.to}>
              <NavLink
                to={item.to}
                end
                className={({ isActive }) =>
                  clsx(
                    "inline-flex items-center gap-1.5 rounded-[var(--radius-control)] px-3 py-1.5 text-sm font-medium transition-colors",
                    isActive
                      ? "bg-[var(--color-surface-3)] text-[var(--color-text)]"
                      : "text-[var(--color-muted)] hover:bg-[var(--color-surface-2)]",
                  )
                }
              >
                <Icon size={14} aria-hidden />
                {tr(item.key)}
              </NavLink>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
