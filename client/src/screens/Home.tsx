import { useEffect, useState } from "react";
import { Link } from "react-router";
import { useShallow } from "zustand/react/shallow";
import clsx from "clsx";
import {
  ArrowUpDown,
  Cpu,
  Gamepad2,
  HardDriveDownload,
  Loader2,
  PackagePlus,
  RefreshCw,
  Search as SearchIcon,
  Send,
  Thermometer,
  type LucideIcon,
} from "lucide-react";
import { EngineError, getRunningApp, modelNameKey, needsNewerHelper, sendHelper, type RunningApp } from "../api/engine";
import { Button } from "../components/Button";
import { RpSetupHomeCard } from "../components/RpSetup";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { DriveSpace } from "../components/DriveSpace";
import { NeedConsole } from "../components/NeedConsole";
import { WhatsNewNotice } from "../components/WhatsNewNotice";
import { RunningRow, useRunning } from "../components/RunningJobs";
import { logAction } from "../lib/appLog";
import { errorText, withDetails } from "../lib/errorText";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import { tempsText, useTemps } from "../lib/useTemps";
import { track, useActivity } from "../state/activity";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { usePayloadsStore } from "../lib/payloads";
import { useSelectedConsole } from "../state/selectedConsole";
import { Row as ActivityRow } from "./Activity";
import { HealthCard, LowSpaceCard, RecentGames } from "./HomeCards";

/** Finished Activity entries Home shows. */
const RECENT = 5;
/** How often the running game is asked for. */
const RUNNING_EVERY_MS = 15000;

/** The landing screen once a PS4 is added: the PS4 at a glance, what runs, and where to go. */
export default function Home() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_home")} description={tr("home_intro")} help="connect" />
      <WhatsNewNotice />
      {ps4 ? <HomeView key={ps4.addr} ps4={ps4} /> : <NeedConsole />}
    </div>
  );
}

function HomeView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  const engineVersion = engine.state === "up" ? engine.version : undefined;
  const { status, volumes, refresh } = useConsoleStatus(ps4.addr);
  const helper = helperState(status, engineVersion);
  const reads = helper.up && !helper.needsPairing;
  const temps = useTemps(ps4.addr, reads);
  const running = useRunningApp(ps4.addr, reads);
  const [sending, setSending] = useState(false);
  const [sendResult, setSendResult] = useState<{ ok: boolean; text: string } | null>(null);

  const send = async () => {
    setSending(true);
    setSendResult(null);
    try {
      await track("helper", ps4.name || ps4.addr, { addr: ps4.addr }, () =>
        sendHelper(ps4.addr, undefined, usePayloadsStore.getState().portFor(ps4.addr)),
      );
      logAction("send helper (home)");
      setSendResult({ ok: true, text: tr("helper_sent") });
      // The helper needs a few seconds to start before it answers.
      setTimeout(() => void refresh(), 5000);
    } catch (e) {
      setSendResult({
        ok: false,
        text: e instanceof EngineError && e.kind === "unreachable" ? errorText(tr, e) : withDetails(tr, "send_failed", e),
      });
    } finally {
      setSending(false);
    }
  };

  const modelKey = status.state === "done" ? modelNameKey(status.status.model) : undefined;
  const details =
    status.state === "done"
      ? [
          modelKey ? tr(modelKey) : status.status.model,
          status.status.firmware ? tr("firmware_version", { version: status.status.firmware }) : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : "";
  const tempLine = reads ? tempsText(tr, temps) : "";

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      {reads && volumes && <LowSpaceCard volumes={volumes} />}
      <Card
        className="lg:col-span-2"
        title={
          <span className="flex flex-wrap items-baseline gap-2">
            <span>{ps4.name || tr("ps4_default_name")}</span>
            <span className="font-mono text-sm font-normal text-[var(--color-muted)]" dir="ltr">
              {ps4.addr}
            </span>
          </span>
        }
        actions={
          <>
            <Link
              to="/connection"
              className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
            >
              {tr("home_manage_consoles")}
            </Link>
            <Button variant="ghost" onClick={() => void refresh()} aria-label={tr("check_again")} title={tr("check_again")}>
              <RefreshCw className="h-4 w-4" aria-hidden />
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-2">
          {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
          {status.state === "done" && helper.up && !helper.old && (
            <StatusDot
              tone={helper.needsPairing ? "warn" : "good"}
              label={helper.version ? tr("helper_running_version", { version: helper.version }) : tr("helper_running")}
            />
          )}
          {status.state === "done" && helper.old && (
            <StatusDot tone="warn" label={tr("helper_old", { version: helper.version ?? "" })} />
          )}
          {status.state === "done" && !helper.up && <StatusDot tone="warn" label={tr("helper_not_running")} />}
          {status.state === "error" && (
            <>
              <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />
              {status.error.details && (
                <p className="text-xs break-words text-[var(--color-muted)]">
                  {tr("err_details", { details: status.error.details })}
                </p>
              )}
            </>
          )}
          {details && <p className="text-sm text-[var(--color-muted)]">{details}</p>}
          {tempLine && <p className="text-sm text-[var(--color-muted)]">{tempLine}</p>}
          {running && (
            <p className="flex items-center gap-2 text-sm">
              <Gamepad2 className="h-4 w-4 text-[var(--color-muted)]" aria-hidden />
              {running.running ? tr("home_game_running") : tr("home_no_game_running")}
            </p>
          )}
          {helper.needsPairing && (
            <p className="text-sm">
              {tr("home_needs_pairing")}{" "}
              <Link to="/connection" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                {tr("open_connection")}
              </Link>
            </p>
          )}
          {status.state !== "checking" && (!helper.up || helper.old) && (
            <div className="flex flex-col gap-2 pt-1">
              <p className="text-sm text-[var(--color-muted)]">
                {helper.old ? tr("helper_old_hint", { version: engineVersion ?? "" }) : tr("send_helper_hint")}
              </p>
              <div>
                <Button variant="primary" onClick={() => void send()} disabled={sending}>
                  {sending ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Send className="h-4 w-4" aria-hidden />}
                  {sending ? tr("sending_helper") : helper.old ? tr("home_update_helper") : tr("send_helper")}
                </Button>
              </div>
            </div>
          )}
          {sendResult && (
            <p role="status" className={clsx("text-sm", sendResult.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]")}>
              {sendResult.text}
            </p>
          )}
        </div>
      </Card>

      <Card title={tr("storage")}>
        {reads && volumes ? (
          <DriveSpace volumes={volumes} />
        ) : (
          <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>
        )}
      </Card>

      <HealthCard
        addr={ps4.addr}
        helper={status.state === "done" ? helper : status.state === "error" ? { up: false, needsPairing: false } : null}
        engineVersion={engineVersion}
        volumes={reads ? volumes : null}
      />

      <QuickActions />

      {reads && <RecentGames addr={ps4.addr} />}

      {reads && <RpSetupHomeCard addr={ps4.addr} />}

      <RunningNow />

      <RecentActivity />
    </div>
  );
}

/** Whether a game is open, asked every 15 s while `enabled`; null until it answers, and for a
 *  helper that cannot tell (then it stops asking). */
function useRunningApp(addr: string, enabled: boolean): RunningApp | null {
  const [app, setApp] = useState<RunningApp | null>(null);
  useEffect(() => {
    setApp(null);
    if (!enabled) return;
    let stopped = false;
    const read = async () => {
      if (stopped || document.visibilityState === "hidden") return;
      try {
        const a = await getRunningApp(addr, { quiet: true });
        if (!stopped) setApp(a);
      } catch (e) {
        if (stopped) return;
        setApp(null);
        if (needsNewerHelper(e)) {
          stopped = true;
          clearInterval(timer);
        }
      }
    };
    const timer = setInterval(() => void read(), RUNNING_EVERY_MS);
    void read();
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [addr, enabled]);
  return app;
}

const ACTIONS: { to: string; key: string; icon: LucideIcon }[] = [
  { to: "/transfers", key: "home_action_upload", icon: ArrowUpDown },
  { to: "/install", key: "home_action_install", icon: PackagePlus },
  { to: "/games", key: "home_action_games", icon: Gamepad2 },
  { to: "/saves", key: "home_action_saves", icon: HardDriveDownload },
  { to: "/payloads", key: "home_action_payloads", icon: Cpu },
  { to: "/search", key: "nav_search", icon: SearchIcon },
  { to: "/hardware", key: "nav_hardware", icon: Thermometer },
];

function QuickActions() {
  const tr = useTr();
  return (
    <Card title={tr("home_quick_actions")}>
      <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
        {ACTIONS.map((a) => {
          const Icon = a.icon;
          return (
            <li key={a.to}>
              <Link
                to={a.to}
                className="flex min-h-16 flex-col items-center justify-center gap-1.5 rounded-[var(--radius-field)] bg-[var(--color-surface)] px-2 py-3 text-center text-sm font-medium hover:bg-[var(--color-surface-2)]"
              >
                <Icon className="h-5 w-5 text-[var(--color-accent-bright)]" aria-hidden />
                <span>{tr(a.key)}</span>
              </Link>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}

function RunningNow() {
  const tr = useTr();
  const running = useRunning();
  return (
    <Card title={tr("activity_running_title")}>
      {running.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("home_nothing_running")}</p>
      ) : (
        <ul className="flex flex-col gap-4">
          {running.map((e) => (
            <li key={e.id}>
              <RunningRow entry={e} />
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function RecentActivity() {
  const tr = useTr();
  const recent = useActivity(
    useShallow((s) => s.entries.filter((e) => e.outcome !== "running").slice(0, RECENT)),
  );
  return (
    <Card
      title={tr("home_recent_activity")}
      actions={
        <Link to="/activity" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("home_see_all")}
        </Link>
      }
    >
      {recent.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("home_no_activity")}</p>
      ) : (
        <ul className="divide-y divide-[var(--color-border)]">
          {recent.map((e) => (
            <ActivityRow key={e.id} entry={e} />
          ))}
        </ul>
      )}
    </Card>
  );
}
