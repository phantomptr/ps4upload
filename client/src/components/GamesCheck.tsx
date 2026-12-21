import { useState } from "react";
import { Loader2, ShieldCheck, Trash2 } from "lucide-react";
import { fixGamesHealth, listGames, scanGamesHealth, waitForJob, type Game, type HealthFinding } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { baseName } from "../lib/ps4Path";
import { errorWords, useActivity } from "../state/activity";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { ErrorCard } from "./ErrorCard";

interface Group {
  id: string;
  title: string;
  hint?: string;
  items: HealthFinding[];
  /** The button that clears them; left out where nothing can be done from here. */
  fix?: string;
}

/** The findings in the order shown, worst first. Games missing from the home screen have a card
 *  of their own (MissingGames). */
export function checkGroups(found: readonly HealthFinding[], tr: (k: string) => string): Group[] {
  const of = (kind: HealthFinding["kind"], fixable: boolean) => found.filter((f) => f.kind === kind && (f.fix !== null) === fixable);
  return [
    { id: "broken", title: tr("gamecheck_broken"), items: of("broken_entry", true), fix: tr("games_uninstall") },
    { id: "drive", title: tr("gamecheck_drive"), items: of("broken_entry", false) },
    { id: "patch", title: tr("gamecheck_patch"), items: of("orphan_patch", true), fix: tr("games_uninstall") },
    { id: "addons", title: tr("gamecheck_addons"), items: of("orphan_addcont", false) },
    { id: "leftover", title: tr("cleanup_kind_partial"), hint: tr("cleanup_kind_partial_hint"), items: of("leftover", true), fix: tr("delete") },
  ].filter((g) => g.items.length > 0);
}

/** Games that no longer start, and updates, add-ons and unfinished files left without their game.
 *  Looking only reads; each kind is cleared after a question. */
export function GamesCheck({ addr }: { addr: string }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [found, setFound] = useState<HealthFinding[] | null>(null);
  const [games, setGames] = useState<Game[]>([]);
  const [busy, setBusy] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  const [said, setSaid] = useState<{ ok: boolean; text: string } | null>(null);

  const nameOf = (f: HealthFinding) => {
    const name = games.find((g) => g.titleId === f.titleId)?.name;
    if (f.titleId) return name && name !== f.titleId ? `${name} (${f.titleId})` : f.titleId;
    return f.size > 0 ? `${baseName(f.path)} · ${formatBytes(f.size)}` : baseName(f.path);
  };
  const look = async () => {
    setBusy("look");
    setError(null);
    try {
      // Their names, where the PS4 still lists them; the title ID where it does not.
      const named = listGames(addr, false, { quiet: true }).catch(() => []);
      setFound(await scanGamesHealth(addr));
      setGames(await named);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy("");
    }
  };
  const check = () => {
    setSaid(null);
    return look();
  };
  const fix = async (g: Group) => {
    const ok = await confirm({
      title: tr("gamecheck_fix_title", { count: g.items.length }),
      body: [g.hint, tr("gamecheck_fix_body")].filter(Boolean).join(" "),
      details: g.items.map(nameOf),
      danger: true,
      confirmLabel: g.fix,
    });
    if (!ok) return;
    setBusy(g.id);
    setSaid(null);
    logAction(`games check: clear ${g.id} (${g.items.length})`);
    const { start, finish } = useActivity.getState();
    const act = start(g.id === "leftover" ? "delete" : "uninstall", g.items.length === 1 ? nameOf(g.items[0]) : g.title, { addr });
    try {
      const { failed, jobs } = await fixGamesHealth(addr, g.items.map((f) => f.id));
      const why = new Set<string>();
      let notDeleted = 0;
      for (const id of jobs) {
        const job = await waitForJob(addr, id);
        if (job !== "gone" && job.state === "done") continue;
        notDeleted++;
        why.add(job === "gone" ? tr("err_job_unknown") : job.error || job.state);
      }
      const done = Math.max(0, g.items.length - failed.size - notDeleted);
      const names = g.items.filter((f) => failed.has(f.id)).map(nameOf);
      const text = [
        done > 0 ? tr("gamecheck_fixed", { count: done }) : "",
        names.length ? tr("gamecheck_failed", { names: names.join(", ") }) : "",
        why.size ? `${tr("delete_failed")} ${[...why].join(" ")}` : "",
      ]
        .filter(Boolean)
        .join(" ");
      const ok = names.length === 0 && notDeleted === 0;
      finish(act, ok ? "done" : "failed", ok ? {} : { error: text });
      setSaid({ ok, text });
      // The lists of games are read again.
      if (done > 0 && g.id !== "leftover") await listGames(addr, true, { quiet: true }).catch(() => undefined);
      if (done > 0) useInstallQueue.setState((s) => ({ gamesChanged: s.gamesChanged + 1 }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setSaid({ ok: false, text: errorText(tr, e) });
    }
    await look();
  };

  const groups = checkGroups(found ?? [], tr);
  return (
    <Card
      title={tr("gamecheck_title")}
      actions={
        <Button onClick={() => void check()} disabled={busy !== ""}>
          {busy === "look" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <ShieldCheck className="h-4 w-4" aria-hidden />}
          {tr("gamecheck_go")}
        </Button>
      }
    >
      <div className="flex flex-col gap-3 text-sm" data-testid="games-check">
        <p className="text-[var(--color-muted)]">{tr("gamecheck_hint")}</p>
        {error && <ErrorCard words={error} onRetry={() => void check()} retrying={busy === "look"} />}
        {said && (
          <p role={said.ok ? "status" : "alert"} className={`error-text ${said.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
            {said.text}
          </p>
        )}
        {found && groups.length === 0 && !error && <p className="text-[var(--color-good)]">{tr("gamecheck_none")}</p>}
        {groups.map((g) => (
          <section key={g.id} aria-label={g.title} className="flex flex-col gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="min-w-0 flex-[1_1_12rem] font-medium">{`${g.title} (${g.items.length})`}</h3>
              {g.fix && (
                <Button
                  size="sm"
                  variant="danger"
                  loading={busy === g.id}
                  disabled={busy !== ""}
                  leftIcon={<Trash2 className="h-3.5 w-3.5" aria-hidden />}
                  onClick={() => void fix(g)}
                >
                  {g.fix}
                </Button>
              )}
            </div>
            {g.hint && <p className="text-xs text-[var(--color-muted)]">{g.hint}</p>}
            <ul className="flex flex-col gap-0.5 text-xs text-[var(--color-muted)]">
              {g.items.map((f) => (
                <li key={f.id} className="break-all" dir="auto">
                  {nameOf(f)}
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      {dialog}
    </Card>
  );
}
