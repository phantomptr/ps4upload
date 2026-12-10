import { useEffect, useState } from "react";
import { Link } from "react-router";
import { useShallow } from "zustand/react/shallow";
import clsx from "clsx";
import {
  ArrowRight,
  ArrowUpDown,
  Cable,
  ChevronRight,
  Cpu,
  FolderTree,
  Gamepad2,
  HardDriveDownload,
  Loader2,
  PackagePlus,
  RefreshCw,
  Send,
  WifiOff,
  type LucideIcon,
} from "lucide-react";
import { EngineError, getRunningApp, modelNameKey, needsNewerHelper, sendHelper, type RunningApp } from "../api/engine";
import { Button } from "../components/Button";
import { RpPlayCard } from "../components/RpSetup";
import { PowerCard } from "../components/PowerCard";
import { Badge } from "../components/Badge";
import { ThanksButton } from "../components/SupportButton";
import { Card, StatusDot } from "../components/Card";
import { DriveSpace } from "../components/DriveSpace";
import { NeedConsole } from "../components/NeedConsole";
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

/** Morning, afternoon or evening, by the hour. */
export function greetingKey(hour: number): string {
  return hour < 12 ? "home_greeting_morning" : hour < 18 ? "home_greeting_afternoon" : "home_greeting_evening";
}

/** The landing screen once a PS4 is added: a greeting and the PS4's state, Remote Play, the main
 *  actions, recent games and activity, and a panel with everything about the PS4. */
export default function Home() {
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page">
      {ps4 ? (
        <HomeView key={ps4.addr} ps4={ps4} />
      ) : (
        <>
          <HomeHeader badge={null} />
          <NeedConsole />
        </>
      )}
    </div>
  );
}

type HomeBadge = { tone: "good" | "warn" | "bad"; label: string } | null;

function HomeHeader({ badge }: { badge: HomeBadge }) {
  const tr = useTr();
  return (
    <header className="mb-7 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div className="min-w-0">
        <p className="mb-1 truncate text-sm font-medium text-[var(--color-muted)]" data-testid="home-greeting">
          {tr(greetingKey(new Date().getHours()))}
        </p>
        <h1 className="text-[2.25rem] leading-[1.05] font-bold tracking-[-0.035em] sm:text-[3rem]">{tr("nav_home")}</h1>
        <p className="mt-2 max-w-2xl text-sm text-[var(--color-muted)]">{tr("home_intro")}</p>
      </div>
      <div className="flex flex-col items-start gap-2 sm:items-end">
        {badge && (
          <span data-testid="home-connection-badge">
            <Badge tone={badge.tone} size="md" dot>
              {badge.label}
            </Badge>
          </span>
        )}
        <ThanksButton />
      </div>
    </header>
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
  // "Helper sent" (and other successes) go by themselves after a moment; an error stays.
  useEffect(() => {
    if (!sendResult?.ok) return;
    const t = setTimeout(() => setSendResult(null), 6000);
    return () => clearTimeout(t);
  }, [sendResult]);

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
  const tempLine = reads ? tempsText(tr, temps) : "";
  const modelLabel = modelKey ? tr(modelKey) : status.state === "done" ? status.status.model : undefined;
  const firmware = status.state === "done" ? status.status.firmware : undefined;

  const badge: HomeBadge =
    status.state === "checking"
      ? null
      : reads
        ? { tone: "good", label: tr("home_connected") }
        : status.state === "error"
          ? { tone: "bad", label: tr("console_no_answer") }
          : { tone: "warn", label: tr("home_setup_required") };
  // Until the first answer nothing is known: "Checking…", not a call to set the PS4 up that
  // flashes by each time the app opens.
  const checking = status.state === "checking";
  const blocked = reads ? null : checking ? tr("checking") : tr("home_needs_helper_short");

  return (
    <>
      <HomeHeader badge={badge} />
      <div className="@container">
        <div className="grid gap-6 @4xl:grid-cols-[minmax(0,1fr)_21rem]">
          <div className="@container min-w-0 space-y-6">
            <RpPlayCard addr={ps4.addr} name={ps4.name || tr("ps4_default_name")} />
            {reads && volumes && <LowSpaceCard volumes={volumes} />}
            <section aria-label={tr("home_quick_actions")} className="grid grid-cols-1 gap-3 @sm:grid-cols-2 @xl:grid-cols-3">
              {ACTIONS.map((a) => (
                <ActionTile key={a.to} to={a.to} icon={a.icon} label={tr(a.key)} blocked={a.needsHelper ? blocked : null} />
              ))}
            </section>
            {reads && <RecentGames addr={ps4.addr} />}
            <PowerCard addr={ps4.addr} name={ps4.name || tr("ps4_default_name")} up={reads} />
            <HealthCard
              addr={ps4.addr}
              helper={status.state === "done" ? helper : status.state === "error" ? { up: false, needsPairing: false } : null}
              engineVersion={engineVersion}
              volumes={reads ? volumes : null}
            />
            <RecentActivity />
          </div>

          <div className="flex min-w-0 flex-col gap-6 self-start">
            <aside className="glass relative min-w-0 rounded-[var(--radius-panel)] p-5" data-testid="home-console">
              <div className="flex items-start gap-3">
                <span
                  className={clsx(
                    "grid h-10 w-10 shrink-0 place-items-center rounded-full",
                    reads
                      ? "bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]"
                      : checking
                        ? "bg-[var(--color-surface-3)] text-[var(--color-muted)]"
                        : "bg-[var(--color-warn-soft)] text-[var(--color-warn)]",
                  )}
                >
                  {reads || checking ? <Cable size={18} aria-hidden /> : <WifiOff size={18} aria-hidden />}
                </span>
                <div className="min-w-0 flex-1">
                  <h2 className="flex items-center gap-2 text-sm font-semibold">
                    <span className="truncate" dir="auto">
                      {reads ? tr("home_console_ready") : checking ? ps4.name || tr("ps4_default_name") : tr("home_connect_title")}
                    </span>
                    <button
                      type="button"
                      onClick={() => void refresh()}
                      aria-label={tr("check_again")}
                      title={tr("check_again")}
                      className="ms-auto shrink-0 rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
                    >
                      <RefreshCw size={14} aria-hidden />
                    </button>
                  </h2>
                  {!(checking && !reads) && (
                    <p className="mt-0.5 text-xs leading-relaxed text-[var(--color-muted)]">
                      {reads ? tr("home_console_ready_desc") : tr("send_helper_hint")}
                    </p>
                  )}
                </div>
              </div>

              <div className="mt-3 flex flex-col gap-2">
                {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
                {status.state === "done" && helper.old && (
                  <StatusDot tone="warn" label={tr("helper_old", { version: helper.version ?? "" })} />
                )}
                {status.state === "error" && (
                  <>
                    <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />
                    {status.error.details && (
                      <p className="text-xs break-words text-[var(--color-muted)]">{tr("err_details", { details: status.error.details })}</p>
                    )}
                  </>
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
                  <div className="flex flex-col gap-2">
                    {helper.old && <p className="text-xs text-[var(--color-muted)]">{tr("helper_old_hint", { version: engineVersion ?? "" })}</p>}
                    <Button variant="primary" className="w-full" onClick={() => void send()} disabled={sending}>
                      {sending ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Send className="h-4 w-4" aria-hidden />}
                      {sending ? tr("sending_helper") : helper.old ? tr("home_update_helper") : tr("send_helper")}
                    </Button>
                  </div>
                )}
                {sendResult && (
                  <p role="status" className={clsx("text-sm", sendResult.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]")}>
                    {sendResult.text}
                  </p>
                )}
              </div>

              <Link
                to="/connection"
                className="mt-4 flex min-h-12 items-center justify-between gap-2 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] py-1.5 ps-5 pe-1.5 text-sm font-medium shadow-[var(--edge-highlight),var(--shadow-1)] transition-colors hover:bg-[var(--color-float)]"
              >
                {tr("home_manage_connection")}
                <ArrowRight size={16} aria-hidden className="me-3 shrink-0 text-[var(--color-muted)] rtl:rotate-180" />
              </Link>

              <div className="mt-5">
                <h3 className="mb-1 text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">
                  {tr("home_console_status")}
                </h3>
                <MetricRow label={tr("home_host")} value={<span dir="ltr">{ps4.addr}</span>} />
                <MetricRow
                  label={tr("home_engine")}
                  value={engine.state === "up" ? tr("engine_running") : engine.state === "down" ? tr("engine_down") : tr("checking")}
                  tone={engine.state === "up" ? "good" : engine.state === "down" ? "bad" : undefined}
                />
                <MetricRow
                  label={tr("home_helper")}
                  value={
                    status.state !== "done"
                      ? "—"
                      : helper.up
                        ? helper.version
                          ? `v${helper.version}`
                          : tr("helper_running")
                        : tr("helper_not_running")
                  }
                  tone={helper.up ? (helper.old || helper.needsPairing ? "warn" : "good") : status.state === "done" ? "warn" : undefined}
                />
                {modelLabel && <MetricRow label={tr("console_model")} value={modelLabel} />}
                {firmware && <MetricRow label={tr("firmware")} value={<span dir="ltr">{firmware}</span>} />}
                {running && (
                  <MetricRow
                    label={tr("games_kind_game")}
                    value={running.running ? tr("home_game_running") : tr("home_no_game_running")}
                    tone={running.running ? "good" : undefined}
                  />
                )}
              </div>

              <div className="mt-5 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)] p-4">
                <h3 className="text-xs font-semibold">{tr("temperatures")}</h3>
                <p className="mt-1 text-sm text-[var(--color-muted)]">{tempLine || tr("home_needs_helper")}</p>
              </div>

              <div className="mt-5">
                <h3 className="mb-2 text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">{tr("storage")}</h3>
                {reads && volumes ? <DriveSpace volumes={volumes} /> : <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>}
              </div>
            </aside>
            <RunningNow />
          </div>
        </div>
      </div>
    </>
  );
}

function MetricRow({ label, value, tone }: { label: string; value: React.ReactNode; tone?: "good" | "warn" | "bad" }) {
  const color =
    tone === "good" ? "text-[var(--color-good)]" : tone === "warn" ? "text-[var(--color-warn)]" : tone === "bad" ? "text-[var(--color-bad)]" : "";
  return (
    <div className="metric-row">
      <span className="text-[var(--color-muted)]">{label}</span>
      <span className={clsx("min-w-0 truncate text-end font-medium", color)}>{value}</span>
    </div>
  );
}

/** A main action as an even tile: icon, name, and "Ready" or why it is off (written out, not a
 *  tooltip: a phone has no hover). */
function ActionTile({ to, icon: Icon, label, blocked }: { to: string; icon: LucideIcon; label: string; blocked: string | null }) {
  const tr = useTr();
  const content = (
    <span className="action-tile-inner">
      <span className="grid h-10 w-10 shrink-0 place-items-center rounded-2xl bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]">
        <Icon size={18} aria-hidden />
      </span>
      <span className="min-w-0 max-w-full flex-1">
        <span className="line-clamp-2 block text-[0.9375rem] font-medium leading-tight tracking-[-0.01em]">{label}</span>
        <span className="mt-0.5 block truncate text-[0.6875rem] text-[var(--color-muted)]">{blocked ?? tr("home_ready")}</span>
      </span>
      {!blocked && <ChevronRight size={16} aria-hidden className="action-tile-chevron shrink-0 text-[var(--color-muted)] rtl:rotate-180" />}
    </span>
  );
  return blocked ? (
    <div aria-disabled="true" className="action-tile">
      {content}
    </div>
  ) : (
    <Link to={to} className="action-tile">
      {content}
    </Link>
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

const ACTIONS: { to: string; key: string; icon: LucideIcon; needsHelper: boolean }[] = [
  { to: "/install", key: "home_action_install", icon: PackagePlus, needsHelper: true },
  { to: "/transfers", key: "home_action_upload", icon: ArrowUpDown, needsHelper: true },
  { to: "/games", key: "home_action_games", icon: Gamepad2, needsHelper: true },
  { to: "/files", key: "home_action_files", icon: FolderTree, needsHelper: true },
  { to: "/saves", key: "home_action_saves", icon: HardDriveDownload, needsHelper: true },
  { to: "/payloads", key: "home_action_payloads", icon: Cpu, needsHelper: false },
];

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

type RecentFilter = "all" | "done" | "failed";

function RecentActivity() {
  const tr = useTr();
  const [filter, setFilter] = useState<RecentFilter>("all");
  const recent = useActivity(
    useShallow((s) =>
      s.entries.filter((e) => e.outcome !== "running" && (filter === "all" || e.outcome === filter)).slice(0, RECENT),
    ),
  );
  const filters: { id: RecentFilter; key: string }[] = [
    { id: "all", key: "home_recent_all" },
    { id: "done", key: "home_recent_done" },
    { id: "failed", key: "home_recent_failed" },
  ];
  return (
    <section>
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <h2 className="min-w-[10rem] flex-1 text-[1.125rem] font-semibold tracking-[-0.01em]">{tr("home_recent_activity")}</h2>
        <div role="group" aria-label={tr("home_recent_filter")} className="flex flex-wrap items-center gap-2">
          {filters.map((f) => (
            <button key={f.id} type="button" aria-pressed={filter === f.id} onClick={() => setFilter(f.id)} className="chip min-h-9 px-4 text-xs font-medium">
              {tr(f.key)}
            </button>
          ))}
        </div>
        <Link to="/activity" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("home_see_all")}
        </Link>
      </div>
      <Card>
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
    </section>
  );
}
