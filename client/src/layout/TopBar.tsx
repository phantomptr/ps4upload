/**
 * The row above every screen: Back and Forward, a tab per saved PS4 (the one on show is the
 * filled pill, with its menu), the "+" that adds one, then search (the command palette), reload,
 * notifications and the theme switch. On a phone: the app's name, reload and notifications, and
 * the console tabs on a row of their own.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { useEdgeFade } from "../lib/edgeFade";
import { createPortal } from "react-dom";
import { useLocation, useNavigate, useNavigationType } from "react-router";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Moon,
  Pencil,
  Plus,
  RotateCw,
  Search,
  Settings2,
  Sun,
  Trash2,
  X,
} from "lucide-react";
import { useTr } from "../state/lang";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { forgetConsole } from "../state/forgetConsole";
import { lightColor, lightKey, recheckConsoles, useConsoleRuntime } from "../state/consoleStatus";
import { isDarkTheme, resolveTheme, useSettings } from "../state/settings";
import { useWorkRunning } from "../state/workRunning";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { openCommandPalette } from "../components/CommandPalette";
import { useConfirm } from "../components/ConfirmDialog";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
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

/** A PS4's light as a dot, with its words for a screen reader. */
export function ConsoleDot({ addr, size = 8 }: { addr: string; size?: number }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  return (
    <>
      <span
        aria-hidden
        data-light={light}
        className="inline-block shrink-0 rounded-full"
        style={{ width: size, height: size, background: lightColor(light) }}
      />
      <span className="sr-only">{tr(lightKey(light))}</span>
    </>
  );
}

interface MenuItem {
  label: string;
  icon: typeof Pencil;
  onSelect: () => void;
  disabled?: boolean;
  danger?: boolean;
}

/** A console tab's menu, on <body>: the strip scrolls sideways and would clip it. */
function TabMenu({ anchor, items, onClose }: { anchor: HTMLElement; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  // Android's Back closes the menu first.
  useBackDismiss(true, onClose);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const a = anchor.getBoundingClientRect();
    const m = el.getBoundingClientRect();
    const left = Math.max(8, Math.min(a.left, window.innerWidth - m.width - 8));
    setPos({ left, top: a.bottom + 4 });
    el.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  }, [anchor]);
  useEffect(() => {
    const outside = (e: Event) => {
      const t = e.target instanceof Node ? e.target : null;
      if (t && (ref.current?.contains(t) || anchor.contains(t))) return;
      onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
        anchor.focus();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", key);
    window.addEventListener("resize", onClose);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", key);
      window.removeEventListener("resize", onClose);
    };
  }, [anchor, onClose]);
  return createPortal(
    <div
      ref={ref}
      role="menu"
      data-testid="console-tab-menu"
      className="glass-float elev-2 fixed z-50 w-max min-w-[11rem] max-w-[calc(100vw-1rem)] rounded-[var(--radius-card)] p-1.5"
      style={pos ? { left: pos.left, top: pos.top } : { left: 0, top: 0, visibility: "hidden" }}
    >
      {items.map((it) => {
        const Icon = it.icon;
        return (
          <button
            key={it.label}
            type="button"
            role="menuitem"
            disabled={it.disabled}
            onClick={() => {
              onClose();
              it.onSelect();
            }}
            className={`flex w-full items-center gap-2.5 rounded-[var(--radius-field)] px-3 py-2 text-start text-sm hover:bg-[var(--color-surface-3)] disabled:cursor-not-allowed disabled:opacity-40 ${
              it.danger ? "text-[var(--color-bad)]" : ""
            }`}
          >
            <Icon size={15} aria-hidden className="shrink-0" />
            {it.label}
          </button>
        );
      })}
    </div>,
    document.body,
  );
}

function ConsoleTab({
  c,
  active,
  menuOpen,
  onSelect,
  onMenu,
}: {
  c: SavedConsole;
  active: boolean;
  menuOpen: boolean;
  onSelect: () => void;
  onMenu: (anchor: HTMLElement) => void;
}) {
  const tr = useTr();
  const name = c.name || tr("ps4_default_name");
  return (
    <div
      data-console-tab={c.addr}
      className={`chip flex min-h-9 max-w-[14rem] shrink-0 items-stretch text-sm ${active ? "is-active" : ""}`}
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu(e.currentTarget);
      }}
    >
      <button
        type="button"
        onClick={onSelect}
        title={`${name} — ${c.addr}`}
        aria-current={active ? "page" : undefined}
        className={`flex min-w-0 flex-1 items-center gap-2 rounded-full ps-3.5 ${active ? "pe-1" : "pe-3.5"}`}
      >
        <ConsoleDot addr={c.addr} />
        <span className="truncate" dir="auto">
          {name}
        </span>
      </button>
      {active && (
        <button
          type="button"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          aria-label={tr("console_tab_menu", { name })}
          title={tr("console_tab_menu", { name })}
          onClick={(e) => onMenu(e.currentTarget)}
          className="grid w-9 shrink-0 place-items-center self-stretch rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
        >
          <ChevronDown size={14} aria-hidden />
        </button>
      )}
    </div>
  );
}

/** One tab per saved PS4, and the "+" that adds one in place. */
export function ConsoleTabs() {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);
  const add = useConsolesStore((s) => s.add);
  const rename = useConsolesStore((s) => s.rename);
  const move = useConsolesStore((s) => s.move);
  const [menu, setMenu] = useState<{ addr: string; anchor: HTMLElement } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [ip, setIp] = useState("");
  const [name, setName] = useState("");
  const [bad, setBad] = useState(false);
  const { confirm, dialog } = useConfirm();
  const rtl = typeof document !== "undefined" && document.documentElement.dir === "rtl";
  // A strip wider than its room fades at the cut edge instead of ending mid-name.
  const stripRef = useRef<HTMLDivElement | null>(null);
  useEdgeFade(stripRef, `${consoles.length}:${adding}:${renaming ?? ""}`);

  const submitAdd = () => {
    const check = checkConsoleAddress(ip);
    if (!check.ok) {
      setBad(true);
      return;
    }
    add(check.addr, name);
    setAdding(false);
    setIp("");
    setName("");
    setBad(false);
    void recheckConsoles();
  };

  const menuIndex = menu ? consoles.findIndex((c) => c.addr === menu.addr) : -1;
  const menuConsole = menuIndex >= 0 ? consoles[menuIndex] : null;
  const menuItems: MenuItem[] = menuConsole
    ? [
        { label: tr("rename"), icon: Pencil, onSelect: () => setRenaming(menuConsole.addr) },
        ...(consoles.length > 1
          ? [
              {
                label: tr("console_tab_move_left"),
                icon: rtl ? ChevronRight : ChevronLeft,
                disabled: menuIndex === 0,
                onSelect: () => move(menuIndex, menuIndex - 1),
              },
              {
                label: tr("console_tab_move_right"),
                icon: rtl ? ChevronLeft : ChevronRight,
                disabled: menuIndex === consoles.length - 1,
                onSelect: () => move(menuIndex, menuIndex + 1),
              },
            ]
          : []),
        { label: tr("console_card_manage"), icon: Settings2, onSelect: () => navigate("/connection") },
        {
          label: tr("remove"),
          icon: Trash2,
          danger: true,
          onSelect: () =>
            void (async () => {
              const label = menuConsole.name || tr("ps4_default_name");
              const ok = await confirm({
                title: tr("console_tab_remove_title", { name: label }),
                body: tr("console_tab_remove_body"),
                confirmLabel: tr("remove"),
                danger: true,
              });
              if (ok) forgetConsole(menuConsole.addr);
            })(),
        },
      ]
    : [];

  return (
    <>
      <div ref={stripRef} className="fade-x relative flex min-w-0 select-none items-center gap-2 overflow-x-auto px-1 py-1.5" data-console-strip="">
        {consoles.map((c) =>
          renaming === c.addr ? (
            <ConsoleNameEditor
              key={c.addr}
              name={c.name ?? ""}
              onSave={(n) => {
                rename(c.addr, n);
                setRenaming(null);
              }}
              onCancel={() => setRenaming(null)}
            />
          ) : (
            <ConsoleTab
              key={c.addr}
              c={c}
              active={c.addr === selected}
              menuOpen={menu?.addr === c.addr}
              onSelect={() => {
                setMenu(null);
                select(c.addr);
              }}
              onMenu={(anchor) => setMenu((m) => (m?.addr === c.addr ? null : { addr: c.addr, anchor }))}
            />
          ),
        )}
        {adding ? (
          <div className="flex shrink-0 items-center gap-1 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-1.5 py-1">
            <input
              autoFocus
              value={ip}
              onChange={(e) => {
                setIp(e.target.value);
                setBad(false);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") submitAdd();
                if (e.key === "Escape") setAdding(false);
              }}
              placeholder={tr("console_tab_ip")}
              aria-label={tr("console_tab_ip")}
              aria-invalid={bad || undefined}
              inputMode="url"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              dir="ltr"
              className={`w-32 rounded-full bg-[var(--color-surface)] px-3 py-1 text-sm outline-none ${
                bad ? "ring-1 ring-[var(--color-bad)]" : ""
              }`}
            />
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") submitAdd();
                if (e.key === "Escape") setAdding(false);
              }}
              placeholder={tr("console_name_optional")}
              aria-label={tr("console_name_optional")}
              className="w-32 rounded-full bg-[var(--color-surface)] px-3 py-1 text-sm outline-none"
            />
            <button
              type="button"
              onClick={submitAdd}
              aria-label={tr("add")}
              title={tr("add")}
              className="rounded-full p-1 text-[var(--color-good)] hover:bg-[var(--color-surface-3)]"
            >
              <Check size={16} aria-hidden />
            </button>
            <button
              type="button"
              onClick={() => setAdding(false)}
              aria-label={tr("cancel")}
              title={tr("cancel")}
              className="rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
            >
              <X size={16} aria-hidden />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => setAdding(true)}
            aria-label={tr("console_tab_add")}
            title={tr("console_tab_add")}
            data-testid="console-tab-add"
            className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-dashed border-[var(--color-border-strong)] text-[var(--color-muted)] hover:bg-[var(--color-surface)] hover:text-[var(--color-text)]"
          >
            <Plus size={16} aria-hidden />
          </button>
        )}
      </div>
      {menu && menuConsole && <TabMenu anchor={menu.anchor} items={menuItems} onClose={() => setMenu(null)} />}
      {dialog && typeof document !== "undefined" && createPortal(dialog, document.body)}
    </>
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
  const sharesRow = useConsolesStore((s) => s.consoles.length > 1);
  const fold = sharesRow
    ? { box: "max-xl:w-11 max-xl:justify-center max-xl:px-0", text: "max-xl:hidden" }
    : { box: "max-[1120px]:w-11 max-[1120px]:justify-center max-[1120px]:px-0", text: "max-[1120px]:hidden" };
  const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
  return (
    <div className="hidden shrink-0 items-center gap-2.5 md:flex">
      <button
        type="button"
        onClick={openCommandPalette}
        aria-label={tr("cmd_open")}
        title={tr("cmd_open")}
        aria-keyshortcuts="Control+K Meta+K"
        className={`flex h-11 w-60 items-center gap-2.5 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 text-sm text-[var(--color-muted)] shadow-[var(--edge-highlight),var(--shadow-1)] transition-colors hover:bg-[var(--color-float)] ${fold.box}`}
      >
        <Search size={17} className="shrink-0 text-[var(--color-text)]" aria-hidden />
        <span className={`min-w-0 flex-1 truncate text-start ${fold.text}`}>{tr("topbar_search")}</span>
        <kbd className={`rounded-full border border-[var(--color-border)] px-2 py-0.5 font-sans text-[0.625rem] ${fold.text}`}>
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
      <div className="min-w-0 flex-1">
        <ConsoleTabs />
      </div>
      <TopBarActions />
    </div>
  );
}

/** A phone's bar: the app's name, reload and notifications, then the console tabs. */
export function PhoneTopBar() {
  return (
    <div data-top-bar="" className="shrink-0 px-3 pt-[calc(var(--safe-top)_+_0.5rem)] md:hidden">
      <div className="flex items-center gap-2.5">
        <img src="./logo-square.png" alt="" className="h-7 w-7 shrink-0 rounded-lg" />
        <span className="shrink-0 whitespace-nowrap text-base font-semibold tracking-[-0.02em]">PS4Upload</span>
        <div className="ms-auto flex items-center gap-2">
          <ReloadButton />
          <NotificationInbox />
        </div>
      </div>
      <ConsoleTabs />
    </div>
  );
}
