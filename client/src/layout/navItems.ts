/**
 * Every screen a nav surface reaches, in one place: the desktop sidebar (AppShell), the phone's
 * More screen (screens/More), the bottom bar, the command palette and Settings › Sidebar.
 * Data and pure helpers only (layout/navItems.test.ts covers them).
 */
import type { LucideIcon } from "lucide-react";
import {
  Activity,
  ArchiveRestore,
  Bell,
  Boxes,
  Bug,
  Cable,
  CircleHelp,
  CircleUserRound,
  Cpu,
  Eraser,
  FolderSync,
  FolderTree,
  Gamepad2,
  Globe,
  Hammer,
  HardDrive,
  Heart,
  Image as ImageIcon,
  Inbox,
  Info,
  LayoutDashboard,
  MonitorPlay,
  Plug,
  Save,
  Send,
  Settings,
  Sparkles,
  TerminalSquare,
  WandSparkles,
} from "lucide-react";

export interface NavItem {
  to: string;
  /** i18n key of the label. */
  key: string;
  icon: LucideIcon;
  /** i18n key of the section this item opens: it and the items after it, up to the next one
   *  with a section, are a group (groupNavItems). */
  section?: string;
}

export interface NavGroup {
  /** i18n key of the section's name. */
  section: string;
  items: NavItem[];
}

const HOME_NAV_ITEM: NavItem = { to: "/home", key: "nav_home", icon: LayoutDashboard };

/** Right under Home, outside the sections; hidden and pinned like the screens in them. */
const PLAY_NAV_ITEMS: readonly NavItem[] = [
  // Go live is a panel of Remote Play (its own address, /go-live, still opens it).
  { to: "/play", key: "nav_remote_play", icon: MonitorPlay },
  // The public rooms to join or watch: /rooms opens Play on its Rooms tab (ROOMS_ROUTE).
  { to: "/rooms", key: "rooms_title", icon: Globe },
];

/** The top of the sidebar, above the pinned screens. */
export const TOP_NAV_ITEMS: readonly NavItem[] = [HOME_NAV_ITEM, ...PLAY_NAV_ITEMS];

/** Between the pinned screens and the sections: the way to report a problem, and thanks. */
export const BELOW_PINNED_NAV_ITEMS: readonly NavItem[] = [
  { to: "/bug-report", key: "nav_bug_report", icon: Bug },
  { to: "/thanks", key: "thanks_nav", icon: Heart },
];

/** Every screen outside the sections. */
export const UNSECTIONED_NAV_ITEMS: readonly NavItem[] = [...TOP_NAV_ITEMS, ...BELOW_PINNED_NAV_ITEMS];

/** The ones never hidden or pinned: a way back to a known screen is always there. */
export const FIXED_NAV_ITEMS: readonly NavItem[] = [HOME_NAV_ITEM, ...BELOW_PINNED_NAV_ITEMS];

/** The sections, grouped by what someone is trying to do: the same screens, names, icons and
 *  order as the sibling app's sidebar. */
export const NAV_ITEMS: readonly NavItem[] = [
  { to: "/games", key: "nav_games", icon: Gamepad2, section: "nav_section_games" },
  // Every way something gets onto the PS4: packages installed, files and folders copied.
  { to: "/send", key: "nav_install", icon: Send },
  { to: "/workshop", key: "nav_workshop", icon: Hammer },
  { to: "/saves", key: "nav_saves", icon: Save },
  { to: "/cheats", key: "nav_cheats", icon: WandSparkles },
  { to: "/captures", key: "nav_captures", icon: ImageIcon },
  { to: "/share", key: "share_screen_title", icon: Inbox },

  // Search and what takes space are views of Files (lib/filesViews).
  { to: "/files", key: "nav_files", icon: FolderTree, section: "nav_section_files" },
  { to: "/shared-folders", key: "nav_sources", icon: FolderSync },
  { to: "/volumes", key: "volumes", icon: HardDrive },
  { to: "/cleanup", key: "nav_cleanup", icon: Eraser },

  { to: "/console", key: "nav_console", icon: Cpu, section: "nav_section_console" },
  // What runs on the PS4 (processes, ports) is at the end of Payloads' "On the PS4".
  { to: "/payloads", key: "nav_payloads", icon: Boxes },
  { to: "/accounts", key: "nav_users", icon: CircleUserRound },
  { to: "/console-backup", key: "nav_console_backup", icon: ArchiveRestore },

  { to: "/connection", key: "nav_connection", icon: Cable, section: "nav_section_connect" },

  { to: "/tasks", key: "nav_activity_logs", icon: Activity, section: "nav_section_diagnostics" },
  { to: "/notifications", key: "nav_notifications", icon: Bell },
  // A console shell is for debugging: it sits with the other diagnostics.
  { to: "/shell", key: "nav_shell", icon: TerminalSquare },

  { to: "/settings", key: "nav_settings", icon: Settings, section: "nav_section_app" },
  { to: "/mcp-api", key: "nav_mcp_api", icon: Plug },
  { to: "/faq", key: "nav_help", icon: CircleHelp },
];

/** Every screen of the sidebar: the ones outside the sections, then the sections. */
export const ALL_NAV_ITEMS: readonly NavItem[] = [...UNSECTIONED_NAV_ITEMS, ...NAV_ITEMS];

/** Help's parts: its tabs (FAQ, About, What's new) and Thanks, for More and the palette. */
export const HELP_ITEMS: readonly NavItem[] = [
  { to: "/faq", key: "nav_faq", icon: CircleHelp },
  { to: "/faq?tab=whats-new", key: "whats_new", icon: Sparkles },
  { to: "/faq?tab=about", key: "about", icon: Info },
  { to: "/thanks", key: "thanks_nav", icon: Heart },
];

/** The phone's More screen: every screen, for the bottom bar's last button. */
/** The Rooms list in the app: Play › Play Room › Rooms. */
export const ROOMS_ROUTE = "/play?mode=rooms";

export const MORE_ROUTE = "/more";

/** The phone's bottom bar, before its More button. */
export const PHONE_NAV_ROUTES: readonly string[] = ["/home", "/games", "/play", "/files", "/console"];

/** Never hidden or moved: the fixed screens, and Settings (where a hidden screen comes back). */
export const FIXED_NAV: readonly string[] = [...FIXED_NAV_ITEMS.map((i) => i.to), "/settings"];

/** Where an item's link goes: Rooms straight to Play's Rooms tab (its own address only leads
 *  there). */
export function navHref(to: string): string {
  return to === "/rooms" ? ROOMS_ROUTE : to;
}

/** Whether an item is the screen on show: its address, or one under it. Rooms is Play's Rooms
 *  tab, and Play is the rest of Play. */
export function navIsCurrent(to: string, pathname: string, search: string): boolean {
  const rooms = pathname === "/play" && new URLSearchParams(search).get("mode") === "rooms";
  if (to === "/rooms") return rooms;
  if (to === "/play" && rooms) return false;
  return pathname === to || pathname.startsWith(`${to}/`);
}

/** Whether a screen can be pinned or hidden: Play, Rooms, and the sections' but Settings. */
export function isArrangeable(to: string): boolean {
  return !FIXED_NAV.includes(to) && ALL_NAV_ITEMS.some((i) => i.to === to);
}

/** Screens with a new address and nothing else changed: a pin or a hidden entry goes along. */
const NAV_RENAMED: Readonly<Record<string, string>> = {
  "/install": "/send",
  "/sources": "/shared-folders",
  "/hardware": "/console",
  "/users": "/accounts",
  "/activity": "/tasks",
};

/** Screens made into one new screen, by their old address. */
const NAV_JOINED: Readonly<Record<string, string>> = {
  "/collection": "/games",
  "/library": "/games",
  "/make-package": "/workshop",
  "/transfers": "/tasks",
  "/logs": "/tasks",
  "/whats-new": "/faq",
  "/changelog": "/faq",
  "/about": "/faq",
  "/health": "/connection",
};

/** Screens that became a part of a screen that was there already. Its own entry says whether it
 *  is hidden: hiding Search never meant hiding Files. */
const NAV_INTO: Readonly<Record<string, string>> = {
  "/go-live": "/play",
  "/search": "/files",
  "/disk-usage": "/files",
  "/backup": "/files",
  "/processes": "/payloads",
  "/upload": "/send",
  "/mesh-drive": "/shared-folders",
};

/**
 * Where each old address is now. A pin for the old screen carries over to the screen that holds
 * it now, and so does a hidden entry (cleanHidden); the old addresses still open (App.tsx).
 */
export const NAV_MOVED: Readonly<Record<string, string>> = { ...NAV_RENAMED, ...NAV_JOINED, ...NAV_INTO };

/** The address a screen lives at now: its new home if it was folded into another, else itself. */
export function navMoved(to: string): string {
  return NAV_MOVED[to] ?? to;
}

/**
 * How a hidden Play or Rooms is stored. A saved "/play" from an older version did nothing for
 * long, and may still be there. Only this spelling, written from 14.0.21 on, hides them, so nobody
 * loses Play to an old choice with the update. It is part of the value, so it holds wherever the
 * list goes: other browsers, other devices, settings.json, a backup.
 */
const HIDDEN_AS: Readonly<Record<string, string>> = { "/play": "/play#hidden", "/rooms": "/rooms#hidden" };

/** The hidden list as it is saved (cleanHidden reads it back). */
export function storedHidden(hidden: readonly string[]): string[] {
  return hidden.map((to) => HIDDEN_AS[to] ?? to);
}

/**
 * A stored hidden list made current: old addresses become the screen that holds them now. A
 * screen made from several old ones stays hidden only if every one of them was hidden, and one
 * that took another in only if it was hidden itself, so nothing someone used disappears from the
 * sidebar.
 */
export function cleanHidden(list: readonly unknown[]): string[] {
  const given = new Set(
    list
      .filter((v): v is string => typeof v === "string" && !(v in HIDDEN_AS))
      .map((v) => Object.keys(HIDDEN_AS).find((to) => HIDDEN_AS[to] === v) ?? v),
  );
  const out: string[] = [];
  for (const v of given) {
    if (NAV_INTO[v]) continue;
    const to = navMoved(v);
    if (out.includes(to) || !isArrangeable(to)) continue;
    const sources = Object.keys(NAV_JOINED).filter((k) => NAV_JOINED[k] === to);
    if (NAV_JOINED[v] && !sources.every((k) => given.has(k))) continue;
    out.push(to);
  }
  return out;
}

/** A stored pin list made current: old addresses become their new screen, in pin order, once. */
export function cleanPinned(list: readonly unknown[]): string[] {
  const out: string[] = [];
  for (const raw of list) {
    if (typeof raw !== "string") continue;
    const to = navMoved(raw);
    if (!out.includes(to) && isArrangeable(to)) out.push(to);
  }
  return out;
}

/** A flat list in sections: an item with a `section` opens a group, the ones after it join it.
 *  Items before the first section are left out. */
export function groupNavItems(items: readonly NavItem[]): NavGroup[] {
  const out: NavGroup[] = [];
  for (const item of items) {
    if (item.section) out.push({ section: item.section, items: [item] });
    else out[out.length - 1]?.items.push(item);
  }
  return out;
}

/** Strips accents and case, so "sauvegardes" finds "Sauvegardés". */
function norm(s: string): string {
  return s.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLocaleLowerCase();
}

/** The items whose label (in this language or in English) has the query in it. */
export function filterNavItems(
  items: readonly NavItem[],
  query: string,
  label: (key: string) => string,
  english: (key: string) => string = label,
): NavItem[] {
  const q = norm(query.trim());
  if (!q) return [...items];
  return items.filter((i) => norm(label(i.key)).includes(q) || norm(english(i.key)).includes(q));
}
