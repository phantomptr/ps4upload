// Which game a running job is about, so it can be shown with that game's picture. A job carries a
// label ("Copper Canyon.pkg") and often a path; the PS4's list knows games by title ID and name.

const ID = /(?:CUSA|PCAS|PCCS|PCJS|PLAS|PLJM|PLJS)\d{5}/i;

/** A name as it is compared: no folder, file ending, brackets or punctuation, in lower case. */
export function workName(text: string): string {
  const base = text.split(/[\\/]/).filter(Boolean).pop() ?? "";
  return base
    .replace(/\.(?:f?pkg|zip|rar|7z)(?:\.\d{1,3})?$/i, "")
    .replace(/[([{].*?[)\]}]/g, " ")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/** The game that `texts` (label, path, details, best first) name, or null. By title ID (`games` need
 *  not have it: a package being sent is often not installed yet; its name is "" then); else by its
 *  whole name, alone or followed by something ("copper canyon update 01 02"). A short name has to
 *  match alone: "Go" is not every upload that starts with "go". */
export function gameOfWork(
  texts: ReadonlyArray<string | null | undefined>,
  games: ReadonlyArray<{ titleId: string; name: string }>,
): { titleId: string; name: string } | null {
  const said = texts.filter((t): t is string => !!t);
  for (const t of said) {
    const id = ID.exec(t)?.[0].toUpperCase();
    if (id) return { titleId: id, name: games.find((g) => g.titleId.toUpperCase() === id)?.name ?? "" };
  }
  let best: { titleId: string; name: string } | null = null;
  let length = 0;
  for (const t of said) {
    const name = workName(t);
    if (!name) continue;
    for (const g of games) {
      const title = workName(g.name);
      if (!title || title.length <= length) continue;
      if (name === title || (title.length >= 5 && name.startsWith(`${title} `))) {
        best = { titleId: g.titleId, name: g.name };
        length = title.length;
      }
    }
    if (best) return best;
  }
  return null;
}
