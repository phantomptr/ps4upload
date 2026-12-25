import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";
import { ArrowDown, ArrowUp, Check, ChevronDown, ListOrdered, MoreHorizontal, Pencil, Plus, Trash2 } from "lucide-react";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
import { Dialog } from "../components/Dialog";
import { MenuList, type MenuItem } from "../components/Menu";
import { hostOf } from "../lib/addr";
import { typingIn } from "../lib/room/voiceControls";
import { useRemoveConsole } from "../lib/useRemoveConsole";
import { useMedia } from "../screens/Play/immersive";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { ConsoleAvatar, listedName, useConsoleNow } from "./ConsoleAvatar";
import { ManageConsolesModal } from "./ManageConsolesModal";
import { dropTarget, isDrag, moveTarget } from "./consoleTabOrder";

/**
 * The one place that shows which PS4 the app works with, and switches to another (14.0.0).
 *
 * On a computer it is the list at the top of the sidebar: every PS4 with its badge, its name and
 * what it is doing, and one click switches. The folded sidebar shows the badges. On a phone the PS4
 * on show takes the app's name's place in the top bar, with the others' badges beside it, one tap
 * each; tapping its name opens the whole list.
 *
 * Every PS4's uploads and installs go on whichever one is on show. A row's menu (its dots, or a
 * right-click) renames, moves and removes a PS4; with a mouse a row can also be dragged to its
 * place. The order is the saved list's own and is kept.
 */

const cardLink = (addr: string) => `/connection?console=${encodeURIComponent(addr)}`;
const ADD_LINK = "/connection?add=1";

/** A PS4's menu, on <body>: the list scrolls, which clips anything hung inside it. */
function RowMenu({ anchor, label, items, onClose }: { anchor: HTMLElement; label: string; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const openedAt = useRef(0);
  // Placed before paint: under the row, slid back inside the window, above the row when there is no
  // room below (a landscape phone).
  useLayoutEffect(() => {
    openedAt.current = performance.now();
    const el = ref.current;
    if (!el) return;
    const a = anchor.getBoundingClientRect();
    const m = el.getBoundingClientRect();
    const margin = 8;
    const below = a.bottom + 4;
    const above = a.top - 4 - m.height;
    const top =
      below + m.height <= window.innerHeight - margin
        ? below
        : above >= margin
          ? above
          : Math.max(margin, window.innerHeight - margin - m.height);
    setPos({ left: Math.max(margin, Math.min(a.left, window.innerWidth - m.width - margin)), top });
  }, [anchor]);
  useEffect(() => {
    // A press anywhere else closes it. Not one on what it hangs from: that press toggles it.
    const outside = (e: Event) => {
      const t = e.target instanceof Node ? e.target : null;
      if (t && (ref.current?.contains(t) || anchor.contains(t))) return;
      onClose();
    };
    // The row moves under a menu that stays put: close on anything that moves it. Scroll events
    // arrive a frame late: a list still settling when the menu was asked for must not close it.
    const moved = (e: Event) => {
      if (e.target instanceof Node && ref.current?.contains(e.target)) return;
      if (e.type === "scroll" && performance.now() - openedAt.current < 250) return;
      onClose();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", moved);
    window.addEventListener("scroll", moved, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", moved);
      window.removeEventListener("scroll", moved, true);
    };
  }, [anchor, onClose]);
  return createPortal(
    <MenuList
      boxRef={ref}
      label={label}
      items={items}
      onClose={onClose}
      testId="console-menu"
      className="glass-float elev-2 fixed z-50 max-h-[calc(100vh-1rem)] w-max min-w-[11rem] max-w-[calc(100vw-1rem)] overflow-y-auto rounded-[var(--radius-card)] p-1.5"
      // Not `visibility: hidden` until it is placed: its first item takes the focus before that.
      style={pos ?? { left: 0, top: 0, opacity: 0 }}
    />,
    document.body,
  );
}

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** A PS4's menu. Pure, so it is tested without a browser. A move at the edge is disabled. */
export function consoleMenuItems({
  tr,
  index,
  count,
  onRename,
  onMove,
  onAdd,
  onManage,
  onRemove,
}: {
  tr: Tr;
  /** The PS4's place in the list, and how many there are. */
  index: number;
  count: number;
  onRename: () => void;
  onMove: (to: number) => void;
  onAdd: () => void;
  onManage: () => void;
  onRemove: () => void;
}): MenuItem[] {
  const move = (side: "up" | "down"): MenuItem => {
    const to = moveTarget(index, count, side === "up" ? "left" : "right", false);
    return {
      label: tr(side === "up" ? "roster_move_up" : "roster_move_down"),
      icon: side === "up" ? <ArrowUp size={14} aria-hidden /> : <ArrowDown size={14} aria-hidden />,
      disabled: to === null,
      onSelect: () => {
        if (to !== null) onMove(to);
      },
      testId: `console-move-${side}`,
    };
  };
  return [
    { label: tr("rename"), icon: <Pencil size={14} aria-hidden />, onSelect: onRename, testId: "console-rename" },
    ...(count > 1 ? [move("up"), move("down")] : []),
    { label: tr("console_card_add"), icon: <Plus size={14} aria-hidden />, onSelect: onAdd, testId: "roster-add" },
    { label: tr("console_card_manage"), icon: <ListOrdered size={14} aria-hidden />, onSelect: onManage, testId: "roster-manage" },
    {
      label: tr("remove"),
      icon: <Trash2 size={14} aria-hidden />,
      destructive: true,
      separator: true,
      // Asked first, always.
      onSelect: onRemove,
      testId: "console-remove",
    },
  ];
}

/** Alt and a number picks that PS4, on any screen: its place in the list, or null. */
export function consoleShortcut(e: Pick<KeyboardEvent, "altKey" | "ctrlKey" | "metaKey" | "shiftKey" | "code">): number | null {
  if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return null;
  const m = /^Digit([1-9])$/.exec(e.code);
  return m ? Number(m[1]) - 1 : null;
}

/** Not while typing (Alt makes characters on a Mac), and not while a stream holds the keyboard. */
function useConsoleShortcuts(consoles: SavedConsole[], pick: (addr: string) => void) {
  const latest = useRef({ consoles, pick });
  useEffect(() => {
    latest.current = { consoles, pick };
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const at = consoleShortcut(e);
      if (at === null || e.defaultPrevented || e.repeat || typingIn(e.target) || document.pointerLockElement) return;
      const { consoles: list, pick: go } = latest.current;
      if (list.length < 2 || !list[at]) return;
      e.preventDefault();
      go(list[at].addr);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** What a PS4's tooltip says besides its name: its address, its helper's version. */
function useDetails(addr: string): string {
  const tr = useTr();
  const { status } = useConsoleRuntime(addr);
  const helper = status?.helperVersion;
  return [hostOf(addr), helper ? tr("status_helper_version", { version: helper }) : ""].filter(Boolean).join("\n");
}

/** How long a finger rests on a row before its menu opens. */
const HOLD_MS = 500;

/** A long press on a touch screen, by our own clock: an iPad's browser sends no `contextmenu`, and
 *  where one comes too the menu must not open twice. The click a held finger may end with is not a
 *  pick: ask `ended` first. */
function useHold(open: () => void) {
  const held = useRef<{ x: number; y: number; timer: number; done: boolean } | null>(null);
  const stop = () => window.clearTimeout(held.current?.timer);
  useEffect(() => stop, []);
  return {
    /** The browser's own long press or right-click. False: the menu is open already. */
    native: () => {
      stop();
      if (held.current?.done) return false;
      if (held.current) held.current.done = true;
      return true;
    },
    /** Whether this click only ends a hold (a keyboard's click never does). */
    ended: (e: MouseEvent) => e.detail > 0 && !!held.current?.done,
    on: {
      onPointerDown: (e: PointerEvent) => {
        stop();
        held.current = null;
        if (e.pointerType !== "touch") return;
        const at = {
          x: e.clientX,
          y: e.clientY,
          done: false,
          timer: window.setTimeout(() => {
            at.done = true;
            open();
          }, HOLD_MS),
        };
        held.current = at;
      },
      onPointerMove: (e: PointerEvent) => {
        const h = held.current;
        if (h && Math.hypot(e.clientX - h.x, e.clientY - h.y) > 10) stop();
      },
      onPointerUp: stop,
      onPointerCancel: stop,
    },
  };
}

function ConsoleRow({
  c,
  active,
  dragging,
  dropHere,
  menuOpen,
  shortcut,
  onPick,
  onMenu,
}: {
  c: SavedConsole;
  active: boolean;
  dragging: boolean;
  dropHere: boolean;
  menuOpen: boolean;
  /** Its number for Alt + number, 0 for none. */
  shortcut: number;
  onPick: () => void;
  onMenu: (anchor: HTMLElement, returnTo: HTMLElement) => void;
}) {
  const tr = useTr();
  const now = useConsoleNow(c.addr);
  const details = useDetails(c.addr);
  const ref = useRef<HTMLButtonElement | null>(null);
  const name = listedName(c, tr);
  const label = active ? name : tr("console_switch_to", { name });
  const row = useRef<HTMLLIElement | null>(null);
  const openMenu = () => {
    if (row.current) onMenu(row.current, ref.current ?? row.current);
  };
  const hold = useHold(openMenu);
  return (
    <li
      ref={row}
      {...hold.on}
      data-console-tab={c.addr}
      className={`console-row ${active ? "is-active" : ""} ${dragging ? "opacity-60" : ""} ${dropHere ? "is-drop" : ""}`}
      onContextMenu={(e) => {
        e.preventDefault();
        if (hold.native()) openMenu();
      }}
      // The whole row picks, except its menu button. The button inside is for the keyboard: its
      // click comes here.
      onClick={(e: MouseEvent<HTMLElement>) => {
        if (!(e.target as HTMLElement).closest("[data-console-menu]") && !hold.ended(e)) onPick();
      }}
    >
      <button
        ref={ref}
        type="button"
        title={`${label}${shortcut && !active ? ` · Alt+${shortcut}` : ""}\n${now.text}\n${details}`}
        aria-current={active ? "true" : undefined}
        data-console-id={c.addr}
        className="flex min-w-0 flex-1 items-center gap-2.5 rounded-[inherit] text-start"
      >
        <ConsoleAvatar addr={c.addr} name={name} size={active ? 38 : 30} />
        <span className="min-w-0 flex-1">
          {/* Its own direction: in Arabic or Persian a Latin name was cut at its start. */}
          <span
            dir="auto"
            className={`block truncate rtl:[text-align:right] ${active ? "text-[0.875rem] font-semibold" : "text-[0.8125rem] font-medium"}`}
          >
            {name}
          </span>
          <span className="block truncate text-xs tabular-nums text-[var(--color-muted)]" data-testid="console-now">
            {now.text}
          </span>
        </span>
      </button>
      {/* On the PS4 on show only: on the others a click at that end is meant to switch. Their menu
          is on a right-click (a long press on a touch screen). */}
      {active && (
        <button
          type="button"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          aria-label={tr("console_tab_menu", { name })}
          title={tr("console_tab_menu", { name })}
          data-console-menu={c.addr}
          onClick={(e) => onMenu(e.currentTarget, e.currentTarget)}
          className="grid h-9 w-9 shrink-0 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
        >
          <MoreHorizontal size={16} aria-hidden />
        </button>
      )}
    </li>
  );
}

/** Adds the first PS4: what the list shows while it is empty. */
function AddFirst({ collapsed }: { collapsed: boolean }) {
  const tr = useTr();
  const navigate = useNavigate();
  return (
    <div className={collapsed ? "flex justify-center px-2" : "mx-4 mb-1"}>
      <button
        type="button"
        onClick={() => void navigate(ADD_LINK)}
        title={tr("console_card_add")}
        aria-label={tr("console_card_add")}
        data-testid="roster-add"
        className="flex min-h-12 w-full items-center justify-center gap-2 rounded-[var(--radius-card)] border border-dashed border-[var(--color-border-strong)] px-3 text-sm font-medium text-[var(--color-accent-bright)] hover:bg-[var(--color-accent-soft)]"
      >
        <Plus size={16} aria-hidden />
        {!collapsed && tr("console_card_add")}
      </button>
    </div>
  );
}

/** The sidebar's list, or its badges when the sidebar is folded. */
export function ConsoleSwitcher({ collapsed = false }: { collapsed?: boolean }) {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);
  const move = useConsolesStore((s) => s.move);
  const rename = useConsolesStore((s) => s.rename);
  const { askRemove, dialog: removeDialog } = useRemoveConsole();
  const listRef = useRef<HTMLUListElement | null>(null);
  const [managing, setManaging] = useState(false);

  const [menu, setMenu] = useState<{ addr: string; anchor: HTMLElement; returnTo: HTMLElement } | null>(null);
  const closeMenu = () => {
    // Back to the row, or a keyboard user starts again from the top of the page.
    if (menu?.returnTo.isConnected) menu.returnTo.focus();
    setMenu(null);
  };

  // The PS4 whose name is being edited in place of its row; focus returns to it afterwards.
  const [renaming, setRenaming] = useState<string | null>(null);
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    if (renaming || !refocus.current) return;
    const addr = refocus.current;
    refocus.current = null;
    listRef.current?.querySelector<HTMLElement>(`[data-console-id="${CSS.escape(addr)}"]`)?.focus();
  }, [renaming]);
  const endRename = (addr: string, name?: string) => {
    if (name !== undefined) rename(addr, name);
    refocus.current = addr;
    setRenaming(null);
  };

  // A list too long for its place: the PS4 on show stays in view.
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [selected, consoles.length, collapsed]);

  // The PS4 on show opens its own card; any other one is switched to.
  const pick = (addr: string) => {
    setMenu(null);
    if (addr === selected) void navigate(cardLink(addr));
    else select(addr);
  };
  useConsoleShortcuts(consoles, (addr) => {
    if (addr !== selected) select(addr);
  });

  const press = useRef<{ addr: string; y: number; pointer: number; dragging: boolean; to: number } | null>(null);
  const [drag, setDrag] = useState<{ addr: string; to: number } | null>(null);
  // The click that ends a drag must not also switch console.
  const swallowClick = useRef(false);
  const onPointerDown = (e: PointerEvent<HTMLElement>) => {
    // A press let go outside the list never ended here.
    press.current = null;
    setDrag(null);
    if (e.pointerType === "touch" || e.button !== 0 || consoles.length < 2 || collapsed) return;
    const target = e.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-console-tab]");
    if (!row || target.closest("[data-console-menu]")) return;
    press.current = { addr: row.dataset.consoleTab ?? "", y: e.clientY, pointer: e.pointerId, dragging: false, to: -1 };
  };
  const onPointerMove = (e: PointerEvent<HTMLElement>) => {
    const p = press.current;
    if (!p || p.pointer !== e.pointerId) return;
    if (!p.dragging) {
      if (!isDrag(p.y, e.clientY)) return;
      p.dragging = true;
      setMenu(null);
      // Moves keep coming when the pointer leaves the list.
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        // The pointer is already gone: the drag ends with the next event.
      }
    }
    const list = e.currentTarget;
    const box = list.getBoundingClientRect();
    if (e.clientY < box.top + 20) list.scrollTop -= 10;
    else if (e.clientY > box.bottom - 20) list.scrollTop += 10;
    const centers = Array.from(list.querySelectorAll<HTMLElement>("[data-console-tab]")).map((el) => {
      const r = el.getBoundingClientRect();
      return (r.top + r.bottom) / 2;
    });
    p.to = dropTarget(centers, e.clientY);
    setDrag((d) => (d?.addr === p.addr && d.to === p.to ? d : { addr: p.addr, to: p.to }));
  };
  const endPress = (e: PointerEvent<HTMLElement>, drop: boolean) => {
    const p = press.current;
    if (!p || p.pointer !== e.pointerId) return;
    press.current = null;
    if (!p.dragging) {
      // Pressed on a row and let go just beside it (a hand that slipped a pixel or two): no click
      // reaches the row, but it was meant.
      if (drop && !(e.target as HTMLElement).closest?.(`[data-console-tab="${CSS.escape(p.addr)}"]`)) pick(p.addr);
      return;
    }
    swallowClick.current = true;
    // Cleared after the click this release makes (if it makes one).
    setTimeout(() => {
      swallowClick.current = false;
    }, 0);
    const from = consoles.findIndex((x) => x.addr === p.addr);
    if (drop && from >= 0 && p.to >= 0 && p.to !== from) move(from, p.to);
    // Let go in its own place: a click that wobbled, so it picks.
    else if (drop) pick(p.addr);
    setDrag(null);
  };

  if (consoles.length === 0) return <AddFirst collapsed={collapsed} />;

  const menuIndex = menu ? consoles.findIndex((c) => c.addr === menu.addr) : -1;
  const menuConsole = menuIndex >= 0 ? consoles[menuIndex] : null;
  const menuName = menuConsole ? listedName(menuConsole, tr) : "";

  return (
    <div className={collapsed ? "px-2" : "mx-3 mb-1"} data-testid="console-switcher">
      <ul
        ref={listRef}
        aria-label={tr("console_switcher_title")}
        className={`flex select-none flex-col overflow-y-auto overflow-x-hidden [overscroll-behavior:contain] ${
          collapsed ? "max-h-[min(13rem,32vh)] items-center gap-2 py-1.5" : "max-h-[min(17rem,32vh)] gap-1 p-1"
        }`}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={(e) => endPress(e, true)}
        onPointerCancel={(e) => endPress(e, false)}
        onClickCapture={(e) => {
          if (!swallowClick.current) return;
          swallowClick.current = false;
          e.preventDefault();
          e.stopPropagation();
        }}
      >
        {consoles.map((c, index) =>
          collapsed ? (
            <li key={c.addr} className="shrink-0">
              <BadgeButton c={c} active={c.addr === selected} size={38} onPick={() => pick(c.addr)} />
            </li>
          ) : renaming === c.addr ? (
            <li key={c.addr} className="shrink-0">
              <ConsoleNameEditor
                name={c.name ?? ""}
                fallback={listedName({ addr: c.addr }, tr)}
                onSave={(name) => endRename(c.addr, name)}
                onCancel={() => endRename(c.addr)}
                className="max-w-full"
                testId="console-rename-editor"
              />
            </li>
          ) : (
            <ConsoleRow
              key={c.addr}
              c={c}
              active={c.addr === selected}
              dragging={drag?.addr === c.addr}
              dropHere={!!drag && drag.addr !== c.addr && drag.to === index}
              menuOpen={menu?.addr === c.addr}
              shortcut={consoles.length > 1 && index < 9 ? index + 1 : 0}
              onPick={() => pick(c.addr)}
              onMenu={(anchor, returnTo) => setMenu((m) => (m?.addr === c.addr ? null : { addr: c.addr, anchor, returnTo }))}
            />
          ),
        )}
      </ul>
      {menu && menuConsole && (
        <RowMenu
          key={menu.addr}
          anchor={menu.anchor}
          label={tr("console_tab_menu", { name: menuName })}
          items={consoleMenuItems({
            tr,
            index: menuIndex,
            count: consoles.length,
            onRename: () => setRenaming(menuConsole.addr),
            onMove: (to) => move(menuIndex, to),
            onAdd: () => void navigate(ADD_LINK),
            onManage: () => setManaging(true),
            onRemove: () => void askRemove({ addr: menuConsole.addr, name: menuName }),
          })}
          onClose={closeMenu}
        />
      )}
      {managing && createPortal(<ManageConsolesModal onClose={() => setManaging(false)} />, document.body)}
      {removeDialog && createPortal(removeDialog, document.body)}
    </div>
  );
}

/** A PS4 as its badge alone: one press switches. */
function BadgeButton({ c, active, size, onPick }: { c: SavedConsole; active: boolean; size: number; onPick: () => void }) {
  const tr = useTr();
  const now = useConsoleNow(c.addr);
  const name = listedName(c, tr);
  const label = active ? name : tr("console_switch_to", { name });
  return (
    <button
      type="button"
      onClick={onPick}
      aria-current={active ? "true" : undefined}
      aria-label={`${label}, ${now.text}`}
      title={`${label}\n${now.text}`}
      data-console-id={c.addr}
      className={`console-badge ${active ? "is-active" : ""}`}
    >
      <ConsoleAvatar addr={c.addr} name={name} size={size} />
    </button>
  );
}

/** The phone's: the PS4 on show by name, the others as badges, and the whole list on a tap. */
export function ConsoleSwitcherBar() {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);
  const [open, setOpen] = useState(false);
  const [managing, setManaging] = useState(false);
  // Beside the name there is room for one badge, two on a wide phone. More than that would cut the
  // name and how far an upload is: they are in the list.
  const room = useMedia("(min-width: 430px)") ? 2 : 1;
  const active = consoles.find((c) => c.addr === selected) ?? consoles[0];
  if (!active) return null;
  const others = consoles.filter((c) => c.addr !== active.addr);
  return (
    <div className="flex min-w-0 flex-1 items-center gap-1" data-testid="console-switcher-bar">
      <ActiveName c={active} open={open} onOpen={() => setOpen(true)} />
      {(others.length <= room ? others : []).map((c) => (
        <BadgeButton key={c.addr} c={c} active={false} size={32} onPick={() => select(c.addr)} />
      ))}
      {open &&
        createPortal(
          <Dialog
            title={tr("console_switcher_title")}
            onClose={() => setOpen(false)}
            footer={
              <>
                <button
                  type="button"
                  className="chip min-h-11 flex-1 justify-center gap-2 px-4 text-sm"
                  data-testid="roster-add"
                  onClick={() => {
                    setOpen(false);
                    void navigate(ADD_LINK);
                  }}
                >
                  <Plus size={16} aria-hidden className="shrink-0" />
                  {tr("console_card_add")}
                </button>
                <button
                  type="button"
                  className="chip min-h-11 flex-1 justify-center gap-2 px-4 text-sm"
                  data-testid="roster-manage"
                  onClick={() => {
                    setOpen(false);
                    setManaging(true);
                  }}
                >
                  <ListOrdered size={16} aria-hidden className="shrink-0" />
                  {tr("console_card_manage")}
                </button>
              </>
            }
          >
            <ul className="-mx-2 space-y-1.5" data-testid="console-sheet">
              {consoles.map((c) => (
                <SheetRow
                  key={c.addr}
                  c={c}
                  active={c.addr === active.addr}
                  onPick={() => {
                    setOpen(false);
                    if (c.addr === active.addr) void navigate(cardLink(c.addr));
                    else select(c.addr);
                  }}
                />
              ))}
            </ul>
          </Dialog>,
          document.body,
        )}
      {managing && createPortal(<ManageConsolesModal onClose={() => setManaging(false)} />, document.body)}
    </div>
  );
}

function ActiveName({ c, open, onOpen }: { c: SavedConsole; open: boolean; onOpen: () => void }) {
  const tr = useTr();
  const now = useConsoleNow(c.addr);
  const name = listedName(c, tr);
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-current="true"
      data-console-id={c.addr}
      data-testid="roster-picker-trigger"
      className="flex min-h-11 min-w-0 flex-1 items-center gap-2.5 rounded-full pe-2 text-start"
    >
      <ConsoleAvatar addr={c.addr} name={name} size={36} />
      <span className="min-w-0">
        <span className="flex items-center gap-1">
          <span dir="auto" className="min-w-0 truncate text-[0.9375rem] font-semibold leading-tight tracking-[-0.01em]">
            {name}
          </span>
          <ChevronDown size={14} aria-hidden className="shrink-0 text-[var(--color-muted)]" />
        </span>
        <span className="block truncate text-xs tabular-nums leading-tight text-[var(--color-muted)]" data-testid="console-now">
          {now.text}
        </span>
      </span>
    </button>
  );
}

function SheetRow({ c, active, onPick }: { c: SavedConsole; active: boolean; onPick: () => void }) {
  const tr = useTr();
  const now = useConsoleNow(c.addr);
  const name = listedName(c, tr);
  return (
    <li>
      <button
        type="button"
        onClick={onPick}
        aria-current={active ? "true" : undefined}
        data-sheet-console={c.addr}
        className={`console-row w-full ${active ? "is-active" : ""} !min-h-16 !gap-3 !px-3`}
      >
        <ConsoleAvatar addr={c.addr} name={name} size={42} />
        <span className="min-w-0 flex-1 text-start">
          <span dir="auto" className="block truncate text-base font-semibold rtl:[text-align:right]">
            {name}
          </span>
          <span className="block truncate text-sm tabular-nums text-[var(--color-muted)]">{now.text}</span>
        </span>
        {active && <Check size={18} aria-hidden className="me-1 shrink-0 text-[var(--color-good)]" />}
      </button>
    </li>
  );
}
