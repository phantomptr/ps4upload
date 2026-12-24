import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { ListChecks, Square, Wand2 } from "lucide-react";
import { getCollection } from "../api/collection";
import {
  consolePackages,
  deleteLeftovers,
  getRunningApp,
  getVolumes,
  listGames,
  uninstall,
  waitForDelete,
  type CleanupItem,
  type Volume,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { formatDate } from "../lib/formatDate";
import { LARGEST_GAMES_LINK } from "../lib/gamesTab";
import {
  gibText,
  parseSizeGib,
  planSpace,
  planWith,
  roomOn,
  spaceCandidates,
  type SpaceCandidate,
  type SpaceDrive,
  type SpacePlan,
} from "../lib/spacePlan";
import { track } from "../state/activity";
import { useLangStore, useTr, type Translator } from "../state/lang";
import { usePlayTime } from "../state/playTime";
import { Badge, type BadgeTone } from "./Badge";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { useConfirm } from "./ConfirmDialog";
import { ErrorCard } from "./ErrorCard";
import { Input } from "./Input";
import { Select } from "./Select";
import { Spinner } from "./Spinner";

type StepState = "waiting" | "running" | "done" | "failed" | "stopped";
interface Step {
  state: StepState;
  why?: string;
}

const STATE: Record<StepState, { key: string; tone: BadgeTone }> = {
  waiting: { key: "cleanup_plan_state_waiting", tone: "neutral" },
  running: { key: "cleanup_plan_state_running", tone: "accent" },
  done: { key: "cleanup_plan_state_done", tone: "good" },
  failed: { key: "cleanup_plan_state_failed", tone: "bad" },
  stopped: { key: "cleanup_plan_state_stopped", tone: "neutral" },
};

/** What the plan does, in a line. */
function summary(tr: Translator, plan: SpacePlan): string {
  const picked = plan.candidates.filter((c) => plan.selected.has(c.id));
  const leftovers = picked.filter((c) => c.kind === "leftover");
  const games = picked.filter((c) => c.kind === "uninstall");
  const parts: string[] = [];
  if (leftovers.length > 0)
    parts.push(tr("cleanup_plan_sum_leftovers", { size: formatBytes(leftovers.reduce((n, c) => n + c.bytes, 0)) }));
  if (games.length > 0) parts.push(tr("cleanup_plan_sum_uninstall", { names: games.map((c) => c.label).join(", ") }));
  if (parts.length === 0) return tr("cleanup_plan_sum_none");
  return tr("cleanup_plan_sum", { size: formatBytes(plan.freedBytes), steps: parts.join("; ") });
}

/** Clears one thing; throws with the reason when it could not. */
async function clearOne(addr: string, c: SpaceCandidate, tr: Translator): Promise<void> {
  if (c.kind === "uninstall") {
    await track("uninstall", c.label, { addr, detail: c.target, totalBytes: c.bytes }, async () => {
      // Looked at again: it may have been started since the plan was made.
      const now = await getRunningApp(addr).catch(() => null);
      if (now?.titleId === c.target) throw new Error(tr("err_game_running"));
      await uninstall(addr, c.target, "game");
    });
    return;
  }
  await track("delete", c.label, { addr, detail: c.target, totalBytes: c.bytes }, async () => {
    const r = await deleteLeftovers(addr, [c.target]);
    if (r.refused.length > 0) throw new Error(tr("cleanup_refused", { n: 1 }));
    for (const j of r.jobs) await waitForDelete(addr, j.job, j.path);
  });
}

/** Clean Up › Make room: type a size, pick a drive, get a plan, tick what you agree with, and "Do
 *  it". Leftovers go first, then games the Collection has a copy of. */
export function SpacePlanner({
  addr,
  leftovers,
  neededBytes,
  onClose,
  onRan,
}: {
  addr: string;
  /** The finished scan's list; null while there is none. */
  leftovers: CleanupItem[] | null;
  /** The size asked for in the link (a refused install); 0 for none. */
  neededBytes: number;
  onClose: () => void;
  /** After a run: the list is read again. */
  onRan: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const lang = useLangStore((s) => s.lang);
  const played = usePlayTime((s) => s.byConsole[addr]);
  const { confirm, dialog } = useConfirm();
  const [volumes, setVolumes] = useState<Volume[] | null>(null);
  const [size, setSize] = useState(() => gibText(neededBytes));
  const [drive, setDrive] = useState<SpaceDrive>("internal");
  const [planning, setPlanning] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [made, setMade] = useState<{ candidates: SpaceCandidate[]; short: number } | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [steps, setSteps] = useState<Record<string, Step> | null>(null);
  const [running, setRunning] = useState(false);
  const [roomAfter, setRoomAfter] = useState<number | null>(null);
  const stop = useRef(false);
  useEffect(
    () => () => {
      // Left: the step under way finishes, the rest are not started.
      stop.current = true;
    },
    [],
  );

  useEffect(() => {
    let gone = false;
    getVolumes(addr).then(
      (v) => !gone && setVolumes(v),
      (e: unknown) => !gone && setError(e),
    );
    return () => {
      gone = true;
    };
  }, [addr]);

  const drives = (["internal", "extended"] as const).filter((d) => roomOn(volumes ?? [], d) !== null);
  const need = parseSizeGib(size);
  const plan = useMemo(() => (made ? planWith(made.candidates, made.short, selected) : null), [made, selected]);

  const makePlan = async () => {
    if (!need || !leftovers) return;
    setPlanning(true);
    setError(null);
    setMade(null);
    setSteps(null);
    setRoomAfter(null);
    try {
      const [vols, packages, games, collection, now] = await Promise.all([
        getVolumes(addr),
        // Without it no package file is offered; what else there is still makes a plan.
        consolePackages(addr).catch(() => []),
        listGames(addr, true),
        getCollection(addr),
        getRunningApp(addr).catch(() => null),
      ]);
      const candidates = spaceCandidates({
        drive,
        leftovers,
        packages,
        games,
        collection: collection.titles,
        played,
        running: now?.titleId ?? null,
        nowMs: Date.now(),
      });
      const proposed = planSpace(candidates, need, roomOn(vols, drive) ?? 0);
      setVolumes(vols);
      setMade({ candidates, short: proposed.shortBytes });
      setSelected(proposed.selected);
    } catch (e) {
      setError(e);
    } finally {
      setPlanning(false);
    }
  };

  const run = async () => {
    if (!plan) return;
    const picked = plan.candidates.filter((c) => plan.selected.has(c.id));
    const gone = picked.filter((c) => c.kind === "leftover");
    const yes = await confirm({
      title: tr("cleanup_plan_confirm_title", { size: formatBytes(plan.freedBytes) }),
      body: tr("cleanup_plan_confirm_body"),
      details: [
        ...gone.map((c) => c.target),
        ...picked
          .filter((c) => c.kind === "uninstall")
          .map((c) => tr("cleanup_plan_confirm_uninstall", { name: c.label, size: formatBytes(c.bytes) })),
      ],
      confirmLabel: tr("cleanup_plan_do_it"),
      danger: true,
    });
    if (!yes) return;
    logAction(`cleanup: make room, ${picked.length} step(s)`);
    stop.current = false;
    setRunning(true);
    const now: Record<string, Step> = Object.fromEntries(picked.map((c) => [c.id, { state: "waiting" }]));
    const set = (id: string, step: Step) => {
      now[id] = step;
      setSteps({ ...now });
    };
    setSteps({ ...now });
    for (const c of picked) {
      if (stop.current) {
        set(c.id, { state: "stopped" });
        continue;
      }
      set(c.id, { state: "running" });
      try {
        await clearOne(addr, c, tr);
        set(c.id, { state: "done" });
      } catch (e) {
        // One that could not go does not hold up the others.
        set(c.id, { state: "failed", why: errorText(tr, e) });
      }
    }
    setRunning(false);
    try {
      const after = await getVolumes(addr, { quiet: true });
      setVolumes(after);
      setRoomAfter(roomOn(after, drive));
    } catch {
      // The drives are read again the next time.
    }
    onRan();
  };

  const failures = Object.values(steps ?? {}).filter((s) => s.state === "failed").length;
  const ran = steps !== null && !running;
  const busy = planning || running;

  return (
    <section
      className="flex flex-col gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-2)] p-3"
      data-testid="space-planner"
      aria-label={tr("cleanup_plan_title")}
    >
      {dialog}
      <header className="flex flex-wrap items-center gap-2">
        <Wand2 size={16} aria-hidden />
        <div className="min-w-0 flex-1 basis-[12rem]">
          <h2 className="text-sm font-semibold">{tr("cleanup_plan_title")}</h2>
          <p className="text-xs text-[var(--color-muted)]">{tr("cleanup_plan_hint")}</p>
        </div>
        <Button variant="ghost" size="sm" onClick={onClose} disabled={running}>
          {tr("close")}
        </Button>
      </header>

      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void makePlan();
        }}
      >
        <div className="w-32">
          <Input label={tr("cleanup_plan_size")} inputMode="decimal" value={size} onChange={(e) => setSize(e.target.value)} disabled={busy} />
        </div>
        {drives.length > 1 && (
          <Select
            block={false}
            label={tr("cleanup_plan_drive")}
            value={drive}
            disabled={busy}
            onChange={(e) => {
              setDrive(e.target.value === "extended" ? "extended" : "internal");
              setMade(null);
              setSteps(null);
            }}
            options={drives.map((d) => ({ value: d, label: tr(d === "internal" ? "storage_internal" : "storage_extended", { n: 1 }) }))}
          />
        )}
        <Button type="submit" size="sm" leftIcon={<ListChecks size={14} aria-hidden />} disabled={busy || !need || !leftovers} loading={planning}>
          {tr("cleanup_plan_make")}
        </Button>
      </form>
      {!leftovers && <p className="text-xs text-[var(--color-muted)]">{tr("cleanup_plan_wait_scan")}</p>}
      {planning && (
        <p aria-busy="true" className="flex items-center gap-2 text-xs text-[var(--color-muted)]">
          <Spinner size={12} />
          {tr("cleanup_plan_phase_games")}
        </p>
      )}
      {error !== null && <ErrorCard title={tr("cleanup_plan_failed")} error={error} />}

      {plan &&
        (plan.shortBytes === 0 ? (
          <Callout tone="success" title={tr("cleanup_plan_fits_title")}>
            {tr("cleanup_plan_fits_body")}
          </Callout>
        ) : (
          <>
            <p className="text-sm font-medium">{summary(tr, plan)}</p>
            <p className="text-xs tabular-nums text-[var(--color-muted)]">
              {tr("cleanup_plan_totals", { freed: formatBytes(plan.freedBytes), needed: formatBytes(plan.shortBytes) })}
            </p>
            {plan.missingBytes > 0 && !steps && (
              <Callout
                tone="warn"
                title={tr("cleanup_plan_short_title")}
                action={
                  // What the plan never offers by itself: a game with no copy to install again.
                  <Button size="sm" onClick={() => void navigate(LARGEST_GAMES_LINK)} data-testid="plan-other-games">
                    {tr("cleanup_plan_other_games", undefined, "Installed games, largest first")}
                  </Button>
                }
              >
                {plan.candidates.length === 0
                  ? tr("cleanup_plan_nothing")
                  : tr("cleanup_plan_short_body", { size: formatBytes(plan.missingBytes) })}
              </Callout>
            )}
            {(["leftover", "uninstall"] as const).map((kind) => {
              const rows = plan.candidates.filter((c) => c.kind === kind);
              if (rows.length === 0) return null;
              return (
                <section key={kind} className="rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)]">
                  <h3 className="border-b border-[var(--color-border)] px-3 py-2 text-sm font-semibold">
                    {tr(kind === "leftover" ? "cleanup_plan_group_leftovers" : "cleanup_plan_group_uninstall")}
                  </h3>
                  <ul className="divide-y divide-[var(--color-border)]">
                    {rows.map((c) => {
                      const step = steps?.[c.id];
                      return (
                        <li key={c.id}>
                          <label className="flex items-center gap-3 px-3 py-2">
                            <input
                              type="checkbox"
                              className="h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                              checked={plan.selected.has(c.id)}
                              disabled={busy || steps !== null}
                              onChange={(e) =>
                                setSelected((was) => {
                                  const next = new Set(was);
                                  if (e.target.checked) next.add(c.id);
                                  else next.delete(c.id);
                                  return next;
                                })
                              }
                              aria-label={c.label}
                            />
                            <span className="min-w-0 flex-1">
                              <span className="flex flex-wrap items-center gap-2 text-sm">
                                <span className="truncate font-medium" dir="auto">
                                  {c.label}
                                </span>
                                {step && (
                                  <Badge tone={STATE[step.state].tone} variant="soft">
                                    {tr(STATE[step.state].key)}
                                  </Badge>
                                )}
                              </span>
                              {c.kind === "uninstall" && (
                                <span className="block text-xs text-[var(--color-muted)]">
                                  {c.lastPlayedMs
                                    ? tr("cleanup_plan_played", { when: formatDate(c.lastPlayedMs, "date", lang) })
                                    : tr("cleanup_plan_played_unknown")}
                                </span>
                              )}
                              {step?.why && <span className="block text-xs text-[var(--color-bad)]">{step.why}</span>}
                            </span>
                            <span className="shrink-0 text-sm tabular-nums">{formatBytes(c.bytes)}</span>
                          </label>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              );
            })}
            {plan.candidates.some((c) => c.kind === "uninstall") && (
              <p className="text-[11px] text-[var(--color-muted)]">{tr("cleanup_plan_played_hint")}</p>
            )}
            {!steps && (
              <div className="flex justify-end">
                <Button variant="danger" size="sm" leftIcon={<Wand2 size={14} aria-hidden />} disabled={busy || plan.selected.size === 0} onClick={() => void run()}>
                  {tr("cleanup_plan_do_it")}
                </Button>
              </div>
            )}
          </>
        ))}
      {running && (
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-[var(--color-muted)]">
          <span className="flex items-center gap-2">
            <Spinner size={12} />
            {tr("cleanup_plan_running")}
          </span>
          <Button
            size="sm"
            leftIcon={<Square size={10} aria-hidden />}
            onClick={() => {
              stop.current = true;
            }}
          >
            {tr("cleanup_plan_stop")}
          </Button>
        </div>
      )}
      {ran && (
        <Callout
          tone={failures > 0 ? "warn" : "success"}
          title={failures > 0 ? tr("cleanup_plan_result_some", { count: failures }) : tr("cleanup_plan_result_ok")}
        >
          {roomAfter === null ? tr("cleanup_plan_result_room_unknown") : tr("cleanup_plan_result_room", { size: formatBytes(roomAfter) })}
        </Callout>
      )}
    </section>
  );
}
