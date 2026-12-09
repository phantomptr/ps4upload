import type { LucideIcon } from "lucide-react";
import { Activity, ArrowUpDown, BrushCleaning, Bug, Cable, ChartPie, CircleHelp, Cpu, FolderTree, Gamepad2, HardDriveDownload, House, Images, ListTree, MonitorPlay, PackageCheck, PackagePlus, Plug, Radio, ScrollText, Search, Server, Settings, Sparkles, Thermometer, Users, Wand2 } from "lucide-react";

export interface NavItem {
  to: string;
  /** i18n key of the label. */
  key: string;
  icon: LucideIcon;
  /** Left out of the phone's bottom bar (reached from Settings there). */
  desktopOnly?: boolean;
  /** A tool for the PS4's storage: Settings links to these, for a phone. */
  storage?: boolean;
}

/** Every screen the sidebar (desktop) reaches; the bottom bar (phone) has all but desktopOnly. */
export const NAV_ITEMS: NavItem[] = [
  { to: "/home", key: "nav_home", icon: House },
  // On a phone, Home's console card and every "Open Connection" link reach it.
  { to: "/connection", key: "nav_connection", icon: Cable, desktopOnly: true },
  { to: "/files", key: "nav_files", icon: FolderTree },
  { to: "/search", key: "nav_search", icon: Search, desktopOnly: true },
  { to: "/transfers", key: "nav_transfers", icon: ArrowUpDown },
  { to: "/activity", key: "nav_activity", icon: Activity, desktopOnly: true },
  { to: "/workshop", key: "nav_workshop", icon: PackageCheck, desktopOnly: true },
  { to: "/sources", key: "nav_sources", icon: Server, desktopOnly: true },
  { to: "/install", key: "nav_install", icon: PackagePlus },
  { to: "/games", key: "nav_games", icon: Gamepad2 },
  { to: "/play", key: "nav_remote_play", icon: MonitorPlay, desktopOnly: true },
  { to: "/go-live", key: "nav_go_live", icon: Radio, desktopOnly: true },
  { to: "/saves", key: "nav_saves", icon: HardDriveDownload, desktopOnly: true },
  { to: "/captures", key: "nav_captures", icon: Images, desktopOnly: true, storage: true },
  { to: "/disk-usage", key: "nav_disk_usage", icon: ChartPie, desktopOnly: true, storage: true },
  { to: "/cleanup", key: "nav_cleanup", icon: BrushCleaning, desktopOnly: true, storage: true },
  { to: "/cheats", key: "nav_cheats", icon: Wand2, desktopOnly: true },
  { to: "/payloads", key: "nav_payloads", icon: Cpu, desktopOnly: true },
  { to: "/hardware", key: "nav_hardware", icon: Thermometer, desktopOnly: true },
  { to: "/processes", key: "nav_processes", icon: ListTree, desktopOnly: true },
  { to: "/users", key: "nav_users", icon: Users, desktopOnly: true },
  { to: "/logs", key: "nav_logs", icon: ScrollText, desktopOnly: true },
  { to: "/bug-report", key: "nav_bug_report", icon: Bug, desktopOnly: true },
  { to: "/settings", key: "nav_settings", icon: Settings },
  { to: "/mcp-api", key: "nav_mcp_api", icon: Plug, desktopOnly: true },
];

/** Screens that moved: old sidebar address → where it lives now. A hidden or pinned old address
 *  (saved in Settings) stands for the new one. Collection and Library are tabs of Games now;
 *  Make package is the Workshop. */
export const NAV_MOVED: Readonly<Record<string, string>> = {
  "/collection": "/games",
  "/library": "/games",
  "/make-package": "/workshop",
};

export const PHONE_NAV_ITEMS: NavItem[] = NAV_ITEMS.filter((i) => !i.desktopOnly);

/** The storage tools (Settings lists them, for a phone's sake). */
export const STORAGE_ITEMS: NavItem[] = NAV_ITEMS.filter((i) => i.storage);

/** Help, under the sidebar's screens (desktop); Settings links to them on a phone. */
export const HELP_ITEMS: NavItem[] = [
  { to: "/faq", key: "nav_faq", icon: CircleHelp },
  { to: "/changelog", key: "whats_new", icon: Sparkles },
];
