import { useEffect, useRef, useState } from "react";
import { Gamepad2 } from "lucide-react";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { errorText } from "../../lib/errorText";
import { parseFolders } from "../../lib/library";
import { safeGetItem } from "../../lib/safeStorage";
import { useLangStore, useTr } from "../../state/lang";
import { getMinion, minionAddress, setMinion, type MinionSettings as Minion } from "../../state/minion";
import { useSelectedConsole } from "../../state/selectedConsole";

/** The app's Library folders (the Library screen keeps them). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

function libraryFolders(): string[] {
  return parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY));
}

/** Settings › Minion: let the selected PS4's browser open the engine's controller pages. */
export function MinionSettings() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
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
  const differentPs4 = state?.enabled && ps4 && state.console !== ps4.addr;

  return (
    <Card
      title={
        <span className="flex items-center gap-2">
          <Gamepad2 className="h-4 w-4" aria-hidden />
          {tr("minion_settings_title")}
        </span>
      }
    >
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("minion_settings_hint")}</p>
      <Toggle
        checked={state?.enabled === true}
        disabled={state === null || busy || (!state.enabled && !ps4)}
        onChange={(on) =>
          apply(on && ps4 ? { enabled: true, console: ps4.addr, lang, library: libraryFolders() } : { enabled: false })
        }
        label={tr("minion_settings_toggle")}
        hint={tr("minion_settings_toggle_hint")}
        testId="minion-enabled"
      />
      {!ps4 && !state?.enabled && (
        <p className="mt-2 text-sm text-[var(--color-muted)]">{tr("minion_settings_no_ps4")}</p>
      )}
      {state?.enabled && (
        <div className="mt-3 space-y-2 text-sm">
          <p>{tr("minion_settings_ps4", { addr: state.console })}</p>
          {differentPs4 && (
            <button
              type="button"
              className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
              disabled={busy}
              onClick={() => apply({ console: ps4.addr })}
            >
              {tr("minion_settings_use_this_ps4")}
            </button>
          )}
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
    </Card>
  );
}
