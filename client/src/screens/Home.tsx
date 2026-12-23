import { useEffect, useState } from "react";
import { Link } from "react-router";
import { useShallow } from "zustand/react/shallow";
import clsx from "clsx";
import {
  ArrowRight,
  Cable,
  ChevronRight,
  FolderTree,
  Gamepad2,
  PackagePlus,
  Rocket,
  Save,
  Upload,
  RefreshCw,
  WifiOff,
  type LucideIcon,
} from "lucide-react";
import { getRunningApp, modelNameKey, needsNewerHelper, type RunningApp } from "../api/engine";
import { PlayCard } from "../components/PlayCard";
import { PowerCard } from "../components/PowerCard";
import { Badge } from "../components/Badge";
import { ThanksButton } from "../components/SupportButton";
import { Card, StatusDot } from "../components/Card";
import { DriveSpace } from "../components/DriveSpace";
import { PairButton } from "../components/PairingDialog";
import { RoomsOpenLine } from "../components/RoomsOpenLine";
import { ConsoleAway } from "../components/ConsoleAway";
import { HelperSendButton, HelperSendStatus } from "../components/HelperSendStatus";
import { NeedConsole } from "../components/NeedConsole";
import { usePayloadsStore } from "../lib/payloads";
import { RunningRow, useRunning } from "../components/RunningJobs";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import { useTemps } from "../lib/useTemps";
import { useActivity } from "../state/activity";
import type { SavedConsole } from "../state/consoles";
import { TvJoinCard } from "./Play/TvJoinCard";
import { useTr } from "../state/lang";
import { lightKey } from "../state/consoleStatus";
import { useHelperSend } from "../state/helperSend";
import { useSelectedConsole } from "../state/selectedConsole";
import { Row as ActivityRow } from "./Activity";
import { HealthCard, LowSpaceCard, NotificationsCard, RecentGames, ServersCard } from "./HomeCards";
import { greetingPart, useGreetedName, userInitials } from "./homeUser";
import { consoleOnTailnet, useTailnet, viaText } from "../state/tailnet";

/** Finished Activity entries Home shows. */
const RECENT = 5;
/** How often the running game is asked for. */
const RUNNING_EVERY_MS = 15000;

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
          <TvJoinCard className="mb-6" />
          <HomeHeader badge={null} name={null} />
          <RoomsOpenLine testId="home-rooms-open" />
          <NeedConsole />
        </>
      )}
    </div>
  );
}

type HomeBadge = { tone: "good" | "warn" | "bad" | "accent"; label: string } | null;

function HomeHeader({ badge, name }: { badge: HomeBadge; name: string | null }) {
  const tr = useTr();
  const part = greetingPart(new Date().getHours());
  return (
    <header className="mb-7 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div className="min-w-0">
        <div className="mb-1 flex min-w-0 items-center gap-2.5" data-testid="home-greeting">
          {name && (
            <span
              aria-hidden
              className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-[var(--color-accent-soft)] text-xs font-semibold text-[var(--color-accent-bright)] ring-1 ring-[var(--color-border)]"
            >
              {userInitials(name)}
            </span>
          )}
          <p className="min-w-0 truncate text-sm font-medium text-[var(--color-muted)]">
            {name ? tr(`v5_home_greeting_${part}_name`, { name }) : tr(`home_greeting_${part}`)}
          </p>
        </div>
        <h1 className="font-display text-[1.8rem] leading-[1.15] font-semibold tracking-[-0.02em] sm:text-[2.4rem]">{tr("nav_home")}</h1>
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
  // A helper that was sent answers now: everything it shows comes with it.
  const sent = useHelperSend(ps4.addr);
  const answered = sent?.kind === "up";
  useEffect(() => {
    if (answered) void refresh();
  }, [answered, refresh]);
  const goldhen = usePayloadsStore((s) => s.said[ps4.addr]?.runs === "goldhen");

  const modelKey = status.state === "done" ? modelNameKey(status.status.model) : undefined;
  const modelLabel = modelKey ? tr(modelKey) : status.state === "done" ? status.status.model : undefined;
  const firmware = status.state === "done" ? status.status.firmware : undefined;

  // Asleep: nothing needs setting up, the PS4 only needs a wake.
  const resting = !reads && status.state === "done" && !!status.status.resting;
  const greeted = useGreetedName(reads ? ps4.addr : "");
  const tailnet = useTailnet();
  const onTailnet = consoleOnTailnet(tailnet, ps4.addr);

  const badge: HomeBadge =
    status.state === "checking"
      ? null
      : reads
        ? { tone: "good", label: tr("home_connected") }
        : status.state === "error"
          ? { tone: "bad", label: tr("console_no_answer") }
          : resting
            ? { tone: "accent", label: tr("v5_home_rest_mode") }
            : { tone: "warn", label: tr(lightKey(helper.needsPairing ? "pairing" : "idle")) };
  const needs = !reads && status.state !== "checking";
  // Until the first answer nothing is known: "Checking…", not a call to set the PS4 up that
  // flashes by each time the app opens.
  const checking = status.state === "checking";
  const away = status.state === "error" && status.error.key === "console_no_answer";
  const blocked = reads
    ? null
    : checking
      ? tr("checking")
      : resting
        ? tr("v5_home_rest_mode")
        : away
          ? tr("console_no_answer")
          : helper.needsPairing
            ? tr("pair_title")
            : tr("home_needs_helper_short");
  // Its state, in the same words as everywhere: a PS4 that was added is never one to "connect".
  const heading = reads
    ? tr("home_console_ready")
    : checking || resting
      ? ps4.name || tr("ps4_default_name")
      : tr(lightKey(helper.needsPairing ? "pairing" : status.state === "error" ? "down" : "idle"));
  const next = reads
    ? tr("home_console_ready_desc")
    : resting
      ? tr("power_wake_ps4_hint")
      : helper.needsPairing
        ? tr("helper_running")
        : away
          ? null
          : tr(goldhen ? "send_helper_goldhen_hint" : "send_helper_hint");

  return (
    <>
      {/* A TV: joining a friend's game first. Nothing else changes. */}
      <TvJoinCard className="mb-6" />
      <HomeHeader badge={badge} name={greeted} />
      <div className="@container">
        <div className="grid gap-6 @4xl:grid-cols-[minmax(0,1fr)_21rem]">
          <div className="@container min-w-0 space-y-6">
            <PlayCard addr={ps4.addr} name={ps4.name || tr("ps4_default_name")} />
            <RoomsOpenLine testId="home-rooms-open" />
            <section aria-label={tr("home_quick_actions")} className="grid grid-cols-1 gap-3 @sm:grid-cols-2 @xl:grid-cols-3">
              {ACTIONS.map((a) => (
                <ActionTile key={a.to} to={a.to} icon={a.icon} label={tr(a.key)} blocked={a.needsHelper ? blocked : resting && a.to.startsWith("/payloads") ? tr("v5_home_rest_mode") : null} />
              ))}
            </section>
            {reads && <RecentGames addr={ps4.addr} />}
            <PowerCard addr={ps4.addr} name={ps4.name || tr("ps4_default_name")} up={reads} />
            {reads && volumes && <LowSpaceCard volumes={volumes} />}
            <HealthCard
              addr={ps4.addr}
              helper={status.state === "done" ? helper : status.state === "error" ? { up: false, needsPairing: false } : null}
              engineVersion={engineVersion}
              volumes={reads ? volumes : null}
            />
            <RecentActivity />
          </div>

          {/* In one column, a PS4 that needs something comes first: its button was below everything
              that waits for it. */}
          <div className={clsx("flex min-w-0 flex-col gap-6 self-start", needs && "@max-4xl:contents")}>
            <aside className={clsx("glass relative min-w-0 rounded-[var(--radius-panel)] p-5", needs && "@max-4xl:order-first")} data-testid="home-console">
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
                      {heading}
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
                  {!(checking && !reads) && next && <p className="mt-0.5 text-xs leading-relaxed text-[var(--color-muted)]">{next}</p>}
                </div>
              </div>

              <div className="mt-3 flex flex-col gap-2">
                {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
                {status.state === "done" && helper.old && (
                  <StatusDot tone="warn" label={tr("helper_old", { version: helper.version ?? "" })} />
                )}
                {status.state === "error" && (
                  <>
                    {/* (No answer is the heading.) */}
                    {!away && <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />}
                    {status.error.details && (
                      <p className="text-xs break-words text-[var(--color-muted)]">{tr("err_details", { details: status.error.details })}</p>
                    )}
                  </>
                )}
                {helper.needsPairing && (
                  <div className="flex flex-col items-start gap-2">
                    <p className="text-sm">{tr("session_needs_pairing")}</p>
                    <PairButton addr={ps4.addr} />
                  </div>
                )}
                {away && <ConsoleAway addr={ps4.addr} text={tr("console_away_hint")} />}
                {status.state !== "checking" && !resting && (!helper.up || helper.old) && (
                  <div className="flex flex-col gap-2">
                    {helper.old && <p className="text-xs text-[var(--color-muted)]">{tr("helper_old_hint", { version: engineVersion ?? "" })}</p>}
                    {/* One that does not answer at all is looked for first. */}
                    <HelperSendButton
                      addr={ps4.addr}
                      name={ps4.name}
                      how="home"
                      variant={away ? "secondary" : "primary"}
                      className="w-full"
                      label={helper.old ? tr("home_update_helper") : undefined}
                    />
                  </div>
                )}
                {!resting && !(away && sent?.kind === "away") && <HelperSendStatus addr={ps4.addr} name={ps4.name} />}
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
                        : resting
                          ? tr("v5_home_rest_mode")
                          : tr("helper_not_running")
                  }
                  tone={helper.up ? (helper.old || helper.needsPairing ? "warn" : "good") : status.state === "done" ? "warn" : undefined}
                />
                {onTailnet && (
                  <MetricRow
                    label={tr("net_tailscale")}
                    value={viaText(tr, onTailnet) || <span dir="ltr">{onTailnet.ip}</span>}
                    tone={onTailnet.via === "lan" ? undefined : "good"}
                  />
                )}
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
                {reads && temps ? (
                  <div className="mt-2 grid grid-cols-2 gap-2">
                    <SensorMetric label={tr("v5_home_cpu")} value={temps.cpu} />
                    <SensorMetric label={tr("v5_home_soc")} value={temps.soc} />
                  </div>
                ) : (
                  <p className="mt-1 text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>
                )}
              </div>

              <div className="mt-5">
                <h3 className="mb-2 text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">{tr("storage")}</h3>
                {reads && volumes ? <DriveSpace volumes={volumes} /> : <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>}
              </div>
            </aside>
            <RunningNow />
            <NotificationsCard />
          </div>
        </div>
        <div className="mt-6">
          <ServersCard />
        </div>
      </div>
    </>
  );
}

function SensorMetric({ label, value }: { label: string; value: number | null }) {
  return (
    <div className="rounded-2xl bg-[var(--color-surface-raised)] px-3 py-2">
      <div className="text-[0.625rem] uppercase tracking-wide text-[var(--color-muted)]">{label}</div>
      <div className="mt-0.5 text-base font-semibold tabular-nums" dir="ltr">
        {value === null ? "—" : `${value} °C`}
      </div>
    </div>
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
  { to: "/send", key: "nav_install", icon: Upload, needsHelper: true },
  // A payload goes to the PS4's loader, not to the helper.
  { to: "/payloads?tab=send", key: "home_action_payloads", icon: Rocket, needsHelper: false },
  { to: "/games", key: "home_action_games", icon: Gamepad2, needsHelper: true },
  { to: "/files", key: "home_action_files", icon: FolderTree, needsHelper: true },
  { to: "/saves", key: "home_action_saves", icon: Save, needsHelper: true },
  { to: "/workshop", key: "nav_workshop", icon: PackagePlus, needsHelper: false },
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
        <Link to="/tasks" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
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
