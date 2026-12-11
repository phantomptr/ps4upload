/** The search of Settings (screens/Settings). */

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
