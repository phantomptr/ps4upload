/**
 * Backup & Restore › Match another PS4: what the selected PS4 has that another saved one does not,
 * and copying it across. Games go on the other PS4's install list, which reads them from this PS4;
 * saves go one after another through the engine. Nothing there is replaced. What can't be copied is
 * listed to install again, from the person's own copies where the Collection has the whole game.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router";
import { GitCompareArrows, Send } from "lucide-react";
import { getCollection, type CollectionTitle } from "../api/collection";
import { compareConsoles, copyMissingSave, type MatchGame, type MatchResult, type MatchSave } from "../api/consoleMatch";
import { addToQueue, listTransfers, preflightInstall, type Transfer } from "../api/engine";
import { logAction } from "../lib/appLog";
import { ownCopy, partLabel, roomFor, saveKey, savesOf, whyKey } from "../lib/consoleMatch";
import { errorText, explainReason } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { Card } from "./Card";
import { EmptyState } from "./EmptyState";
import { ErrorCard, SuccessCard, WarningCard } from "./ErrorCard";
import { ProgressBar } from "./ProgressBar";
import { Select } from "./Select";

const nameOf = (c: SavedConsole) => c.name || c.addr;
const muted = "text-xs text-[var(--color-muted)]";

export function ConsoleMatch({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const others = useMemo(() => consoles.filter((c) => c.addr !== ps4.addr), [consoles, ps4.addr]);
  const [picked, setPicked] = useState("");
  // Never a PS4 removed from the list since it was picked.
  const other = others.find((o) => o.addr === picked) ?? others[0];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [result, setResult] = useState<{ to: SavedConsole; found: MatchResult; mine: CollectionTitle[] } | null>(null);
  // Another PS4 picked while two were read: that answer is dropped.
  const turn = useRef(0);
  useEffect(() => {
    turn.current += 1;
    setResult(null);
    setError(null);
    setBusy(false);
  }, [other?.addr]);

  if (!other) {
    return (
      <EmptyState
        icon={GitCompareArrows}
        title={tr("match_no_other")}
        action={
          <Link to="/connection" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
            {tr("nav_connection")}
          </Link>
        }
      />
    );
  }

  const compare = async () => {
    const mine = ++turn.current;
    setBusy(true);
    setError(null);
    logAction(`match: ${ps4.addr} against ${other.addr}`);
    try {
      const found = await compareConsoles(ps4.addr, other.addr, { quiet: true });
      // The Collection only adds where to install again from: without it the rest still helps.
      const again = found.games.some((g) => !g.copy);
      const own = again ? await getCollection(other.addr, { quiet: true }).catch(() => null) : null;
      if (turn.current === mine) setResult({ to: other, found, mine: own?.titles ?? [] });
    } catch (e) {
      if (turn.current === mine) setError(e);
    } finally {
      if (turn.current === mine) setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-4" data-testid="console-match">
      <Card title={tr("match_title", { from: nameOf(ps4) })} icon={GitCompareArrows}>
        <div className="flex flex-col gap-3 text-sm">
          <p className={muted}>
            {tr("match_hint")} {tr("match_untested")}
          </p>
          <div className="flex flex-wrap items-end gap-2">
            <Select
              block={false}
              label={tr("match_other")}
              value={other.addr}
              disabled={busy}
              onChange={(e) => setPicked(e.target.value)}
              options={others.map((o) => ({ value: o.addr, label: o.name ? `${o.name} (${o.addr})` : o.addr }))}
            />
            <Button variant="primary" loading={busy} disabled={busy} onClick={() => void compare()}>
              {tr("match_compare")}
            </Button>
          </div>
        </div>
      </Card>
      {error !== null && <ErrorCard title={tr("match_failed")} error={error} onRetry={() => void compare()} />}
      {result && (
        <>
          <Games from={ps4} to={result.to} found={result.found} mine={result.mine} />
          <Saves from={ps4} to={result.to} found={result.found} />
        </>
      )}
    </div>
  );
}

function Games({ from, to, found, mine }: { from: SavedConsole; to: SavedConsole; found: MatchResult; mine: CollectionTitle[] }) {
  const tr = useTr();
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [queued, setQueued] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const name = nameOf(to);
  const copies = found.games.filter((g) => g.copy);
  const again = found.games.filter((g) => !g.copy);
  if (found.games.length === 0) return <SuccessCard title={tr("match_games_none", { name })} />;

  const open = copies.filter((g) => !queued.has(g.titleId));
  const chosen = open.filter((g) => picked.has(g.titleId));
  // What is on its way there already takes room too.
  const onTheWay = copies.filter((g) => queued.has(g.titleId));
  const { need, fits } = roomFor([...onTheWay, ...chosen], found.free);
  const toggle = (id: string, on: boolean) =>
    setPicked((p) => {
      const next = new Set(p);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });

  const send = async () => {
    setBusy(true);
    setError(null);
    logAction(`match: ${chosen.length} game(s) from ${from.addr} to ${to.addr}`);
    const words = { update: tr("install_kind_update"), addon: tr("install_kind_addon") };
    try {
      for (const g of chosen) {
        for (const p of g.parts) await addToQueue(to.addr, "install", { src: p.src }, { label: partLabel(g, p, words) });
        setQueued((s) => new Set([...s, g.titleId]));
      }
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
      void useInstallQueue.getState().refresh();
    }
  };

  return (
    <Card title={tr("match_games", { n: found.games.length })}>
      <div className="flex flex-col gap-3 text-sm">
        {copies.length > 0 && (
          <>
            <Check
              label={tr("match_all")}
              checked={open.length > 0 && chosen.length === open.length}
              disabled={busy || open.length === 0}
              onChange={(on) => setPicked(new Set(on ? open.map((g) => g.titleId) : []))}
            />
            <ul className="flex max-h-80 flex-col gap-1 overflow-y-auto ps-4" data-testid="match-games">
              {copies.map((g) => (
                <li key={g.titleId}>
                  <Check
                    label={g.name}
                    checked={picked.has(g.titleId) && !queued.has(g.titleId)}
                    disabled={busy || queued.has(g.titleId)}
                    onChange={(on) => toggle(g.titleId, on)}
                    hint={[
                      queued.has(g.titleId) ? tr("match_queued") : `${g.titleId} · ${formatBytes(g.size)}`,
                      g.leftOut > 0 ? tr("match_left_out", { n: g.leftOut }) : "",
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  />
                </li>
              ))}
            </ul>
            <p className={muted}>{tr("match_games_note", { name })}</p>
            {chosen.length > 0 && !fits && (
              <Callout
                tone="warn"
                title={tr("copyto_no_room", { name, size: formatBytes(need), free: found.free === null ? "?" : formatBytes(found.free) })}
              />
            )}
            <div>
              <Button
                variant="primary"
                leftIcon={<Send className="h-4 w-4" aria-hidden />}
                loading={busy}
                disabled={busy || chosen.length === 0 || !fits}
                onClick={() => void send()}
              >
                {tr("match_send_games", { n: chosen.length })}
              </Button>
            </div>
            {queued.size > 0 && (
              <p role="status">
                {tr("match_queued")}: {queued.size}.{" "}
                <Link to="/transfers" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                  {tr("nav_transfers")}
                </Link>
              </p>
            )}
          </>
        )}
        {error !== null && <ErrorCard error={error} onDismiss={() => setError(null)} />}
        {again.length > 0 && (
          <section className="flex flex-col gap-2 border-t border-[var(--color-border)] pt-3" data-testid="match-again">
            <h3 className="font-semibold">{tr("match_again", { n: again.length })}</h3>
            <p className={muted}>{tr("match_again_note")}</p>
            <ul className="flex flex-col gap-2">
              {again.map((g) => (
                <InstallAgain key={g.titleId} game={g} to={to} paths={ownCopy(mine, g.titleId)} />
              ))}
            </ul>
          </section>
        )}
      </div>
    </Card>
  );
}

/** A game that can't be copied: why, and the person's own copy of it to install when there is one. */
function InstallAgain({ game, to, paths }: { game: MatchGame; to: SavedConsole; paths: string[] }) {
  const tr = useTr();
  const [state, setState] = useState<"" | "busy" | "queued">("");
  const [error, setError] = useState<string | null>(null);
  const install = async () => {
    setState("busy");
    setError(null);
    try {
      const check = await preflightInstall(to.addr, paths);
      // Room, system software, and nothing there already: what can't be told isn't gone ahead with.
      const wrong = check.items.flatMap((i) => i.checks).find((c) => c.state !== "ok");
      if (wrong) {
        const need = { name: nameOf(to), size: formatBytes(check.need), free: check.free === null ? "?" : formatBytes(check.free) };
        setError(
          wrong.check === "space"
            ? tr("copyto_no_room", need)
            : wrong.check === "firmware"
              ? tr("err_match_firmware")
              : wrong.check === "installed"
                ? tr("install_state_already")
                : tr("match_why_unreadable"),
        );
        setState("");
        return;
      }
      logAction(`match: own copy of ${game.titleId} to ${to.addr}`);
      for (const p of paths) await addToQueue(to.addr, "install", { src: p });
      setState("queued");
      void useInstallQueue.getState().refresh();
    } catch (e) {
      setError(errorText(tr, e));
      setState("");
    }
  };
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <span className="min-w-0 flex-1 basis-48">
        {game.name}
        <span className={`block ${muted}`}>
          {game.titleId} · {tr(whyKey(game.why))}
        </span>
        {error && (
          <span role="alert" className="block text-xs text-[var(--color-bad)]">
            {error}
          </span>
        )}
      </span>
      {state === "queued" ? (
        <span role="status" className={muted}>
          {tr("match_queued")}
        </span>
      ) : (
        paths.length > 0 && (
          <Button size="sm" loading={state === "busy"} disabled={state === "busy"} onClick={() => void install()}>
            {tr("match_from_collection")}
          </Button>
        )
      )}
    </li>
  );
}

interface CopyRun {
  usb: boolean;
  done: number;
  total: number;
  failed: { save: MatchSave; why: string }[];
  over: boolean;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Waits until these uploads ended; the first that did badly, or null. */
async function ended(ids: string[]): Promise<Transfer | null> {
  let misses = 0;
  for (;;) {
    try {
      const mine = (await listTransfers({ quiet: true })).filter((t) => ids.includes(t.id));
      misses = 0;
      const bad = mine.find((t) => t.state === "failed" || t.state === "cancelled");
      if (bad) return bad;
      if (mine.every((t) => t.state === "done")) return null;
    } catch (e) {
      if (++misses > 30) throw e;
    }
    await sleep(1000);
  }
}

function Saves({ from, to, found }: { from: SavedConsole; to: SavedConsole; found: MatchResult }) {
  const tr = useTr();
  const [copied, setCopied] = useState<ReadonlySet<string>>(new Set());
  const [run, setRun] = useState<CopyRun | null>(null);
  const stop = useRef(false);
  // Left: the save under way is finished, no other one starts.
  useEffect(
    () => () => {
      stop.current = true;
    },
    [],
  );
  const name = nameOf(to);
  const games = useMemo(() => new Map(found.games.map((g) => [g.titleId, g.name])), [found]);
  const left = (l: MatchSave[]) => l.filter((s) => !copied.has(saveKey(s)));
  const ready = left(savesOf(found, "copy"));
  const first = left(savesOf(found, "first_save"));
  const lost = new Set(savesOf(found, "no_user").map((s) => s.user));
  const running = !!run && !run.over;
  const usb = found.usb[0];

  const copyAll = async (todo: MatchSave[], drive?: string) => {
    stop.current = false;
    let now: CopyRun = { usb: !!drive, done: 0, total: todo.length, failed: [], over: false };
    setRun(now);
    for (const s of todo) {
      if (stop.current) break;
      const { start, finish } = useActivity.getState();
      const act = start("save_restore", games.get(s.titleId) ?? s.titleId, { addr: to.addr, detail: from.addr });
      let why: string | null = null;
      try {
        const ids = await copyMissingSave(from.addr, to.addr, s, drive, { quiet: true });
        followTransfers(act, ids);
        const bad = await ended(ids);
        if (bad) {
          const p = explainReason(bad.reason ?? bad.state, bad.error ?? "");
          why = tr(p.key, p.params);
        }
      } catch (e) {
        why = errorText(tr, e);
        finish(act, "failed", { error: errorWords(e) });
      }
      if (why === null) setCopied((c) => new Set([...c, saveKey(s)]));
      now = { ...now, done: now.done + 1, failed: why === null ? now.failed : [...now.failed, { save: s, why }] };
      setRun(now);
    }
    setRun({ ...now, over: true });
  };

  const rows = (l: MatchSave[]) => (
    <ul className="flex max-h-64 list-disc flex-col gap-0.5 overflow-y-auto ps-5">
      {l.map((s) => (
        <li key={saveKey(s)}>
          {games.get(s.titleId) ?? s.titleId}{" "}
          <span className={muted}>
            {[found.users.length > 1 ? found.users.find((u) => u.user === s.user)?.name : "", s.slots.join(", "), formatBytes(s.size)]
              .filter(Boolean)
              .join(" · ")}
          </span>
        </li>
      ))}
    </ul>
  );
  const saved = run ? run.done - run.failed.length : 0;

  return (
    <Card title={tr("match_saves")}>
      <div className="flex flex-col gap-3 text-sm" data-testid="match-saves">
        <p className={muted}>{tr("match_saves_note", { name })}</p>
        {lost.size > 0 && (
          <WarningCard
            title={tr("match_no_user", { name, users: found.users.filter((u) => lost.has(u.user)).map((u) => u.name).join(", ") })}
          />
        )}
        {ready.length === 0 && first.length === 0 && lost.size === 0 && !run && <p>{tr("match_saves_none")}</p>}
        {ready.length > 0 && !running && (
          <>
            {rows(ready)}
            <div>
              <Button variant="primary" onClick={() => void copyAll(ready)}>
                {tr("match_copy_saves", { n: ready.length })}
              </Button>
            </div>
          </>
        )}
        {run && running && (
          <div className="flex flex-col gap-2">
            <ProgressBar value={run.total ? Math.round((100 * run.done) / run.total) : 0} label={tr("match_saves")} />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span role="status">{tr("match_copying", { done: run.done, total: run.total })}</span>
              <Button size="sm" onClick={() => (stop.current = true)}>
                {tr("match_stop")}
              </Button>
            </div>
          </div>
        )}
        {run?.over && saved > 0 && (
          <SuccessCard title={run.usb ? tr("match_usb_done", { n: saved, name }) : tr("match_saves_done", { n: saved, name })} />
        )}
        {!!run?.failed.length && (
          <ul role="alert" className="flex flex-col gap-1 text-xs text-[var(--color-bad)]">
            {run.failed.map((f) => (
              <li key={saveKey(f.save)}>
                {games.get(f.save.titleId) ?? f.save.titleId}: {f.why}
              </li>
            ))}
          </ul>
        )}
        {first.length > 0 && !running && (
          <section className="flex flex-col gap-2 border-t border-[var(--color-border)] pt-3" data-testid="match-first-save">
            <h3 className="font-semibold">{tr("match_first_save", { n: first.length })}</h3>
            {rows(first)}
            <p className={muted}>{tr("match_first_save_note", { name, screen: tr("nav_saves") })}</p>
            {usb ? (
              <div>
                <Button onClick={() => void copyAll(first, usb)}>{tr("match_to_usb", { n: first.length })}</Button>
              </div>
            ) : (
              <p className={muted}>{tr("match_usb_plug", { name })}</p>
            )}
          </section>
        )}
      </div>
    </Card>
  );
}

function Check({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label className="flex min-h-9 items-center gap-3 has-[:disabled]:opacity-60">
      <input type="checkbox" className="shrink-0" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className="min-w-0">
        {label}
        {hint && <span className={`block ${muted}`}>{hint}</span>}
      </span>
    </label>
  );
}
