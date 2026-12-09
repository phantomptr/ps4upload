/**
 * The banners above every screen, only when the person has something to do: the app's engine
 * does not answer, a newer PS4Upload is out, or the PS4's helper is older than this app.
 */
import { useCallback, useEffect, useState } from "react";
import { Link, useLocation } from "react-router";
import { RefreshCw, Sparkles } from "lucide-react";
import { getConsoleStatus, getEngineVersion, sendHelper } from "../api/engine";
import { Button } from "../components/Button";
import { Callout } from "../components/Callout";
import { logAction } from "../lib/appLog";
import { isDesktopApp } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { usePayloadsStore } from "../lib/payloads";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { helperPromptShows, updateToShow } from "../lib/shellBanners";
import { track, useActivity } from "../state/activity";
import { useAppUpdates } from "../state/appUpdates";
import { busyOn } from "../lib/stopHelper";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

/** How often the engine is asked whether it is there. */
const ENGINE_EVERY_MS = 10000;
/** How often the PS4's helper version is asked (screens ask for their own needs more often). */
const HELPER_EVERY_MS = 60000;
/** Wait after the app opens before asking GitHub (through the engine) about a newer version. */
const UPDATE_DELAY_MS = 5000;
const UPDATE_POLL_MS = 5 * 60 * 1000;
const UPDATE_DISMISSED_KEY = "ps4upload.updateBannerDismissed.v1";

type EngineState = { state: "checking" } | { state: "up"; version: string } | { state: "down" };

/** The engine's version, asked again every 10 s; `recheck` asks now. */
function useEngine(): { engine: EngineState; recheck: () => Promise<void> } {
  const [engine, setEngine] = useState<EngineState>({ state: "checking" });
  const recheck = useCallback(async () => {
    try {
      const v = await getEngineVersion({ quiet: true });
      setEngine({ state: "up", version: v.version });
    } catch {
      setEngine({ state: "down" });
    }
  }, []);
  useEffect(() => {
    void recheck();
    const id = setInterval(() => void recheck(), ENGINE_EVERY_MS);
    return () => clearInterval(id);
  }, [recheck]);
  return { engine, recheck };
}

export function ShellBanners() {
  const { engine, recheck } = useEngine();
  const ps4 = useSelectedConsole();
  if (engine.state === "down") return <EngineDownBanner onRecheck={recheck} />;
  return (
    <>
      <UpdateBanner />
      {engine.state === "up" && <HelperUpdatePrompt key={ps4?.addr ?? "none"} engineVersion={engine.version} />}
    </>
  );
}

/** The engine does not answer: nothing on any screen works until it does. */
export function EngineDownBanner({ onRecheck }: { onRecheck: () => Promise<void> }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  return (
    <Callout
      tone="error"
      className="mx-3 mt-3 md:mx-6"
      title={tr("engine_down_title")}
      action={
        <Button
          size="sm"
          variant="secondary"
          loading={busy}
          leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}
          onClick={() => {
            setBusy(true);
            void onRecheck().finally(() => setBusy(false));
          }}
        >
          {tr("check_again")}
        </Button>
      }
    >
      {isDesktopApp() ? tr("engine_down_body_app") : tr("engine_down_body_web")}
    </Callout>
  );
}

/** A newer PS4Upload is out: What's new installs it (on a computer) or links to it. Closed once
 *  per version. */
export function UpdateBanner() {
  const tr = useTr();
  const { pathname } = useLocation();
  const check = useAppUpdates((s) => s.check);
  const checkNow = useAppUpdates((s) => s.checkNow);
  const [dismissed, setDismissed] = useState(() => safeGetItem(UPDATE_DISMISSED_KEY));
  useEffect(() => {
    const checkWhenVisible = () => {
      if (document.visibilityState !== "hidden") void checkNow();
    };
    const start = setTimeout(checkWhenVisible, UPDATE_DELAY_MS);
    const poll = setInterval(checkWhenVisible, UPDATE_POLL_MS);
    document.addEventListener("visibilitychange", checkWhenVisible);
    return () => {
      clearTimeout(start);
      clearInterval(poll);
      document.removeEventListener("visibilitychange", checkWhenVisible);
    };
  }, [checkNow]);
  const version = updateToShow(check.state === "done" ? check.result : null, dismissed);
  if (!version || pathname === "/changelog" || pathname === "/settings") return null;
  return (
    <Callout
      tone="info"
      className="mx-3 mt-3 md:mx-6"
      title={tr("update_banner_title", { version })}
      onDismiss={() => {
        safeSetItem(UPDATE_DISMISSED_KEY, version);
        setDismissed(version);
      }}
      action={
        <Link
          to="/settings"
          className="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Sparkles className="h-4 w-4" aria-hidden />
          {tr("update_title")}
        </Link>
      }
    />
  );
}

/** Helper versions the person closed the prompt for, by PS4 (until the app restarts). */
const helperDismissed = new Map<string, string>();

/** The selected PS4's helper is older than this app: update it from any screen. */
export function HelperUpdatePrompt({ engineVersion }: { engineVersion: string }) {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const addr = ps4?.addr;
  const { pathname } = useLocation();
  const [helperVersion, setHelperVersion] = useState<string | undefined>();
  const [dismissedFor, setDismissedFor] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);

  const read = useCallback(async () => {
    if (!addr || document.visibilityState === "hidden") return;
    try {
      const s = await getConsoleStatus(addr, { quiet: true });
      setHelperVersion(s.helperUp ? s.helperVersion : undefined);
    } catch {
      setHelperVersion(undefined);
    }
  }, [addr]);

  useEffect(() => {
    setHelperVersion(undefined);
    setResult(null);
    setDismissedFor(addr ? (helperDismissed.get(addr) ?? null) : null);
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
      await track("helper", ps4.name || addr, { addr }, () =>
        sendHelper(addr, undefined, usePayloadsStore.getState().portFor(addr)),
      );
      logAction("send helper (update prompt)");
      setResult({ ok: true, text: tr("helper_sent") });
      // The new helper needs a few seconds to start before it answers.
      setTimeout(() => void read(), 5000);
    } catch (e) {
      setResult({ ok: false, text: errorText(tr, e) });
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
        if (helperVersion) helperDismissed.set(addr, helperVersion);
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
