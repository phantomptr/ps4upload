/**
 * The banners above every screen, only when the person has something to do: the app's engine
 * does not answer, a newer PS4Upload is out, or the PS4's helper is older than this app.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { useLocation } from "react-router";
import { Power, RefreshCw } from "lucide-react";
import { getConsoleStatus, getEngineVersion } from "../api/engine";
import { Button } from "../components/Button";
import { Callout } from "../components/Callout";
import { logAction } from "../lib/appLog";
import { isDesktopApp } from "../lib/desktop";
import { helperSendError } from "../lib/errorText";
import { dismissHelperPrompt, engineVerdict, helperDismissedFor, helperPromptShows, type EngineView } from "../lib/shellBanners";
import { isPhoneApp } from "../lib/pickedFiles";
import { useActivity } from "../state/activity";
import { noteHelperVersion } from "../state/notificationFeeds";
import { busyOn } from "../lib/stopHelper";
import { useTr } from "../state/lang";
import { sendHelperTo } from "../state/helperSend";
import { useSelectedConsole } from "../state/selectedConsole";
import { DataFolderBanner } from "./DataFolderBanner";
import { AndroidLocalNetworkBanner } from "./AndroidLocalNetworkBanner";
import { PairingBanner } from "./PairingBanner";
import { LinkDropBanner } from "./LinkDropBanner";
import { MovedConsoleBanner } from "./MovedConsoleBanner";

/** How often the engine is asked whether it is there. */
const ENGINE_EVERY_MS = 10000;
/** How soon it is asked again after a miss not confirmed yet, or while it starts. */
const ENGINE_RETRY_MS = 1500;
/** How often the PS4's helper version is asked (screens ask for their own needs more often). */
const HELPER_EVERY_MS = 60000;

/** When this page opened: the engine starts with the app and gets ENGINE_STARTUP_GRACE_MS. */
const openedAt = Date.now();

type EngineState = { state: "checking" | "starting" | "down" } | { state: "up"; version: string };

/** The engine's version, asked again every 10 s (sooner while it starts or after a miss);
 *  `recheck` asks now. A miss during the start is "starting", and down needs two misses in a row
 *  (lib/shellBanners engineVerdict). */
function useEngine(): { engine: EngineState; recheck: () => Promise<void> } {
  const [engine, setEngine] = useState<EngineState>({ state: "checking" });
  const view = useRef<EngineView>("checking");
  const misses = useRef(0);
  const everUp = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const alive = useRef(true);

  const check = useCallback(async (): Promise<EngineView> => {
    let version: string | null;
    try {
      version = (await getEngineVersion({ quiet: true })).version;
    } catch {
      version = null;
    }
    const up = version !== null;
    misses.current = up ? 0 : misses.current + 1;
    if (up) everUp.current = true;
    const next = engineVerdict({
      up,
      everUp: everUp.current,
      misses: misses.current,
      sinceOpenMs: Date.now() - openedAt,
      before: view.current,
    });
    view.current = next;
    if (alive.current) setEngine(next === "up" ? { state: "up", version: version ?? "" } : { state: next });
    return next;
  }, []);

  useEffect(() => {
    alive.current = true;
    // This mount's own loop: one left from an earlier mount (StrictMode) stops at its next turn.
    let stopped = false;
    const loop = async () => {
      const next = await check();
      if (stopped) return;
      // Soon again while it starts or a miss is not confirmed yet; else the usual pace.
      const soon = next === "starting" || (misses.current > 0 && next !== "down");
      timer.current = setTimeout(() => void loop(), soon ? ENGINE_RETRY_MS : ENGINE_EVERY_MS);
    };
    void loop();
    return () => {
      stopped = true;
      alive.current = false;
      if (timer.current) clearTimeout(timer.current);
    };
  }, [check]);

  const recheck = useCallback(async () => {
    // Asked by hand: one answer is enough to say it is back.
    if (view.current === "down") misses.current = 0;
    await check();
  }, [check]);
  return { engine, recheck };
}

/** Asks the desktop app to stop and start its engine again (src-tauri engine.rs). */
async function restartEngine(): Promise<void> {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("engine_restart");
}

/** How long "Helper sent" stays before it goes by itself. */
const SENT_NOTE_MS = 6000;

export function ShellBanners() {
  const { engine, recheck } = useEngine();
  const ps4 = useSelectedConsole();
  if (engine.state === "down") return <EngineDownBanner onRecheck={recheck} />;
  return (
    <>
      {engine.state === "up" && <DataFolderBanner />}
      <AndroidLocalNetworkBanner />
      {ps4 && <PairingBanner addr={ps4.addr} />}
      {engine.state === "up" && <MovedConsoleBanner />}
      {engine.state === "up" && <LinkDropBanner />}
      {engine.state === "up" && <HelperUpdatePrompt key={ps4?.addr ?? "none"} engineVersion={engine.version} />}
    </>
  );
}

/** Why the app's engine did not start, while it does not answer; null when the app has nothing to
 *  say about it (or this is no app). */
function useEngineStartError(): string | null {
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!isDesktopApp()) return;
    let gone = false;
    const look = () =>
      void import("@tauri-apps/api/core")
        .then(({ invoke }) => invoke<string | null>("engine_start_error"))
        .then((e) => !gone && setError(typeof e === "string" && e ? e : null))
        .catch(() => {});
    look();
    const id = setInterval(look, 3000);
    return () => {
      gone = true;
      clearInterval(id);
    };
  }, []);
  return error;
}

/** The engine does not answer: nothing on any screen works until it does. The app on a computer
 *  can restart it; elsewhere Check again asks once more. */
export function EngineDownBanner({ onRecheck }: { onRecheck: () => Promise<void> }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [restartError, setRestartError] = useState<string | null>(null);
  const canRestart = isDesktopApp() && !isPhoneApp();
  const startError = useEngineStartError();
  const restart = async () => {
    setRestarting(true);
    setRestartError(null);
    try {
      await restartEngine();
      logAction("restart engine");
      await onRecheck();
    } catch (e) {
      setRestartError(e instanceof Error ? e.message : String(e));
    } finally {
      setRestarting(false);
    }
  };
  return (
    <Callout
      tone="error"
      className="mx-3 mt-3 md:mx-6"
      title={tr("engine_down_title")}
      action={
        <div className="flex flex-wrap gap-2">
          {canRestart && (
            <Button
              size="sm"
              variant="primary"
              loading={restarting}
              disabled={busy}
              leftIcon={<Power className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => void restart()}
              data-testid="engine-restart"
            >
              {tr("engine_restart")}
            </Button>
          )}
          <Button
            size="sm"
            variant="secondary"
            loading={busy}
            disabled={restarting}
            leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}
            onClick={() => {
              setBusy(true);
              void onRecheck().finally(() => setBusy(false));
            }}
          >
            {tr("check_again")}
          </Button>
        </div>
      }
    >
      {canRestart ? tr("engine_down_body_restart") : isDesktopApp() ? tr("engine_down_body_app") : tr("engine_down_body_web")}
      {!restartError && startError && (
        <span className="error-text mt-1 block" data-testid="engine-start-error">
          {tr("engine_restart_failed", { error: startError })}
        </span>
      )}
      {restartError && (
        <span className="error-text mt-1 block text-[var(--color-bad)]">{tr("engine_restart_failed", { error: restartError })}</span>
      )}
    </Callout>
  );
}


/** The selected PS4's helper is older than this app: update it from any screen. */
export function HelperUpdatePrompt({ engineVersion }: { engineVersion: string }) {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const addr = ps4?.addr;
  const name = ps4?.name ?? "";
  const { pathname } = useLocation();
  const [helperVersion, setHelperVersion] = useState<string | undefined>();
  const [dismissedFor, setDismissedFor] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  // A success says so for a moment and goes (the helper's line then shows it running); an error
  // stays until dismissed.
  useEffect(() => {
    if (!result?.ok) return;
    const t = setTimeout(() => setResult(null), SENT_NOTE_MS);
    return () => clearTimeout(t);
  }, [result]);

  const read = useCallback(async () => {
    if (!addr || document.visibilityState === "hidden") return;
    try {
      const s = await getConsoleStatus(addr, { quiet: true });
      const v = s.helperUp && s.paired !== false ? s.helperVersion : undefined;
      setHelperVersion(v);
      // Older or newer than this app: said in the bell too, once per helper version.
      noteHelperVersion(addr, name, v, engineVersion);
    } catch {
      setHelperVersion(undefined);
    }
  }, [addr, name, engineVersion]);

  useEffect(() => {
    setHelperVersion(undefined);
    setResult(null);
    setDismissedFor(addr ? helperDismissedFor(addr) : null);
    if (!addr) return;
    void read();
    const id = setInterval(() => void read(), HELPER_EVERY_MS);
    return () => clearInterval(id);
  }, [addr, read]);

  if (!ps4 || !addr) return null;
  const shows = helperPromptShows({ helperVersion, engineVersion, pathname, dismissedFor });
  if (!shows && !result) return null;

  const update = async () => {
    if (busyOn(useActivity.getState().entries, addr)) {
      setResult({ ok: false, text: tr("helper_stop_busy") });
      return;
    }
    setSending(true);
    setResult(null);
    try {
      if (!(await sendHelperTo(addr, ps4.name, { how: "update prompt" }))) {
        void read();
        return;
      }
      setResult({ ok: true, text: tr("helper_sent") });
      // The new helper needs a few seconds to start before it answers.
      setTimeout(() => void read(), 5000);
    } catch (e) {
      setResult({ ok: false, text: helperSendError(tr, e) });
    } finally {
      setSending(false);
    }
  };

  if (!shows && result) {
    return (
      <Callout
        tone={result.ok ? "success" : "error"}
        className="mx-3 mt-3 md:mx-6"
        title={result.text}
        onDismiss={() => setResult(null)}
      />
    );
  }

  return (
    <Callout
      tone="warn"
      className="mx-3 mt-3 md:mx-6"
      title={tr("helper_update_title")}
      onDismiss={() => {
        if (helperVersion) dismissHelperPrompt(addr, helperVersion);
        setDismissedFor(helperVersion ?? null);
        setResult(null);
      }}
      action={
        <Button
          size="sm"
          variant="primary"
          loading={sending}
          leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}
          onClick={() => void update()}
          data-testid="helper-update-now"
        >
          {tr("home_update_helper")}
        </Button>
      }
    >
      {tr("helper_update_body", { helper: helperVersion ?? "", app: engineVersion })}
      {"\n"}
      {tr("helper_update_replaces")}
      {result && (
        <span className={result.ok ? "block text-[var(--color-good)]" : "block text-[var(--color-bad)]"}>
          {result.text}
        </span>
      )}
    </Callout>
  );
}
