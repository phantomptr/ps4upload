import { useEffect, useMemo, useState } from "react";
import { listGames } from "../../api/engine";
import { getCollection } from "../../api/collection";
import { ASK_KINDS, phrases, understand, type Asked, type AskWords, type Named } from "../../lib/ask/understand";
import en from "../../i18n/locales/en";
import { useConsolesStore } from "../../state/consoles";
import { useLangStore, useTr, type Translator } from "../../state/lang";

/** English is always listened for too: people mix it in, and names of things are often English. */
const ENGLISH: AskWords = Object.fromEntries(ASK_KINDS.map((k) => [k, phrases((en as Record<string, string>)[`ask_words_${k}`] ?? "")]));

function wordsOf(tr: Translator): AskWords {
  return Object.fromEntries(ASK_KINDS.map((k) => [k, phrases(tr(`ask_words_${k}`))]));
}

/** The games a sentence can name: what is on the selected PS4 and what the Collection has. Read once
 *  each time the bar opens, quietly: without them the other tasks still work. */
function useNames(open: boolean): Named[] {
  const selected = useConsolesStore((s) => s.selected);
  const [names, setNames] = useState<Named[]>([]);
  useEffect(() => {
    if (!open) return;
    let live = true;
    const all = new Map<string, Named>();
    const put = (id: string, name: string) => {
      if (id && name && !all.has(id)) all.set(id, { id, names: [name] });
    };
    const show = () => live && setNames([...all.values()]);
    if (selected)
      listGames(selected, false, { quiet: true })
        .then((l) => (l.forEach((g) => put(g.titleId, g.name)), show()))
        .catch(() => {});
    getCollection(undefined, { quiet: true })
      .then((c) => (c.titles.forEach((t) => put(t.titleId, t.name)), show()))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [open, selected]);
  return names;
}

/** What `query` asks for, while the bar is open. */
export function useAsk(open: boolean, query: string): { asked: Asked[]; games: Named[] } {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const consoles = useConsolesStore((s) => s.consoles);
  const games = useNames(open);
  const words = useMemo(() => (lang === "en" ? [ENGLISH] : [wordsOf(tr), ENGLISH]), [lang, tr]);
  const named = useMemo(() => consoles.map((c) => ({ id: c.addr, names: c.name ? [c.name, c.addr] : [c.addr] })), [consoles]);
  const asked = useMemo(() => (open ? understand(query, words, named, games) : []), [open, query, words, named, games]);
  return { asked, games };
}
