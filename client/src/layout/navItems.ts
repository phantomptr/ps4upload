import type { LucideIcon } from "lucide-react";
import { Cable, FolderTree, Gamepad2, Send, Settings } from "lucide-react";

export interface NavItem {
  to: string;
  /** i18n key of the label. */
  key: string;
  icon: LucideIcon;
}

/** Every screen the sidebar (desktop) and the bottom bar (phone) reach. */
export const NAV_ITEMS: NavItem[] = [
  { to: "/connection", key: "nav_connection", icon: Cable },
  { to: "/upload", key: "nav_upload", icon: Send },
  { to: "/files", key: "nav_files", icon: FolderTree },
  { to: "/games", key: "nav_games", icon: Gamepad2 },
  { to: "/settings", key: "nav_settings", icon: Settings },
];
