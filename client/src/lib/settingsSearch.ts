/** Settings' sections and its search (screens/Settings; lib/settingsSearch.test.ts). */

export const SETTINGS_TABS = ["app", "sidebar", "messages", "backup", "ps4", "experimental", "about"] as const;
export type SettingsTab = (typeof SETTINGS_TABS)[number];

/** The section a `?tab=` names; the first (This app) for anything else. */
export function settingsTabOf(v: string | null): SettingsTab {
  return (SETTINGS_TABS as readonly string[]).includes(v ?? "") ? (v as SettingsTab) : "app";
}

function norm(s: string): string {
  return s.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLocaleLowerCase();
}

/** Whether every word of `query` is in one of `texts` (any case, accents ignored). */
export function settingsMatches(query: string, texts: readonly string[]): boolean {
  const words = norm(query).split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = texts.map(norm).join("\n");
  return words.every((w) => hay.includes(w));
}
