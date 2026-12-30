import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { isDesktopApp } from "../lib/desktop";
import { isIOS } from "../lib/platform";
import { useBackDismiss } from "../lib/systemBack";
import { useNavigate } from "react-router";
import { ArrowRight, Search } from "lucide-react";
import { listGames, type Game } from "../api/engine";
import { ALL_NAV_ITEMS, HELP_ITEMS, NAV_ITEMS } from "../layout/navItems";
import { isArrangeable, togglePin } from "../layout/navPrefs";
import { SHARE_SCREEN_ROUTE } from "../lib/consoleRoutes";
import { UPDATE_FROM_WORDS } from "../lib/updateSource";
import { filterCommands, groupCommands, type PaletteCommand } from "../lib/commands";
import { sendHelperTo } from "../state/helperSend";
import { useConsolesStore } from "../state/consoles";
import { useExperimental } from "../state/experimental";
import { useTr } from "../state/lang";
import { resolveTheme, useSettings } from "../state/settings";
import { AskCard } from "./ask/AskCard";
import { useAsk } from "./ask/useAsk";
import { openShortcuts } from "./ShortcutsOverlay";

/** The event that opens the palette from a button (it is otherwise opened with Cmd/Ctrl+K). */
export const OPEN_COMMAND_PALETTE_EVENT = "ps4upload:open-command-palette";

/** The key's name as printed on it. */
const ESC_KEY = "Esc";

export function openCommandPalette(): void {
  window.dispatchEvent(new Event(OPEN_COMMAND_PALETTE_EVENT));
}

/** Extra words a screen is found by (old names and synonyms, in English). */
const NAV_KEYWORDS: Record<string, string[]> = {
  "/home": ["dashboard", "overview"],
  "/connection": ["ip", "address", "add", "pair", "connect", "goldhen", "loader"],
  "/files": ["browse", "folders", "archive", "zip", "7z", "rar", "extract", "unpack"],
  "/workshop": ["make package", "fpkg", "pkg", "package", "build", "merge", "update", "fake", "dump"],
  "/play": ["remote play", "stream", "controller", "go live", "twitch", "youtube"],
  "/go-live": ["stream", "twitch", "youtube", "broadcast"],
  "/more": ["menu", "all screens"],
  "/faq": ["faq", "help", "questions"],
  "/tasks": ["activity", "history", "stats", "schedules", "missed", "transfers", "queue", "logs", "audit"],
  "/send": ["install", "upload", "pkg", "package", "link", "url", "http", "download", "transfers"],
  "/games": ["apps", "installed", "uninstall", "collection", "library", "folder", "covers", "extra copies", "duplicates", "export", "csv", "packages"],
  "/saves": ["backup", "restore", "save data"],
  "/payloads": ["elf", "bin", "send", "9021", "9090", "catalog", "update", "rollback", "release", "github"],
  "/shared-folders": ["sources", "nas", "server", "smb", "share", "ftp", "sftp", "webdav", "network", "remote"],
  "/cheats": ["goldhen", "patch", "repository", "download"],
  "/console": ["hardware", "temperature", "temps", "fan"],
  "/connection?tab=health": ["health", "network", "speed test", "clock"],
  "/cleanup": ["cleanup", "free space", "leftovers"],
  "/files?view=search": ["find", "look for"],
  "/files?view=snapshots": ["backup", "restore"],
  "/files?view=space": ["disk usage", "size", "free space"],
  "/volumes": ["usb", "drive", "eject", "extended storage"],
  "/console-backup": ["backup", "reset", "restore", "match"],
  "/accounts": ["users", "account", "activate", "offline", "psn", "remote play"],
  "/payloads?tab=ps4&open=processes": ["process", "kill", "task manager", "ports", "network"],
  "/shell": ["terminal"],
  "/bug-report": ["report", "problem", "issue"],
  "/mcp-api": ["mcp", "api", "agent", "automation"],
  "/faq?tab=about": ["version", "license"],
  "/thanks": ["support", "donate"],
  "/faq?tab=whats-new": ["changelog", "release notes", "version"],
  "/settings#updates": ["check for updates", "update", "version", "release"],
};

/** The games of the selected PS4 that Play can start: read when the palette opens, and only where
 *  launching is turned on (Settings › Experimental). */
function usePlayable(open: boolean): Game[] {
  const selected = useConsolesStore((s) => s.selected);
  const on = useExperimental((s) => s.launchGames === true);
  const [got, setGot] = useState<{ addr: string; games: Game[] } | null>(null);
  useEffect(() => {
    if (!open) return;
    void useExperimental.getState().load();
    if (!on || !selected) return;
    let live = true;
    listGames(selected, false, { quiet: true })
      .then((games) => live && setGot({ addr: selected, games: games.filter((g) => g.kind === "game") }))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [open, on, selected]);
  return on && got && got.addr === selected ? got.games : NO_GAMES;
}

const NO_GAMES: Game[] = [];

function useCommands(close: () => void, playable: Game[]): PaletteCommand[] {
  const navigate = useNavigate();
  const tr = useTr();
  const pinned = useSettings((s) => s.pinnedNav);
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);

  return useMemo<PaletteCommand[]>(() => {
    const go = (to: string) => () => {
      navigate(to);
      close();
    };
    // Every sidebar screen, Help's own screens, and parts of a screen found by their own name.
    const others = [
      { to: "/go-live", key: "nav_go_live" },
      { to: "/more", key: "nav_more" },
      { to: "/files?view=search", key: "nav_search" },
      { to: "/files?view=space", key: "nav_disk_usage" },
      { to: "/files?view=snapshots", key: "snap_title" },
      { to: "/payloads?tab=ps4&open=processes", key: "nav_processes" },
      { to: "/connection?tab=devices", key: "mesh_devices" },
      { to: "/connection?tab=health", key: "connect_tab_health" },
      { to: "/settings#updates", key: "update_title" },
    ];
    const screens = [...ALL_NAV_ITEMS, ...HELP_ITEMS.filter((i) => !ALL_NAV_ITEMS.some((n) => n.to === i.to)), ...others].map(
      (i): PaletteCommand => ({
        id: `nav:${i.to}`,
        label: tr(i.key),
        keywords: NAV_KEYWORDS[i.to],
        group: "screens",
        run: go(i.to),
      }),
    );
    const extraScreens: PaletteCommand[] = [
      {
        id: "nav:/first-run",
        label: tr("firstrun_title"),
        keywords: ["setup", "wizard", "first", "goldhen", "jailbreak", "helper"],
        group: "screens",
        run: go("/first-run"),
      },
      {
        id: "nav:share-screen",
        label: tr("friend_share_title"),
        keywords: ["share play", "shareplay", "share screen", "room", "invite", "watch", "together", "link", "stream", "multiplayer"],
        group: "screens",
        run: go(SHARE_SCREEN_ROUTE),
      },
      {
        id: "nav:/settings?tab=ps4",
        label: tr("cmd_settings_ps4"),
        keywords: ["rest", "minion", "tailscale"],
        group: "screens",
        run: go("/settings?tab=ps4"),
      },
      // Where the app's own update has the choice: not in a browser, nor on an iPhone.
      ...(isDesktopApp() && !isIOS()
        ? [
            {
              id: "nav:update-from",
              label: tr("update_from_label"),
              keywords: UPDATE_FROM_WORDS,
              group: "screens" as const,
              run: go("/settings#updates"),
            },
          ]
        : []),
    ];
    const current = consoles.find((c) => c.addr === selected);
    const actions: PaletteCommand[] = [
      {
        id: "action:theme",
        label: tr("cmd_toggle_theme"),
        keywords: ["dark", "light", "theme", "mode"],
        group: "actions",
        run: () => {
          const systemLight =
            typeof window.matchMedia === "function" && window.matchMedia("(prefers-color-scheme: light)").matches;
          setSettings({ theme: resolveTheme(theme, systemLight) === "dark" ? "light" : "dark" });
          close();
        },
      },
      {
        id: "action:shortcuts",
        label: tr("shortcuts_title"),
        keywords: ["keyboard", "keys", "help"],
        group: "actions",
        run: () => {
          close();
          openShortcuts();
        },
      },
      ...(current
        ? [
            {
              id: "action:send-helper",
              label: tr("cmd_send_helper", { name: current.name || current.addr }),
              keywords: ["helper", "payload", "send"],
              group: "actions" as const,
              run: () => {
                close();
                // The result shows as a message and in Activity.
                void sendHelperTo(current.addr, current.name, { how: "command palette" }).catch(() => {});
              },
            },
          ]
        : []),
    ];
    const switchPs4 = consoles
      .filter((c) => c.addr !== selected)
      .map(
        (c): PaletteCommand => ({
          id: `ps4:${c.addr}`,
          label: tr("cmd_use_ps4", { name: c.name || c.addr }),
          hint: c.addr,
          keywords: [c.addr, "switch"],
          group: "ps4s",
          run: () => {
            select(c.addr);
            close();
          },
        }),
      );
    const pins = NAV_ITEMS.filter((i) => isArrangeable(i.to)).map(
      (i): PaletteCommand => {
        const name = tr(i.key);
        const isPinned = pinned.includes(i.to);
        return {
          id: `pin:${i.to}`,
          label: tr(isPinned ? "sidebar_unpin" : "sidebar_pin", { name }),
          keywords: ["pin", ...(NAV_KEYWORDS[i.to] ?? [])],
          group: "pins",
          searchOnly: true,
          run: () => {
            setSettings({ pinnedNav: togglePin(pinned, i.to) });
            close();
          },
        };
      },
    );
    // Play a game on the selected PS4, streamed here. Listed only when searching.
    const play = playable.map(
      (g): PaletteCommand => ({
        id: `play:${g.titleId}`,
        label: tr("cmdpalette_play_game", { title: g.name || g.titleId }, `Play ${g.name || g.titleId}`),
        keywords: [g.titleId, "play", "stream"],
        hint: g.titleId,
        group: "play",
        searchOnly: true,
        run: go(`/play?launch=${encodeURIComponent(g.titleId)}&name=${encodeURIComponent(g.name || g.titleId)}`),
      }),
    );
    return [...screens, ...extraScreens, ...actions, ...switchPs4, ...play, ...pins];
  }, [navigate, close, tr, pinned, theme, setSettings, consoles, selected, select, playable]);
}

/** Cmd/Ctrl+K: every screen and a few actions, found by typing. Arrow keys move, Enter runs,
 *  Escape closes. */
export function CommandPalette() {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  // Android's Back closes the palette first.
  useBackDismiss(open, () => setOpen(false));
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const activeRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  const close = useMemo(
    () => () => {
      setOpen(false);
      setQuery("");
      setActive(0);
    },
    [],
  );
  const commands = useCommands(close, usePlayable(open));
  const { asked, games } = useAsk(open, query);
  const grouped = useMemo(() => groupCommands(filterCommands(commands, query)), [commands, query]);
  // In the order shown: the arrow keys and Enter follow the rows on screen.
  const filtered = useMemo(() => grouped.flatMap((g) => g.items), [grouped]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey || e.key.toLowerCase() !== "k") return;
      e.preventDefault();
      setOpen((v) => !v);
      setQuery("");
      setActive(0);
    };
    const onOpen = () => setOpen(true);
    window.addEventListener("keydown", onKey);
    window.addEventListener(OPEN_COMMAND_PALETTE_EVENT, onOpen);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener(OPEN_COMMAND_PALETTE_EVENT, onOpen);
    };
  }, []);

  // While open: the search field has focus; on close it goes back to what had it.
  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const id = window.setTimeout(() => inputRef.current?.focus(), 0);
    // Escape closes it wherever focus is (it may not have reached the field yet).
    const onEscape = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      close();
    };
    window.addEventListener("keydown", onEscape);
    return () => {
      window.clearTimeout(id);
      window.removeEventListener("keydown", onEscape);
      window.setTimeout(() => {
        const now = document.activeElement;
        if (now && now !== document.body) return;
        if (previous?.isConnected) previous.focus({ preventScroll: true });
      }, 0);
    };
  }, [open, close]);

  useEffect(() => {
    if (open) activeRef.current?.scrollIntoView({ block: "nearest" });
  }, [active, open]);

  if (!open) return null;

  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((i) => Math.min(i + 1, filtered.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      // A task that was understood comes first: Enter goes to its button, which says what it does.
      const go = asked.length ? panelRef.current?.querySelector<HTMLElement>("[data-testid=ask-go]") : null;
      if (go && active === 0 && e.target === inputRef.current) go.focus();
      else if (e.target === inputRef.current) void filtered[active]?.run();
      else (e.target as HTMLElement).click();
    } else if (e.key === "Tab") {
      // One field and a list driven by the arrows: Tab stays there, unless a card has buttons.
      if (!asked.length) e.preventDefault();
    }
  };

  let flat = -1;
  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 p-3 pt-[12vh]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={tr("cmd_title")}
        onKeyDown={onKeyDown}
        className="anim-pop surface-panel surface-float w-[560px] max-w-full overflow-hidden shadow-[var(--shadow-2)]"
      >
        <div className="flex items-center gap-3 border-b border-[var(--color-border)] px-4 py-3">
          <Search className="h-4 w-4 shrink-0 text-[var(--color-muted)]" aria-hidden />
          <input
            ref={inputRef}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls="command-list"
            aria-activedescendant={filtered[active] ? `cmd-${active}` : undefined}
            aria-label={tr("ask_placeholder")}
            placeholder={tr("ask_placeholder")}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActive(0);
            }}
            className="min-w-0 flex-1 bg-transparent text-base !outline-none placeholder:text-[var(--color-muted)]"
          />
          <kbd className="rounded border border-[var(--color-border)] px-1.5 py-0.5 font-mono text-xs text-[var(--color-muted)]">
            {ESC_KEY}
          </kbd>
        </div>
        {asked.length > 0 && (
          <div className="max-h-[45vh] space-y-2 overflow-y-auto border-b border-[var(--color-border)] p-2" data-testid="ask-cards">
            {asked.map((a, i) => (
              <AskCard key={`${a.kind} ${a.console} ${a.games.join()}`} asked={a} games={games} first={i === 0} onClose={close} />
            ))}
          </div>
        )}
        <div id="command-list" role="listbox" aria-label={tr("cmd_title")} className="max-h-[50vh] overflow-y-auto p-2 empty:hidden">
          {filtered.length === 0 && asked.length > 0 ? null : filtered.length === 0 ? (
            <p className="px-3 py-6 text-center text-sm text-[var(--color-muted)]">{tr("cmd_no_match", { query })}</p>
          ) : (
            grouped.map(({ group, items }) => (
              <div key={group} role="group" aria-label={tr(group === "play" ? "nav_play_short" : `cmd_group_${group}`)}>
                <div className="px-3 pt-2 pb-1 text-xs font-medium text-[var(--color-muted)]">
                  {tr(group === "play" ? "nav_play_short" : `cmd_group_${group}`)}
                </div>
                {items.map((c) => {
                  flat++;
                  const idx = flat;
                  const isActive = idx === active;
                  return (
                    <button
                      key={c.id}
                      id={`cmd-${idx}`}
                      ref={isActive ? activeRef : undefined}
                      type="button"
                      role="option"
                      aria-selected={isActive}
                      tabIndex={-1}
                      // Only a pointer that moves picks a row: one that rests where the list appears did
                      // too, and Enter then ran that row instead of the first match.
                      onMouseMove={(e) => {
                        if (e.movementX || e.movementY) setActive(idx);
                      }}
                      onClick={() => void c.run()}
                      className={
                        "flex w-full items-center gap-2 rounded-[var(--radius-field)] px-3 py-2 text-start text-sm " +
                        (isActive ? "bg-[var(--color-accent-soft)] font-medium" : "hover:bg-[var(--color-surface-3)]")
                      }
                    >
                      <span className="min-w-0 flex-1 truncate">{c.label}</span>
                      {c.hint && (
                        <span className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                          {c.hint}
                        </span>
                      )}
                      {isActive && <ArrowRight className="h-3.5 w-3.5 opacity-70 rtl:rotate-180" aria-hidden />}
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
        <div className="border-t border-[var(--color-border)] px-4 py-2 text-xs text-[var(--color-muted)]">
          {tr("cmd_footer")}
        </div>
      </div>
    </div>
  );
}
