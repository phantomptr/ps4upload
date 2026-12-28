/**
 * The row above every screen: Back and Forward, then search (the command palette), reload,
 * notifications and the theme switch. On a phone: the PS4 on show and the way to another
 * (layout/ConsoleSwitcher; the app's name until there is one), reload and notifications.
 */
import { AppLogo } from "../components/AppLogo";
import { useEffect, useState } from "react";
import { useLocation, useNavigate, useNavigationType } from "react-router";
import { ArrowLeft, ArrowRight, Moon, Plus, RotateCw, Search, Sun } from "lucide-react";
import { useTr } from "../state/lang";
import { useConsolesStore } from "../state/consoles";
import { recheckConsoles } from "../state/consoleStatus";
import { isDarkTheme, resolveTheme, useSettings } from "../state/settings";
import { useWorkRunning } from "../state/workRunning";
import { openCommandPalette } from "../components/CommandPalette";
import { useConfirm } from "../components/ConfirmDialog";
import { ConsoleSwitcherBar } from "./ConsoleSwitcher";
import { NotificationInbox } from "./NotificationInbox";
import { UpdateCheckButton } from "./UpdateCheckButton";

function historyIndex(): number | null {
  const v = (window.history.state as { idx?: unknown } | null)?.idx;
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}

/** Back and Forward through the screens opened in this window. */
export function NavigationControls() {
  const tr = useTr();
  const navigate = useNavigate();
  const location = useLocation();
  const type = useNavigationType();
  const [position, setPosition] = useState(() => historyIndex() ?? 0);
  const [furthest, setFurthest] = useState(() => historyIndex() ?? 0);
  useEffect(() => {
    const i = historyIndex();
    if (i === null) return;
    setPosition(i);
    setFurthest((prev) => (type === "PUSH" ? i : Math.max(prev, i)));
  }, [location.key, type]);
  const btn =
    "inline-flex h-8 w-8 items-center justify-center rounded-full text-[var(--color-text)] transition-colors hover:bg-[var(--color-surface-3)] disabled:cursor-not-allowed disabled:opacity-35";
  return (
    <nav
      aria-label={tr("navigation_history")}
      className="flex shrink-0 items-center gap-0.5 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-1 shadow-[var(--edge-highlight),var(--shadow-1)]"
    >
      <button
        type="button"
        aria-label={tr("navigation_back")}
        title={tr("navigation_back")}
        disabled={position <= 0}
        onClick={() => navigate(-1)}
        className={btn}
      >
        <ArrowLeft size={16} className="rtl:rotate-180" aria-hidden />
      </button>
      <button
        type="button"
        aria-label={tr("navigation_forward")}
        title={tr("navigation_forward")}
        disabled={position >= furthest}
        onClick={() => navigate(1)}
        className={btn}
      >
        <ArrowRight size={16} className="rtl:rotate-180" aria-hidden />
      </button>
    </nav>
  );
}

/** Reload the app; asks first while a job runs (its progress would leave this window). */
export function ReloadButton({ testId = "reload-page" }: { testId?: string } = {}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const running = useWorkRunning();
  const reload = async () => {
    void recheckConsoles();
    if (running) {
      const ok = await confirm({
        title: tr("topbar_reload_confirm_title"),
        body: tr("topbar_reload_confirm_body"),
        confirmLabel: tr("topbar_reload_page"),
      });
      if (!ok) return;
    }
    window.location.reload();
  };
  return (
    <>
      <button
        type="button"
        onClick={() => void reload()}
        aria-label={tr("topbar_reload_page")}
        title={tr("topbar_reload_page")}
        className="icon-orb-button"
        data-testid={testId}
      >
        <RotateCw size={18} aria-hidden />
      </button>
      {dialog}
    </>
  );
}

/** Light or dark. With `label`, a button with words (More); else the top bar's icon. */
export function ThemeButton({ label: words }: { label?: string } = {}) {
  const tr = useTr();
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);
  const systemLight =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-color-scheme: light)").matches
      : false;
  const shown = resolveTheme(theme, systemLight);
  const dark = isDarkTheme(shown);
  const label = tr("switch_theme", { current: tr(`theme_${shown}`) });
  return (
    <button
      type="button"
      onClick={() => setSettings({ theme: dark ? "light" : "dark" })}
      aria-label={label}
      title={label}
      className={words ? "chip h-11 gap-2 px-4 text-sm font-medium" : "icon-orb-button"}
    >
      {dark ? <Sun size={18} aria-hidden /> : <Moon size={18} aria-hidden />}
      {words}
    </button>
  );
}

/** The right end of the desktop row: search, reload, notifications, theme. */
export function TopBarActions() {
  const tr = useTr();
  const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
  return (
    <div className="hidden shrink-0 items-center gap-2.5 md:flex">
      <button
        type="button"
        onClick={openCommandPalette}
        aria-label={tr("cmd_open")}
        title={tr("cmd_open")}
        aria-keyshortcuts="Control+K Meta+K"
        className="flex h-11 w-60 items-center gap-2.5 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 text-sm text-[var(--color-muted)] shadow-[var(--edge-highlight),var(--shadow-1)] transition-colors hover:bg-[var(--color-float)] max-lg:w-11 max-lg:justify-center max-lg:px-0"
      >
        <Search size={17} className="shrink-0 text-[var(--color-text)]" aria-hidden />
        <span className="min-w-0 flex-1 truncate text-start max-lg:hidden">{tr("topbar_search")}</span>
        <kbd className="rounded-full border border-[var(--color-border)] px-2 py-0.5 font-sans text-[0.625rem] max-lg:hidden">
          {mac ? "⌘K" : "Ctrl K"}
        </kbd>
      </button>
      <ReloadButton />
      <UpdateCheckButton />
      <NotificationInbox />
      <ThemeButton />
    </div>
  );
}

/** The desktop row above the screen. */
export function DesktopTopRow() {
  return (
    <div
      data-top-row=""
      className="hidden min-w-0 items-center gap-3 px-6 pt-[calc(var(--safe-top)_+_1rem)] md:flex"
    >
      <NavigationControls />
      <div className="flex-1" />
      <TopBarActions />
    </div>
  );
}

/** A phone's bar: the PS4 on show and the way to another, reload and notifications. The app's own
 *  name until there is a PS4, with the button that adds the first. */
export function PhoneTopBar() {
  const tr = useTr();
  const navigate = useNavigate();
  const hasConsole = useConsolesStore((s) => s.consoles.length > 0);
  return (
    <div data-top-bar="" className="shrink-0 px-3 pb-1 pt-[calc(var(--safe-top)_+_0.5rem)] md:hidden">
      <div className="flex items-center gap-2">
        {hasConsole ? (
          <ConsoleSwitcherBar />
        ) : (
          <>
            <AppLogo className="h-7 w-7 shrink-0 rounded-lg" />
            <span className="shrink-0 whitespace-nowrap text-base font-semibold tracking-[-0.02em]">PS4Upload</span>
          </>
        )}
        <div className="ms-auto flex shrink-0 items-center gap-2">
          {!hasConsole && (
            <button
              type="button"
              onClick={() => void navigate("/connection?add=1")}
              aria-label={tr("console_card_add")}
              title={tr("console_card_add")}
              className="icon-orb-button"
              data-testid="roster-add"
            >
              <Plus size={18} aria-hidden />
            </button>
          )}
          <ReloadButton />
          <NotificationInbox />
        </div>
      </div>
    </div>
  );
}
