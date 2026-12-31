import { AppLogo } from "../components/AppLogo";
import { useEffect, useState, type KeyboardEvent, type ReactNode } from "react";
import { Link, NavLink, useLocation } from "react-router";
import { ArrowDown, ArrowUp, ChevronDown, ChevronLeft, ChevronRight, EyeOff, LayoutGrid, Pin, PinOff } from "lucide-react";
import { useTr } from "../state/lang";
import { PhoneFiles } from "../components/PhoneFiles";
import { PickedFilesBar } from "../components/PickedFilesBar";
import { Toaster } from "../components/Toaster";
import { CommandPalette } from "../components/CommandPalette";
import { ShortcutsOverlay } from "../components/ShortcutsOverlay";
import { LiveAnnouncer } from "../components/LiveAnnouncer";
import { SelfPlayWatch } from "../screens/Play/SelfPlayLine";
import { SkipNav } from "../components/SkipNav";
import { PhoneRunningPill, useRunning } from "../components/RunningJobs";
import { ALL_NAV_ITEMS, BELOW_PINNED_NAV_ITEMS, MORE_ROUTE, PHONE_NAV_ROUTES, navHref, navIsCurrent, type NavItem } from "./navItems";
import { arrangeNav, isArrangeable, movePin, togglePin, toggleHidden } from "./navPrefs";
import { focusMovedRow } from "./pinFocus";
import { ConsoleSwitcher } from "./ConsoleSwitcher";
import { useSettings } from "../state/settings";
import { SHARED_EVENT } from "../lib/sharedPrefs";
import { useSettingsDot } from "../state/updateNoticeRuntime";
import { UpdateBanner } from "./UpdateBanner";
import { UpdateFinishing } from "./UpdateFinishing";
import { useUpdateChecks } from "./useUpdateChecks";
import { useTrayApply } from "../components/settings/TraySettings";
import { ShellBanners } from "./ShellBanners";
import { DeviceDialogs } from "./DeviceDialogs";
import { useAgentMcpNotice } from "./useAgentMcpNotice";
import { useMeshSync } from "./useMeshSync";
import { useMovedConsoleWatch } from "./MovedConsoleBanner";
import { useOpenedWithApp } from "./OpenedWithApp";
import { TvHomeButton, TvModeReturnBar, useTvFrame } from "./TvModeFrame";
import { DesktopTopRow, PhoneTopBar } from "./TopBar";
import { StatusBar } from "./StatusBar";
import { JoinBanner } from "./JoinBanner";
import RemotePlayBanner from "./RemotePlayBanner";
import { RemotePlayHost } from "./RemotePlayHost";
import { AndroidPipPicture, RemotePlayMini } from "./RemotePlayMini";
import { WhatsNewOnLaunch } from "./WhatsNewOnLaunch";
import { useConsoleStatusPolling } from "../state/consoleStatus";
import { usePlayTimeTracking } from "../state/playTime";
import { useHelperSilenceWatch } from "../state/helperSilence";
import { useTendPs4Minion } from "../state/minionMemory";
import { useUploadSettingsLoad } from "../state/uploadSettings";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const COLLAPSED_KEY = "ps4upload.sidebar.collapsed.v1";
const CLOSED_SECTIONS_KEY = "ps4upload.sidebar.closed.v1";

function readClosed(): string[] {
  try {
    const v = JSON.parse(safeGetItem(CLOSED_SECTIONS_KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((s): s is string => typeof s === "string") : [];
  } catch {
    return [];
  }
}

/** Room at a row's end for its hover buttons (one is 28 px, 8 px from the edge). */
const ROOM_FOR_ONE = "group-hover:pe-11 group-focus-within:pe-11";
const ROOM_FOR_TWO = "group-hover:pe-[4.75rem] group-focus-within:pe-[4.75rem]";
/** While the pins are put in order: the two arrows are always there, larger for a finger. */
const ROOM_FOR_ARROWS = "pe-[5.25rem] [@media(pointer:coarse)]:min-h-11 [@media(pointer:coarse)]:pe-[6.25rem]";

/**
 * Desktop: a labelled sidebar the person can collapse to icons. The brand and version on top,
 * the saved PS4s (layout/ConsoleSwitcher), then Home, Play and Rooms, the pinned screens (Edit shows arrows to
 * put them in order), Bug Report and Thanks, and the sections (each folds away). A row's pin and hide buttons show on hover; the arrow key
 * toward them reaches them from the keyboard. More at the foot lists every screen.
 */
function Sidebar() {
  const tr = useTr();
  const [collapsed, setCollapsed] = useState(() => {
    const saved = safeGetItem(COLLAPSED_KEY);
    if (saved === "1" || saved === "0") return saved === "1";
    return typeof window !== "undefined" && window.innerWidth < 1024;
  });
  const [closed, setClosed] = useState<string[]>(readClosed);
  // Folded in another browser of the same engine.
  useEffect(() => {
    const read = () => setClosed(readClosed());
    window.addEventListener(SHARED_EVENT, read);
    return () => window.removeEventListener(SHARED_EVENT, read);
  }, []);
  const hiddenNav = useSettings((s) => s.hiddenNav);
  const pinnedNav = useSettings((s) => s.pinnedNav);
  const setSettings = useSettings((s) => s.set);
  const hasUpdate = useSettingsDot();
  const arranged = arrangeNav(hiddenNav, pinnedNav);
  // Edit on the Pinned heading. One pin has no order (and unpinning the last one ends the editing).
  const [editingPins, setEditingPins] = useState(false);
  if (editingPins && arranged.pinned.length < 2) setEditingPins(false);
  const hiddenCount = hiddenNav.filter((to) => isArrangeable(to)).length;
  const { pathname, search } = useLocation();

  const toggleCollapsed = () =>
    setCollapsed((c) => {
      safeSetItem(COLLAPSED_KEY, c ? "0" : "1");
      return !c;
    });
  const toggleSection = (key: string) =>
    setClosed((list) => {
      const next = list.includes(key) ? list.filter((k) => k !== key) : [...list, key];
      safeSetItem(CLOSED_SECTIONS_KEY, JSON.stringify(next));
      return next;
    });

  const endKey = () => (document.documentElement.dir === "rtl" ? "ArrowLeft" : "ArrowRight");
  const startKey = () => (document.documentElement.dir === "rtl" ? "ArrowRight" : "ArrowLeft");
  const rowButtons = (el: HTMLElement) =>
    Array.from(el.closest("li")?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []);
  const towardButtons = (e: KeyboardEvent<HTMLAnchorElement>) => {
    if (e.key !== endKey()) return;
    const b = rowButtons(e.currentTarget)[0];
    if (!b) return;
    e.preventDefault();
    b.focus();
  };
  const betweenButtons = (e: KeyboardEvent<HTMLButtonElement>) => {
    const buttons = rowButtons(e.currentTarget);
    const at = buttons.indexOf(e.currentTarget);
    if (e.key === endKey()) {
      e.preventDefault();
      buttons[at + 1]?.focus();
      return;
    }
    if (e.key !== startKey() && e.key !== "Escape") return;
    e.preventDefault();
    if (e.key === startKey() && at > 0) buttons[at - 1].focus();
    else e.currentTarget.closest("li")?.querySelector<HTMLElement>("a")?.focus();
  };

  const renderItem = (item: NavItem, kind: "fixed" | "section" | "pinned") => {
    const Icon = item.icon;
    const label = tr(item.key);
    const hasButtons = kind !== "fixed" && !collapsed && isArrangeable(item.to);
    const ordering = kind === "pinned" && !collapsed && editingPins;
    const isPinned = pinnedNav.includes(item.to);
    const pinLabel = isPinned ? tr("nav_unpin_item", { name: label }) : tr("nav_pin_item", { name: label });
    const showUpdate = item.to === "/settings" && hasUpdate;
    const buttonClass =
      "flex h-7 w-7 items-center justify-center rounded-full bg-[var(--color-float)] text-[var(--color-muted)] opacity-0 hover:text-[var(--color-text)] focus-visible:opacity-100 group-hover:opacity-100";
    return (
      <li key={`${kind}-${item.to}`} className="group relative" data-pin-row={ordering ? item.to : undefined}>
        <Link
          to={navHref(item.to)}
          aria-current={navIsCurrent(item.to, pathname, search) ? "page" : undefined}
          title={collapsed ? label : undefined}
          aria-label={collapsed ? label : undefined}
          onKeyDown={hasButtons ? towardButtons : undefined}
          data-testid="sidebar-link"
          className={[
            "nav-pill relative flex min-h-9 items-center rounded-[var(--radius-field)] text-[0.875rem] transition-[background-color,color,box-shadow]",
            collapsed ? "justify-center px-2" : "gap-3 px-4",
            ordering ? ROOM_FOR_ARROWS : hasButtons ? (kind === "section" ? ROOM_FOR_TWO : ROOM_FOR_ONE) : "",
          ].join(" ")}
        >
          <Icon size={19} strokeWidth={1.7} className="nav-pill-icon shrink-0" aria-hidden />
          {/* A long name (German, Russian, Japanese) takes a second line instead of being cut. */}
          {!collapsed && <span className="min-w-0 flex-1 py-1 leading-tight break-words">{label}</span>}
          {showUpdate && (
            <span
              className={collapsed ? "absolute end-1 top-1 h-2 w-2 rounded-full bg-[var(--color-accent)]" : "h-2 w-2 shrink-0 rounded-full bg-[var(--color-accent)]"}
              aria-label={tr("update_available_short")}
            />
          )}
        </Link>
        {ordering && (
          <span className="absolute end-2 top-1/2 flex -translate-y-1/2 items-center gap-1">
            {([-1, 1] as const).map((delta) => {
              const at = arranged.pinned.indexOf(item);
              const moveLabel = tr(delta < 0 ? "nav_move_up_item" : "nav_move_down_item", { name: label });
              return (
                <button
                  key={delta}
                  type="button"
                  data-move={delta}
                  disabled={delta < 0 ? at === 0 : at === arranged.pinned.length - 1}
                  onKeyDown={betweenButtons}
                  onClick={(e) => {
                    const list = e.currentTarget.closest("ul");
                    setSettings({ pinnedNav: movePin(hiddenNav, pinnedNav, item.to, delta) });
                    focusMovedRow(list, item.to, delta);
                  }}
                  aria-label={moveLabel}
                  title={moveLabel}
                  className="flex h-9 w-9 items-center justify-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] disabled:opacity-35 [@media(pointer:coarse)]:h-11 [@media(pointer:coarse)]:w-11"
                >
                  {delta < 0 ? <ArrowUp size={16} aria-hidden /> : <ArrowDown size={16} aria-hidden />}
                </button>
              );
            })}
          </span>
        )}
        {hasButtons && !ordering && (
          <span className="absolute end-2 top-1/2 flex -translate-y-1/2 items-center gap-1">
            <button
              type="button"
              tabIndex={-1}
              onKeyDown={betweenButtons}
              onClick={() => setSettings({ pinnedNav: togglePin(pinnedNav, item.to) })}
              aria-pressed={kind === "section" ? isPinned : undefined}
              aria-label={pinLabel}
              title={pinLabel}
              className={buttonClass}
            >
              {isPinned ? <PinOff size={14} aria-hidden /> : <Pin size={14} aria-hidden />}
            </button>
            {kind === "section" && (
              <button
                type="button"
                tabIndex={-1}
                onKeyDown={betweenButtons}
                onClick={() => {
                  const next = toggleHidden(hiddenNav, pinnedNav, item.to);
                  setSettings({ hiddenNav: next.hidden, pinnedNav: next.pinned });
                }}
                aria-label={tr("nav_hide_item", { name: label })}
                title={tr("nav_hide")}
                className={buttonClass}
              >
                <EyeOff size={14} aria-hidden />
              </button>
            )}
          </span>
        )}
      </li>
    );
  };

  return (
    <aside
      data-testid="desktop-sidebar"
      data-collapsed={collapsed ? "true" : "false"}
      className={`shell-sidebar hidden min-h-0 shrink-0 flex-col transition-[width] duration-200 md:flex ${collapsed ? "w-[5rem]" : "w-[17rem]"}`}
    >
      <div className={`flex h-[5.5rem] shrink-0 items-center ${collapsed ? "justify-center px-2" : "gap-2 ps-6 pe-3"}`}>
        <Link
          to="/faq?tab=about"
          aria-label={collapsed ? tr("app_version_short", { version: __APP_VERSION__ }) : undefined}
          title={tr("about")}
          className={`flex min-w-0 items-center gap-3 rounded-full ${collapsed ? "justify-center" : "flex-1"}`}
        >
          <AppLogo className={`shrink-0 rounded-[22%] ${collapsed ? "h-[34px] w-[34px]" : "h-[38px] w-[38px]"}`} />
          {!collapsed && (
            <span className="min-w-0">
              <span className="block truncate text-[1.25rem] leading-tight font-semibold tracking-[-0.02em]">PS4Upload</span>
              <span className="block truncate text-[0.6875rem] font-medium tabular-nums tracking-[0.01em] text-[var(--color-muted)]" dir="ltr" aria-hidden>
                v{__APP_VERSION__}
              </span>
              <span className="sr-only">{tr("app_version_short", { version: __APP_VERSION__ })}</span>
            </span>
          )}
        </Link>
        {!collapsed && (
          <button
            type="button"
            onClick={toggleCollapsed}
            aria-label={tr("sidebar_collapse")}
            title={tr("sidebar_collapse")}
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface)] hover:text-[var(--color-text)]"
          >
            <ChevronLeft size={18} aria-hidden className="rtl:rotate-180" />
          </button>
        )}
      </div>

      <ConsoleSwitcher collapsed={collapsed} />

      <nav aria-label={tr("nav_label")} className="min-h-0 flex-1 overflow-y-auto overflow-x-hidden px-4 py-3 [overscroll-behavior:contain]">
        <ul className="space-y-1">{arranged.top.map((item) => renderItem(item, isArrangeable(item.to) ? "section" : "fixed"))}</ul>
        {arranged.pinned.length > 0 && (
          <section data-testid="nav-pinned" className="mt-5">
            {collapsed ? (
              <div aria-hidden className="mx-3 mb-3 border-t border-[var(--color-border)]" />
            ) : (
              <div className="flex items-center justify-between gap-2 px-2 pb-2">
                <h2 className="text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">
                  {tr("nav_section_pinned")}
                </h2>
                {arranged.pinned.length > 1 && (
                  <button
                    type="button"
                    onClick={() => setEditingPins((v) => !v)}
                    aria-pressed={editingPins}
                    className="rounded-full px-2 text-xs font-medium text-[var(--color-accent)] hover:bg-[var(--color-surface-3)] [@media(pointer:coarse)]:min-h-11 [@media(pointer:coarse)]:px-4"
                  >
                    {editingPins ? tr("nav_pinned_done") : tr("nav_pinned_edit")}
                  </button>
                )}
              </div>
            )}
            <ul className="space-y-1">{arranged.pinned.map((item) => renderItem(item, "pinned"))}</ul>
          </section>
        )}
        <ul className="mt-5 space-y-1">{BELOW_PINNED_NAV_ITEMS.map((item) => renderItem(item, "fixed"))}</ul>
        {arranged.groups.map((group) => {
          const open = collapsed || !closed.includes(group.section);
          return (
            <section key={group.section} className="mt-5">
              {collapsed ? (
                <div aria-hidden className="mx-3 mb-3 border-t border-[var(--color-border)]" />
              ) : (
                <button
                  type="button"
                  onClick={() => toggleSection(group.section)}
                  aria-expanded={open}
                  className="flex w-full items-center gap-1 rounded-full px-2 pb-2 text-start text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)] hover:text-[var(--color-text)]"
                >
                  <span className="min-w-0 flex-1 truncate">{tr(group.section)}</span>
                  {open ? <ChevronDown size={12} aria-hidden /> : <ChevronRight size={12} aria-hidden className="rtl:rotate-180" />}
                </button>
              )}
              {open && <ul className="space-y-1">{group.items.map((item) => renderItem(item, "section"))}</ul>}
            </section>
          );
        })}
        {hiddenCount > 0 && !collapsed && (
          <NavLink
            to={MORE_ROUTE}
            className="mt-4 block rounded-full px-4 py-2 text-[0.6875rem] text-[var(--color-muted)] hover:bg-[var(--color-surface)] hover:text-[var(--color-text)]"
          >
            {tr("nav_hidden_count", { count: hiddenCount })}
          </NavLink>
        )}
      </nav>

      <div className={`flex shrink-0 items-center px-4 pb-4 pt-2 ${collapsed ? "flex-col gap-1" : "gap-1"}`}>
        <NavLink
          to={MORE_ROUTE}
          title={tr("more_intro")}
          aria-label={collapsed ? tr("nav_more") : undefined}
          className={`flex h-9 items-center rounded-[var(--radius-field)] text-[0.875rem] text-[var(--color-text)] hover:bg-[var(--color-surface)] ${
            collapsed ? "w-11 justify-center" : "min-w-0 flex-1 gap-3 px-4"
          }`}
        >
          <LayoutGrid size={19} strokeWidth={1.7} className="text-[var(--color-muted)]" aria-hidden />
          {!collapsed && <span className="truncate">{tr("nav_more")}</span>}
        </NavLink>
        {collapsed && (
          <button
            type="button"
            onClick={toggleCollapsed}
            aria-label={tr("sidebar_expand")}
            title={tr("sidebar_expand")}
            className="flex h-10 w-10 items-center justify-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface)] hover:text-[var(--color-text)]"
          >
            <ChevronRight size={18} aria-hidden className="rtl:rotate-180" />
          </button>
        )}
      </div>
    </aside>
  );
}

/** A phone's floating bar: five screens and More. */
function PhoneNav() {
  const tr = useTr();
  const hiddenNav = useSettings((s) => s.hiddenNav);
  const hasUpdate = useSettingsDot();
  const items = PHONE_NAV_ROUTES.filter((to) => !hiddenNav.includes(to))
    .map((to) => ALL_NAV_ITEMS.find((i) => i.to === to))
    .filter((i): i is NavItem => !!i);
  return (
    <nav
      aria-label={tr("nav_label")}
      data-bottom-nav
      className="glass-float elev-2 fixed inset-x-3 bottom-[calc(var(--safe-bottom)_+_var(--nav-bar-gap))] z-40 flex h-(--nav-bar-h) items-stretch justify-around gap-0.5 rounded-full p-1 md:hidden"
    >
      {[...items, { to: MORE_ROUTE, key: "nav_more", icon: LayoutGrid }].map((item) => {
        const Icon = item.icon;
        const dot = item.to === MORE_ROUTE && hasUpdate;
        return (
          <NavLink
            key={item.to}
            to={item.to}
            className="nav-pill relative flex min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-full text-[0.6875rem] font-medium [container-type:inline-size]"
          >
            <span className="relative" aria-hidden>
              <Icon size={21} strokeWidth={1.8} className="nav-pill-icon" />
              {dot && <span className="absolute end-0 top-0 h-2 w-2 rounded-full bg-[var(--color-accent)] ring-2 ring-[var(--color-float)]" />}
            </span>
            <span className="max-w-full truncate text-[min(0.6875rem,17.5cqw)] tracking-tight">{tr(item.to === "/play" ? "nav_play_short" : item.key)}</span>
          </NavLink>
        );
      })}
    </nav>
  );
}

/**
 * The window: the sidebar beside the screen on a desktop, with the top bar's buttons above the
 * screen and the status line under it. On a phone: a bar with the PS4 on show and the way to
 * another on top, and a floating bar of screens at the bottom.
 */
export default function AppShell({ children }: { children: ReactNode }) {
  const anyRunning = useRunning().length > 0;
  useTrayApply();
  useConsoleStatusPolling();
  useMeshSync();
  useUpdateChecks();
  useAgentMcpNotice();
  usePlayTimeTracking();
  // Minion on the PS4: off again if it came back on by itself; its language the app's.
  useTendPs4Minion();
  // A PS4 that went silent right after a helper send: said once, and on Connection.
  useHelperSilenceWatch();
  // A saved PS4 that answers at a new address is offered (ShellBanners).
  useMovedConsoleWatch();
  // A .pkg file or a ps4upload:// link the app was opened with.
  useOpenedWithApp();
  // The engine's upload switches (Settings › Uploads), so what the app adds follows them.
  useUploadSettingsLoad();
  const tvFrame = useTvFrame();
  if (tvFrame) {
    return (
      <div className="flex h-full flex-col" data-tv-frame>
        <SkipNav />
        <main id="main" tabIndex={-1} className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden safe-top outline-none">
          <div className="px-4 pt-4 sm:px-10">
            <TvHomeButton />
          </div>
          {children}
        </main>
        <Toaster />
        <RemotePlayHost />
        <AndroidPipPicture />
        <LiveAnnouncer />
        <PhoneFiles />
        <DeviceDialogs />
      </div>
    );
  }
  return (
    <div className={`${anyRunning ? "has-run-pill " : ""}flex h-full flex-col text-[var(--color-text)]`}>
      <SkipNav />
      <PhoneTopBar />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          <DesktopTopRow />
          <UpdateBanner />
          <ShellBanners />
          <RemotePlayBanner />
          <JoinBanner />
          <TvModeReturnBar />
          {/* Each screen is its own scroll area inside (layout/KeptScreens). */}
          <main id="main" tabIndex={-1} className="flex min-h-0 flex-1 flex-col overflow-hidden outline-none">
            {children}
          </main>
        </div>
      </div>
      <StatusBar />
      <PhoneRunningPill />
      <RemotePlayMini />
      <RemotePlayHost />
      <AndroidPipPicture />
      <Toaster />
      <CommandPalette />
      <ShortcutsOverlay />
      <LiveAnnouncer />
      <PickedFilesBar />
      <PhoneFiles />
      <WhatsNewOnLaunch />
      <UpdateFinishing />
      <PhoneNav />
      <DeviceDialogs />
      <SelfPlayWatch />
    </div>
  );
}
