import { useLayoutEffect, useRef } from "react";
import { Link, NavLink, Outlet, useLocation } from "react-router";
import { useTr } from "../state/lang";
import { PickedFilesBar } from "../components/PickedFilesBar";
import { ThanksButton } from "../components/SupportButton";
import { Toaster } from "../components/Toaster";
import { CommandPalette, openCommandPalette } from "../components/CommandPalette";
import { ShortcutsOverlay } from "../components/ShortcutsOverlay";
import { LiveAnnouncer } from "../components/LiveAnnouncer";
import { SkipNav } from "../components/SkipNav";
import { CloudDownload, LayoutGrid, Search } from "lucide-react";
import { PhoneRunningPill, SidebarRunning, useRunning } from "../components/RunningJobs";
import { ALL_NAV_ITEMS, FIXED_NAV_ITEMS, MORE_ROUTE, PHONE_NAV_ROUTES, type NavItem } from "./navItems";
import { arrangeNav } from "./navPrefs";
import { ConsoleSwitcher } from "./ConsoleSwitcher";
import { useSettings } from "../state/settings";
import { useAppUpdates } from "../state/appUpdates";
import { useTrayApply } from "../components/settings/TraySettings";
import { ShellBanners } from "./ShellBanners";
import { TvHomeButton, TvModeReturnBar, useTvFrame } from "./TvModeFrame";

function SidebarLink({ item }: { item: NavItem }) {
  const tr = useTr();
  const Icon = item.icon;
  return (
    <li>
      <NavLink to={item.to} className="nav-pill flex items-center gap-3 rounded-[var(--radius-field)] px-3 py-2 text-sm">
        <Icon className="nav-pill-icon h-[18px] w-[18px]" aria-hidden />
        <span>{tr(item.key)}</span>
      </NavLink>
    </li>
  );
}

function SidebarGroup({ id, label, items }: { id: string; label: string; items: NavItem[] }) {
  return (
    <div className="mt-3">
      <p id={id} className="px-3 pb-1 text-[11px] font-semibold tracking-wide text-[var(--color-muted)] uppercase">
        {label}
      </p>
      <ul aria-labelledby={id} className="flex flex-col gap-1">
        {items.map((item) => (
          <SidebarLink key={item.to} item={item} />
        ))}
      </ul>
    </div>
  );
}

/** Desktop: a sidebar beside the page (Home, Remote Play and Bug Report on top, then the pinned
 *  screens, then the sections), with Thanks & Support and the version (About) at its foot.
 *  Phone (narrower than md): the page with a floating bottom bar; its More button lists every
 *  screen. */
export default function AppShell() {
  const tr = useTr();
  const anyRunning = useRunning().length > 0;
  const { pathname } = useLocation();
  const main = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (main.current) main.current.scrollTop = 0;
  }, [pathname]);
  const hasUpdate = useAppUpdates((s) => s.check.state === "done" && s.check.result.newer);
  useTrayApply();
  const hiddenNav = useSettings((s) => s.hiddenNav);
  const pinnedNav = useSettings((s) => s.pinnedNav);
  const arranged = arrangeNav(hiddenNav, pinnedNav);
  const phoneItems = PHONE_NAV_ROUTES.filter((to) => !hiddenNav.includes(to))
    .map((to) => ALL_NAV_ITEMS.find((i) => i.to === to))
    .filter((i): i is NavItem => !!i);
  // TV mode on its own screens: only the screen, no sidebar or tab bar (layout/TvModeFrame).
  const tvFrame = useTvFrame();
  if (tvFrame) {
    return (
      <div className="flex h-full flex-col" data-tv-frame>
        <SkipNav />
        <main id="main" tabIndex={-1} data-scroll-root className="min-w-0 flex-1 overflow-y-auto safe-top">
          <div className="px-4 pt-4 sm:px-10">
            <TvHomeButton />
          </div>
          <Outlet />
        </main>
        <Toaster />
        <LiveAnnouncer />
      </div>
    );
  }
  return (
    <div className={anyRunning ? "has-run-pill flex h-full" : "flex h-full"}>
      <SkipNav />
      <aside className="shell-sidebar hidden w-60 shrink-0 flex-col md:flex">
        <div className="flex h-16 items-center gap-3 px-5">
          <Link to="/about" title={tr("about")} className="flex min-w-0 flex-1 items-center gap-3 rounded-lg">
            <img src="./logo-square.png" alt="" className="h-9 w-9 shrink-0 rounded-lg" />
            <span className="flex min-w-0 flex-col">
              <span className="text-base font-semibold leading-tight">PS4Upload</span>
              <span className="text-xs text-[var(--color-muted)]" dir="ltr" aria-hidden>
                v{__APP_VERSION__}
              </span>
              <span className="sr-only">{tr("app_version_short", { version: __APP_VERSION__ })}</span>
            </span>
          </Link>
          <button
            type="button"
            onClick={openCommandPalette}
            aria-label={tr("cmd_open")}
            title={tr("cmd_open")}
            aria-keyshortcuts="Meta+K Control+K"
            className="rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-2)] hover:text-[var(--color-text)]"
          >
            <Search className="h-4 w-4" aria-hidden />
          </button>
        </div>
        <ConsoleSwitcher />
        <nav aria-label={tr("nav_label")} className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
          <ul className="flex flex-col gap-1">
            {FIXED_NAV_ITEMS.map((item) => (
              <SidebarLink key={item.to} item={item} />
            ))}
          </ul>
          {arranged.pinned.length > 0 && (
            <SidebarGroup id="nav-section-pinned" label={tr("nav_section_pinned")} items={arranged.pinned} />
          )}
          {arranged.groups.map((g) => (
            <SidebarGroup key={g.section} id={`nav-${g.section}`} label={tr(g.section)} items={g.items} />
          ))}
        </nav>
        <SidebarRunning />
        <div className="flex items-center justify-between gap-2 px-5 py-3">
          <ThanksButton />
          <Link
            to="/settings"
            aria-label={tr("update_title")}
            title={tr("update_title")}
            className={`rounded-full p-2 hover:bg-[var(--color-surface-2)] ${hasUpdate ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]"}`}
          >
            <CloudDownload className="h-4 w-4" aria-hidden />
          </Link>
        </div>
      </aside>

      <main
        ref={main}
        id="main"
        tabIndex={-1}
        data-scroll-root
        className="min-w-0 flex-1 overflow-y-auto safe-top"
        style={{ paddingBottom: "var(--float-bottom)" }}
      >
        <ShellBanners />
        <TvModeReturnBar />
        <div className="anim-screen">
          <Outlet />
        </div>
      </main>

      <PhoneRunningPill />
      <Toaster />
      <CommandPalette />
      <ShortcutsOverlay />
      <LiveAnnouncer />
      <PickedFilesBar />

      <nav
        aria-label={tr("nav_label")}
        data-bottom-nav
        className="glass-bar fixed inset-x-3 bottom-[calc(0.75rem+var(--safe-bottom))] z-20 rounded-[1.5rem] border border-[var(--glass-edge)] shadow-[var(--shadow-2)] md:hidden"
      >
        <ul className="grid" style={{ gridTemplateColumns: `repeat(${phoneItems.length + 1}, minmax(0, 1fr))` }}>
          {[...phoneItems, { to: MORE_ROUTE, key: "nav_more", icon: LayoutGrid }].map((item) => {
            const Icon = item.icon;
            return (
              <li key={item.to}>
                <NavLink
                  to={item.to}
                  className="flex min-h-16 flex-col items-center justify-center gap-1 px-1 text-[11px] text-[var(--color-muted)] aria-[current=page]:text-[var(--color-accent-bright)]"
                >
                  <span className="relative" aria-hidden>
                    <Icon className="h-5 w-5" />
                    {item.to === MORE_ROUTE && hasUpdate && (
                      <span className="absolute -end-1 -top-1 h-2 w-2 rounded-full bg-[var(--color-accent-bright)]" />
                    )}
                  </span>
                  <span className="max-w-full truncate">{tr(item.key)}</span>
                </NavLink>
              </li>
            );
          })}
        </ul>
      </nav>
    </div>
  );
}
