// "Leave out languages (advanced)" under ③ Options: off unless the user opens it, asks for the
// list and ticks a language. Only for the game checked under ①; never remembered, and never for
// the games in the queue.

import { useState } from "react";

import { packageLanguages, type LanguageGroup, type PackageRequest } from "../../api/engine";
import { Button } from "../../components/Button";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useLangStore, useTr } from "../../state/lang";

/** The language's name in the app's language ("Französisch"), the engine's English name when
 *  the browser has none for the code. */
export function languageName(code: string, english: string, uiLang: string): string {
  try {
    const name = new Intl.DisplayNames([uiLang, "en"], { type: "language" }).of(code);
    return name && name.toLowerCase() !== code.toLowerCase() ? name : english;
  } catch {
    return english;
  }
}

/** The picked languages' names, joined for a sentence. */
export function pickedNames(picked: string[], found: LanguageGroup[] | null, uiLang: string): string {
  return picked.map((c) => languageName(c, found?.find((g) => g.code === c)?.name ?? c, uiLang)).join(", ");
}

/** What leaving out `picked` saves, in bytes. */
export function savedBytes(picked: string[], found: LanguageGroup[]): number {
  return found.filter((g) => picked.includes(g.code)).reduce((sum, g) => sum + g.bytes, 0);
}

export function LeaveOutLanguages({
  request,
  picked,
  onChange,
}: {
  /** The game checked under ① (with its update), as a build takes it; null with none. */
  request: PackageRequest | null;
  picked: string[];
  onChange: (codes: string[]) => void;
}) {
  const tr = useTr();
  const uiLang = useLangStore((s) => s.lang);
  const [found, setFound] = useState<LanguageGroup[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const find = async () => {
    if (!request) return;
    setBusy(true);
    setError(null);
    try {
      const groups = await packageLanguages(request);
      setFound(groups);
      // Nothing stays ticked from a list that is no longer shown.
      onChange([]);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const toggle = (code: string, on: boolean) => {
    onChange(on ? [...picked.filter((c) => c !== code), code] : picked.filter((c) => c !== code));
  };

  return (
    <details className="text-sm" data-testid="leave-out-languages">
      <summary className="cursor-pointer select-none">
        {tr("fpkg.langs.title", undefined, "Leave out languages (advanced)")}
        {picked.length > 0 && (
          <span className="ms-2 text-xs text-[var(--color-warn)]" data-testid="leave-out-languages-count">
            {tr("fpkg.langs.picked", { names: pickedNames(picked, found, uiLang) }, "Leaving out: {names}")}
          </span>
        )}
      </summary>
      <div className="mt-2 flex flex-col gap-2">
        <p className="text-xs text-[var(--color-muted)]">
          {tr(
            "fpkg.langs.intro",
            undefined,
            "Makes the result smaller by leaving out voice and text files for languages you don't use. Only file and folder names are matched, so check the list.",
          )}
        </p>
        <p className="text-xs text-[var(--color-warn)]" data-testid="leave-out-languages-risk">
          {tr(
            "fpkg.langs.risk",
            undefined,
            "Risky: the game may crash, freeze while loading, or have no voices or text if it needs a file left out, or if the PS4's language is changed later. A game update may fail or need the files back. Your game folder is not changed: keep it.",
          )}
        </p>
        <div>
          <Button size="sm" onClick={() => void find()} disabled={busy || !request} data-testid="leave-out-languages-find">
            {busy ? tr("fpkg.langs.finding", undefined, "Looking…") : tr("fpkg.langs.find", undefined, "Find languages")}
          </Button>
        </div>
        {error && (
          <p role="alert" className="text-xs text-[var(--color-warn)]">
            {tr("fpkg.langs.failed", { error }, "Could not list the languages: {error}")}
          </p>
        )}
        {found && found.length === 0 && (
          <p className="text-xs text-[var(--color-muted)]" data-testid="leave-out-languages-none">
            {tr("fpkg.langs.none", undefined, "No files named for a language were found.")}
          </p>
        )}
        {found && found.length > 0 && (
          <ul className="flex flex-col gap-1" data-testid="leave-out-languages-list">
            {found.map((g) => (
              <li key={g.code}>
                <label className="flex items-start gap-2">
                  <input
                    type="checkbox"
                    className="mt-1 h-4 w-4 accent-[var(--color-accent)]"
                    checked={picked.includes(g.code)}
                    onChange={(e) => toggle(g.code, e.target.checked)}
                    data-testid={`leave-out-language-${g.code}`}
                  />
                  <span>
                    <span className="font-medium">{languageName(g.code, g.name, uiLang)}</span>{" "}
                    <span className="text-xs text-[var(--color-muted)]">
                      {tr("fpkg.langs.row", { files: g.files, size: formatBytes(g.bytes) }, "{files} files, {size}")}
                    </span>
                    {g.examples.length > 0 && (
                      <span className="block break-all text-xs text-[var(--color-muted)]" dir="ltr">
                        {tr("fpkg.langs.examples", { paths: g.examples.join(", ") }, "For example: {paths}")}
                      </span>
                    )}
                  </span>
                </label>
              </li>
            ))}
          </ul>
        )}
        {found && picked.length > 0 && (
          <p className="text-xs text-[var(--color-warn)]" data-testid="leave-out-languages-saves">
            {tr(
              "fpkg.langs.saves",
              { size: formatBytes(savedBytes(picked, found)) },
              "Saves about {size}. If the game misbehaves, make it again with nothing ticked.",
            )}
          </p>
        )}
      </div>
    </details>
  );
}
