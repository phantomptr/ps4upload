import { useEffect, useRef, useState } from "react";
import { Toggle } from "../Toggle";
import { errorText } from "../../lib/errorText";
import { parseFolders } from "../../lib/library";
import { safeGetItem } from "../../lib/safeStorage";
import { useLangStore, useTr } from "../../state/lang";
import { getMinion, minionAddress, setMinion, type MinionSettings as Minion } from "../../state/minion";

/** The app's Library folders (the Library screen keeps them). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

function libraryFolders(): string[] {
  return parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY));
}

/** Settings › This PS4 › Minion: let this PS4's browser open the engine's controller pages. The
 *  engine lets one PS4 in: turning it on here takes it from another. */
export function MinionSettings({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [state, setState] = useState<Minion | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  /** What was last sent to keep the pages in step (sent once each). */
  const synced = useRef("");

  useEffect(() => {
    let live = true;
    getMinion()
      .then((s) => live && setState(s))
      .catch((e: unknown) => live && setError(e));
    return () => {
      live = false;
    };
  }, []);

  // While Minion is on, the pages follow the app's language and Library folders.
  useEffect(() => {
    if (!state?.enabled) return;
    const library = libraryFolders();
    if (state.lang === lang && JSON.stringify(state.library) === JSON.stringify(library)) return;
    const key = JSON.stringify([lang, library]);
    if (synced.current === key) return;
    synced.current = key;
    setMinion({ lang, library })
      .then(setState)
      .catch(() => {
        // Tried again the next time Settings opens.
      });
  }, [state, lang]);

  const apply = (change: Parameters<typeof setMinion>[0]) => {
    setBusy(true);
    setError(null);
    setMinion(change)
      .then(setState)
      .catch(setError)
      .finally(() => setBusy(false));
  };

  const address = state ? minionAddress(state) : null;
  const here = state?.enabled === true && state.console === addr;

  return (
    <div>
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("minion_settings_hint")}</p>
      <Toggle
        checked={here}
        disabled={state === null || busy}
        onChange={(on) => apply(on ? { enabled: true, console: addr, lang, library: libraryFolders() } : { enabled: false })}
        label={tr("minion_settings_toggle")}
        hint={tr("minion_settings_toggle_hint")}
        testId="minion-enabled"
      />
      {state?.enabled && (
        <div className="mt-3 space-y-2 text-sm">
          <p>{tr("minion_settings_ps4", { addr: state.console })}</p>
          {address ? (
            <>
              <p>{tr("minion_settings_url")}</p>
              <p
                className="select-all rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-2 font-mono text-base"
                data-testid="minion-url"
              >
                {address}
              </p>
            </>
          ) : (
            <p className="text-[var(--color-muted)]">{tr("minion_settings_url_wait")}</p>
          )}
          <p className="text-[var(--color-muted)]">{tr("minion_settings_firewall")}</p>
        </div>
      )}
      {error != null && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
    </div>
  );
}
