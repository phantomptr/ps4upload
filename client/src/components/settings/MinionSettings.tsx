import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check, Copy } from "lucide-react";
import { Toggle } from "../Toggle";
import { errorText } from "../../lib/errorText";
import { parseFolders } from "../../lib/library";
import { writeClipboard } from "../../lib/clipboard";
import { safeGetItem } from "../../lib/safeStorage";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useLangStore, useTr } from "../../state/lang";
import { getMinion, minionAddress, setMinion, type MinionAppFile, type MinionSettings as Minion } from "../../state/minion";
import { PlayAppInstall } from "../../screens/Play/PlayAppInstall";

/** The app's game folders (Games keeps them). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

function libraryFolders(): string[] {
  return parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY));
}

type Tr = ReturnType<typeof useTr>;

/** The address to type on the PS4: big, selectable, with a Copy button. */
function MinionAddress({ address, tr }: { address: string; tr: Tr }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  return (
    <div className="flex flex-wrap items-center gap-2">
      <p
        className="min-w-0 flex-1 select-all break-all rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-2 font-mono text-xl font-semibold"
        data-testid="minion-url"
      >
        {address}
      </p>
      <button
        type="button"
        className="inline-flex shrink-0 items-center gap-1 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 text-sm hover:bg-[var(--color-surface-raised)]"
        onClick={() => void writeClipboard(address).then(setCopied)}
        data-testid="minion-url-copy"
      >
        {copied ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}
        {copied === true ? tr("copied") : copied === false ? tr("copy_failed") : tr("mcp_copy")}
      </button>
    </div>
  );
}

/** What the PS4Upload Minion app on the PS4 will open, when the engine could tell. */
function appFileLine(tr: Tr, f: MinionAppFile | null): { text: string; ok: boolean } | null {
  if (f?.state === "written") return { text: tr("minion_settings_app_file_ok"), ok: true };
  if (f?.state === "failed") return { text: tr("minion_settings_app_file_failed"), ok: false };
  return null;
}

/**
 * "How to open Minion on your PS4": the steps, the address to type (when Minion is on), and the
 * PS4Upload Minion app. Without state of its own (tests render it as it is).
 */
export function MinionGuide({
  address,
  on,
  appFile,
  app,
}: {
  /** What to type on the PS4; null while off or not known yet. */
  address: string | null;
  on: boolean;
  appFile: MinionAppFile | null;
  /** The PS4Upload Minion app's card (install, update, open). */
  app?: ReactNode;
}) {
  const tr = useTr();
  const fileLine = on ? appFileLine(tr, appFile) : null;
  return (
    <section aria-labelledby="minion-guide-title" className="mt-4 space-y-3 text-sm" data-testid="minion-guide">
      <h3 id="minion-guide-title" className="font-semibold">
        {tr("minion_settings_guide_title")}
      </h3>
      <ol className="list-inside list-decimal space-y-1">
        <li>{tr("minion_settings_guide_on")}</li>
        <li>{tr("minion_settings_guide_browser")}</li>
        <li>{tr("minion_settings_guide_type")}</li>
        <li>{tr("minion_settings_guide_bookmark")}</li>
      </ol>
      {on && address ? (
        <MinionAddress address={address} tr={tr} />
      ) : (
        <p className="text-[var(--color-muted)]">{tr("minion_settings_url_wait")}</p>
      )}
      <div className="space-y-2 border-t border-[var(--color-border)] pt-3">
        <p>{tr("minion_settings_guide_app")}</p>
        {app}
        {fileLine && (
          <p
            role="status"
            className={fileLine.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}
            data-testid="minion-app-file"
          >
            {fileLine.text}
          </p>
        )}
      </div>
      <p className="text-[var(--color-muted)]">{tr("minion_settings_firewall")}</p>
    </section>
  );
}

/** PS4Upload Minion's app on this PS4, once the helper answers. */
function MinionApp({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  return light === "up" ? (
    <PlayAppInstall host={addr} bare app="minion" />
  ) : (
    <p className="text-xs text-[var(--color-muted)]">{tr("err_helper_not_running")}</p>
  );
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

  // While Minion is on, the pages follow the app's language and game folders.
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

  // The app's address file is written on the PS4 in the background: look again shortly.
  useEffect(() => {
    if (state?.appFile?.state !== "pending") return;
    const t = window.setTimeout(() => {
      getMinion()
        .then(setState)
        .catch(() => {});
    }, 1500);
    return () => window.clearTimeout(t);
  }, [state]);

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
      {state?.enabled && <p className="mt-3 text-sm">{tr("minion_settings_ps4", { addr: state.console })}</p>}
      {state && (
        <MinionGuide address={address} on={state.enabled} appFile={state.appFile} app={<MinionApp addr={addr} />} />
      )}
      {error != null && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
    </div>
  );
}
