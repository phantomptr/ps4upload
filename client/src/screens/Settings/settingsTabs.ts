/** Settings has two tabs: App (this device and app-wide) and This PS4 (one console's own settings).
 *  `/settings` opens App; `/settings#tailscale` opens it at that section; `/settings?tab=ps4&
 *  console=<address>` opens This PS4 on that console (the selected one when it is left out or
 *  unknown). The tabs Settings had before still open what they held. */
export type SettingsTab = "app" | "ps4";

export interface SettingsPlace {
  tab: SettingsTab;
  /** The section (or group) to scroll to: an element id without its "settings-". */
  anchor: string | null;
}

/** What the older tabs held. */
const OLD_TABS: ReadonlyMap<string, string> = new Map([
  // Updates was at the top of it, and the links to it are for that.
  ["app", "updates"],
  ["sidebar", "sidebar"],
  ["messages", "group-notifications"],
  ["backup", "group-data"],
  ["experimental", "group-experimental"],
]);

export function settingsPlace(params: URLSearchParams, hash = ""): SettingsPlace {
  const tab = params.get("tab");
  const section = hash.replace(/^#/, "") || null;
  // Tailscale on this device moved from This PS4 to App.
  if (tab === "ps4" && section !== "tailscale") return { tab: "ps4", anchor: section };
  return { tab: "app", anchor: section ?? OLD_TABS.get(tab ?? "") ?? null };
}

/** The console the This PS4 tab shows: the one the address names when it is saved, else the
 *  selected one, else the first. Null with none. */
export function settingsConsole<T extends { addr: string }>(
  requested: string | null,
  consoles: readonly T[],
  selected: string | null,
): T | null {
  return consoles.find((c) => c.addr === requested) ?? consoles.find((c) => c.addr === selected) ?? consoles[0] ?? null;
}
