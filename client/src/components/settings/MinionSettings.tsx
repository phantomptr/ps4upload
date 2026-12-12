import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check, Copy, ExternalLink } from "lucide-react";
import { Toggle } from "../Toggle";
import { errorText } from "../../lib/errorText";
import { parseFolders } from "../../lib/library";
import { writeClipboard } from "../../lib/clipboard";
import { safeGetItem } from "../../lib/safeStorage";
import { openLink } from "../../lib/webLink";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useLangStore, useTr } from "../../state/lang";
import {
  getMinion,
  getPs4Minion,
  minionAddress,
  PS4_MINION_URL,
  setMinion,
  setPs4Minion,
  type MinionAppFile,
  type MinionSettings as Minion,
  type Ps4Minion,
  type Ps4MinionChange,
} from "../../state/minion";
import { markMinionHandled, minionLangChange, minionOffForNew, rememberMinion, setMinionOffForNew } from "../../state/minionMemory";
import { useConsolesStore } from "../../state/consoles";
import { PlayAppInstall } from "../../screens/Play/PlayAppInstall";

/** The app's game folders (Games keeps them). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

function libraryFolders(): string[] {
  return parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY));
}

type Tr = ReturnType<typeof useTr>;

/** An address to open: big, selectable, with a Copy button (and "Open here" when given). */
function MinionAddress({
  address,
  tr,
  testId = "minion-url",
  onOpen,
}: {
  address: string;
  tr: Tr;
  testId?: string;
  onOpen?: () => void;
}) {
  const [copied, setCopied] = useState<boolean | null>(null);
  const button =
    "inline-flex shrink-0 items-center gap-1 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 text-sm hover:bg-[var(--color-surface-raised)]";
  return (
    <div className="flex flex-wrap items-center gap-2">
      <p
        className="min-w-0 flex-1 select-all break-all rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-2 font-mono text-xl font-semibold"
        data-testid={testId}
      >
        {address}
      </p>
      <button
        type="button"
        className={button}
        onClick={() => void writeClipboard(address).then(setCopied)}
        data-testid={`${testId}-copy`}
      >
        {copied ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}
        {copied === true ? tr("copied") : copied === false ? tr("copy_failed") : tr("mcp_copy")}
      </button>
      {onOpen && (
        <button type="button" className={button} onClick={onOpen} data-testid={`${testId}-open`}>
          <ExternalLink size={14} aria-hidden />
          {tr("minion_settings_open_here")}
        </button>
      )}
    </div>
  );
}

/**
 * "How to open Minion on your PS4": the steps, the address the PS4's browser opens (while Minion
 * is on), and the PS4Upload Minion app. Without state of its own (tests render it as it is).
 */
export function MinionGuide({
  address,
  on,
  app,
}: {
  /** What the PS4's browser opens; null while off or not known yet. */
  address: string | null;
  on: boolean;
  /** The PS4Upload Minion app's card (install, update, open). */
  app?: ReactNode;
}) {
  const tr = useTr();
  return (
    <section aria-labelledby="minion-guide-title" className="mt-4 space-y-3 text-sm" data-testid="minion-guide">
      <h4 id="minion-guide-title" className="font-semibold">
        {tr("minion_settings_guide_title")}
      </h4>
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
      </div>
      <p className="text-[var(--color-muted)]">{tr("minion_settings_guide_other")}</p>
    </section>
  );
}

export interface Ps4MinionViewProps {
  /** The helper answers. */
  up: boolean;
  /** What the helper said; null before it answered. */
  state: Ps4Minion | null;
  busy: boolean;
  onApply: (change: Ps4MinionChange) => void;
  /** Open an address on this device. */
  onOpen?: (url: string) => void;
  /** The PS4Upload Minion app's card. */
  app?: ReactNode;
}

/** "Minion on this PS4" without state of its own (tests render it directly). */
export function Ps4MinionView({ up, state, busy, onApply, onOpen, app }: Ps4MinionViewProps) {
  const tr = useTr();
  if (!up) return <p className="text-sm text-[var(--color-muted)]">{tr("minion_settings_ps4_connect")}</p>;
  if (!state) return <p className="text-sm text-[var(--color-muted)]">{tr("minion_settings_ps4_loading")}</p>;
  if (!state.supported) {
    return (
      <p className="text-sm" data-testid="minion-ps4-update">
        {tr("minion_settings_ps4_update")}
      </p>
    );
  }
  const on = state.enabled;
  return (
    <div className="space-y-3">
      <Toggle
        checked={on}
        disabled={busy}
        onChange={(enabled) => onApply({ enabled })}
        label={`${tr("minion_title")}: ${on ? tr("minion_settings_on") : tr("minion_settings_off")}`}
        hint={tr("minion_settings_ps4_toggle_hint")}
        testId="minion-ps4-enabled"
      />
      {on && !state.running && (
        <p role="status" className="text-sm text-[var(--color-warn)]" data-testid="minion-ps4-stopped">
          {tr("minion_settings_ps4_not_running")}
        </p>
      )}
      <MinionGuide address={on ? state.urls.ps4 : null} on={on} app={app} />
      <div className="space-y-2 border-t border-[var(--color-border)] pt-3">
        <Toggle
          checked={state.lan}
          disabled={busy || !on}
          onChange={(lan) => onApply({ lan })}
          label={tr("minion_settings_lan_toggle")}
          hint={tr("minion_settings_lan_hint")}
          testId="minion-ps4-lan"
        />
        {on && state.urls.lan && (
          <MinionAddress
            address={state.urls.lan}
            tr={tr}
            testId="minion-lan-url"
            onOpen={onOpen ? () => onOpen(state.urls.lan ?? "") : undefined}
          />
        )}
      </div>
    </div>
  );
}

/** Minion on the PS4 itself: the helper's pages, switched through the engine. */
function Ps4MinionSection({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const up = useConsoleRuntime(addr).light === "up";
  const [state, setState] = useState<Ps4Minion | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  /** The language last sent, so it is sent once. */
  const synced = useRef("");

  useEffect(() => {
    if (!up) {
      setState(null);
      return;
    }
    let live = true;
    getPs4Minion(addr)
      .then((s) => live && setState(s))
      .catch((e: unknown) => live && setError(e));
    return () => {
      live = false;
    };
  }, [addr, up]);

  // While Minion is on, the pages follow the app's language.
  useEffect(() => {
    const change = state ? minionLangChange(state, lang) : null;
    if (!change || synced.current === lang) return;
    synced.current = lang;
    setPs4Minion(addr, change)
      .then(setState)
      .catch(() => {
        // Tried again the next time the helper connects (minionMemory).
      });
  }, [addr, state, lang]);

  const apply = (change: Ps4MinionChange) => {
    setBusy(true);
    setError(null);
    setPs4Minion(addr, typeof change.enabled === "boolean" ? { ...change, lang } : change)
      .then((s) => {
        // Turned off or on by hand here: remembered, so a PS4 that lost its settings is turned
        // off again (minionMemory).
        if (typeof change.enabled === "boolean" && s.supported) {
          rememberMinion(addr, !s.enabled);
          // A choice made here for this PS4 stays (Settings › App's default is for new ones).
          markMinionHandled(addr);
        }
        setState(s);
      })
      .catch(setError)
      .finally(() => setBusy(false));
  };

  return (
    <>
      <Ps4MinionView
        up={up}
        state={state}
        busy={busy}
        onApply={apply}
        onOpen={(url) => void openLink(url)}
        app={<PlayAppInstall host={addr} bare app="minion" />}
      />
      {error != null && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
    </>
  );
}

/** What Minion on the PS4 says about these pages' address, when the engine could tell. */
function appFileLine(tr: Tr, f: MinionAppFile | null): { text: string; ok: boolean } | null {
  if (f?.state === "written") return { text: tr("minion_settings_app_file_ok"), ok: true };
  if (f?.state === "failed") return { text: tr("minion_settings_app_file_failed"), ok: false };
  return null;
}

/** The engine's own pages, served by this computer: the PS4 named here may open them. Without
 *  state of its own (tests render it directly). */
export function ComputerMinionView({
  addr,
  state,
  busy,
  address,
  onToggle,
}: {
  addr: string;
  state: Minion | null;
  busy: boolean;
  /** What to type on the PS4; null while off or not known yet. */
  address: string | null;
  onToggle: (on: boolean) => void;
}) {
  const tr = useTr();
  const here = state?.enabled === true && state.console === addr;
  const fileLine = state?.enabled ? appFileLine(tr, state.appFile) : null;
  return (
    <div className="space-y-3">
      <p className="text-xs text-[var(--color-muted)]">{tr("minion_settings_hint")}</p>
      <Toggle
        checked={here}
        disabled={state === null || busy}
        onChange={onToggle}
        label={tr("minion_settings_toggle")}
        hint={tr("minion_settings_toggle_hint")}
        testId="minion-enabled"
      />
      {state?.enabled && <p className="text-sm">{tr("minion_settings_ps4", { addr: state.console })}</p>}
      {state?.enabled && address && <MinionAddress address={address} tr={tr} testId="minion-pc-url" />}
      {fileLine && (
        <p
          role="status"
          className={`text-sm ${fileLine.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
          data-testid="minion-app-file"
        >
          {fileLine.text}
        </p>
      )}
      <p className="text-sm text-[var(--color-muted)]">{tr("minion_settings_firewall")}</p>
    </div>
  );
}

/** Minion from this computer: the engine's pages (packages and game folders on this computer). */
function ComputerMinion({ addr }: { addr: string }) {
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

  // The address file is written on the PS4 in the background: look again shortly.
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

  return (
    <>
      <ComputerMinionView
        addr={addr}
        state={state}
        busy={busy}
        address={state ? minionAddress(state) : null}
        onToggle={(on) => apply(on ? { enabled: true, console: addr, lang, library: libraryFolders() } : { enabled: false })}
      />
      {error != null && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
    </>
  );
}

/** Settings › This PS4 › Minion: first Minion on the PS4 itself (the helper's pages, on by
 *  default, no computer needed), then the extra pages this computer serves (off by default). */
/** Settings › App: Minion off on PS4s added from now on. */
export function MinionDefaults() {
  const tr = useTr();
  const [offForNew, setOffForNew] = useState(minionOffForNew);
  return (
    <Toggle
      checked={offForNew}
      onChange={(on) => {
        setMinionOffForNew(
          on,
          useConsolesStore.getState().consoles.map((c) => c.addr),
        );
        setOffForNew(on);
      }}
      label={tr("minion_off_for_new_label")}
      hint={tr("minion_off_for_new_hint")}
      testId="minion-off-for-new"
    />
  );
}

export function MinionSettings({ addr }: { addr: string }) {
  const tr = useTr();
  return (
    <div className="space-y-6">
      <section aria-labelledby="minion-ps4-title" className="space-y-2" data-testid="minion-ps4">
        <h3 id="minion-ps4-title" className="font-semibold">
          {tr("minion_settings_ps4_title")}
        </h3>
        <p className="text-xs text-[var(--color-muted)]">{tr("minion_settings_ps4_hint", { url: PS4_MINION_URL })}</p>
        <Ps4MinionSection addr={addr} />
      </section>
      <section aria-labelledby="minion-pc-title" className="space-y-2 border-t border-[var(--color-border)] pt-4" data-testid="minion-pc">
        <h3 id="minion-pc-title" className="font-semibold">
          {tr("minion_settings_pc_title")}
        </h3>
        <ComputerMinion addr={addr} />
      </section>
    </div>
  );
}
