import { useEffect, useState, type FormEvent } from "react";
import { Download, Loader2, Search } from "lucide-react";
import {
  availableCheats,
  downloadCheat,
  listCheatRepos,
  listTransfers,
  searchCheatRepos,
  type CheatRepo,
  type CheatRepoEntry,
  type CheatsForGame,
} from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { logAction } from "../lib/appLog";
import { openExternal } from "../lib/desktop";
import { followTransfer } from "../lib/cheats";
import { errorText, explainReason, plainText } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type RowState = { state: "adding" } | { state: "done" } | { state: "failed"; text: string };

/** Cheat files from the community repositories: the ones for the games on the PS4, or a search,
 *  each added in a click (downloaded here, then copied to GoldHEN's folder). */
export function CheatRepoBrowser({ addr, onAdded }: { addr: string; onAdded: () => void }) {
  const tr = useTr();
  const [repos, setRepos] = useState<CheatRepo[]>([]);
  const [games, setGames] = useState<CheatsForGame[] | null>(null);
  const [found, setFound] = useState<CheatRepoEntry[] | null>(null);
  const [failed, setFailed] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [query, setQuery] = useState("");
  const [rows, setRows] = useState<Record<string, RowState>>({});

  useEffect(() => {
    listCheatRepos()
      .then(setRepos)
      .catch(() => {
        // The list of names is only for the credits line.
      });
  }, []);

  const forMyGames = async () => {
    setBusy(true);
    setError(null);
    setFound(null);
    try {
      const r = await availableCheats(addr);
      setGames(r.games);
      setFailed(r.failed);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const search = async (e: FormEvent) => {
    e.preventDefault();
    if (!query.trim()) return;
    setBusy(true);
    setError(null);
    setGames(null);
    try {
      const r = await searchCheatRepos(query.trim());
      setFound(r.entries);
      setFailed(r.failed);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  };

  const add = async (entry: CheatRepoEntry) => {
    const key = `${entry.repoId}/${entry.filename}`;
    setRows((r) => ({ ...r, [key]: { state: "adding" } }));
    const { start, finish } = useActivity.getState();
    const act = start("cheat_download", entry.filename, { addr, detail: entry.repoId });
    logAction(`cheats: download ${entry.filename} from ${entry.repoId}`);
    try {
      const a = await downloadCheat(addr, entry.repoId, entry.filename);
      const end = await followTransfer(a.id, () => listTransfers());
      if (end.state === "done") {
        setRows((r) => ({ ...r, [key]: { state: "done" } }));
        finish(act, "done");
        onAdded();
      } else {
        const text = plainText(tr, explainReason(end.reason, end.error));
        setRows((r) => ({ ...r, [key]: { state: "failed", text } }));
        finish(act, end.state === "cancelled" ? "stopped" : "failed", { error: end.error });
      }
    } catch (e) {
      setRows((r) => ({ ...r, [key]: { state: "failed", text: errorText(tr, e) } }));
      finish(act, "failed", { error: errorWords(e) });
    }
  };

  const entryRow = (e: CheatRepoEntry, showGame: boolean) => {
    const key = `${e.repoId}/${e.filename}`;
    const row = rows[key];
    return (
      <li key={key} className="flex flex-col gap-1 py-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0 flex-[1_1_12rem]">
            <p className="truncate font-mono text-sm" dir="ltr">
              {e.filename}
            </p>
            <p className="text-xs text-[var(--color-muted)]">
              {[
                showGame ? e.gameTitle || e.titleId : "",
                e.gameVersion ? tr("cheat_repo_for_version", { version: e.gameVersion }) : "",
                repos.find((r) => r.id === e.repoId)?.name ?? e.repoId,
              ]
                .filter(Boolean)
                .join(" · ")}
              {e.matches && (
                <span className="ms-2 font-medium text-[var(--color-good)]">{tr("cheat_repo_matches")}</span>
              )}
            </p>
          </div>
          <Button
            variant={e.matches ? "primary" : "secondary"}
            onClick={() => void add(e)}
            disabled={row?.state === "adding" || row?.state === "done"}
            aria-label={tr("cheat_repo_add_name", { name: e.filename })}
          >
            {row?.state === "adding" ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <Download className="h-4 w-4" aria-hidden />
            )}
            {tr(row?.state === "done" ? "cheat_repo_added" : "cheat_repo_add")}
          </Button>
        </div>
        {row?.state === "failed" && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {row.text}
          </p>
        )}
      </li>
    );
  };

  return (
    <Card title={tr("cheat_repo_title")}>
      <div className="flex flex-col gap-3">
        <p className="text-sm text-[var(--color-muted)]">{tr("cheat_repo_intro")}</p>
        <div className="flex flex-wrap gap-2">
          <Button variant="primary" onClick={() => void forMyGames()} disabled={busy}>
            {busy && games === null && found === null ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <Search className="h-4 w-4" aria-hidden />
            )}
            {tr("cheat_repo_for_my_games")}
          </Button>
        </div>
        <form onSubmit={(e) => void search(e)} className="flex flex-col gap-2 sm:flex-row sm:items-end">
          <label className="flex flex-1 flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("cheat_repo_search_label")}</span>
            <input
              className={fieldClass}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              autoComplete="off"
            />
          </label>
          <Button type="submit" disabled={busy || !query.trim()}>
            {tr("cheat_repo_search")}
          </Button>
        </form>

        {error !== null && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {errorText(tr, error)}
          </p>
        )}
        {failed.length > 0 && (
          <p className="text-xs text-[var(--color-warn)]">{tr("cheat_repo_some_failed", { count: failed.length })}</p>
        )}

        {games !== null &&
          (games.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("cheat_repo_none_for_games")}</p>
          ) : (
            <ul className="flex flex-col gap-3">
              {games.map((g) => (
                <li key={g.titleId} className="surface-panel p-3">
                  <p className="text-sm font-medium" dir="auto">
                    {g.name}{" "}
                    <span className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                      {g.titleId} · {tr("cheat_repo_installed_version", { version: g.version || "?" })}
                    </span>
                  </p>
                  <ul className="divide-y divide-[var(--color-border)]">{g.entries.map((e) => entryRow(e, false))}</ul>
                </li>
              ))}
            </ul>
          ))}

        {found !== null &&
          (found.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("cheat_repo_nothing_found")}</p>
          ) : (
            <ul className="divide-y divide-[var(--color-border)]">{found.map((e) => entryRow(e, true))}</ul>
          ))}

        {repos.length > 0 && (
          <p className="text-xs text-[var(--color-muted)]">
            {tr("cheat_repo_credits")}{" "}
            {repos.map((r, i) => (
              <span key={r.id}>
                {i > 0 && ", "}
                <a
                  href={r.url}
                  target="_blank"
                  rel="noreferrer"
                  onClick={(e) => {
                    e.preventDefault();
                    void openExternal(r.url);
                  }}
                  className="underline-offset-2 hover:underline" dir="ltr">
                  {r.name}
                </a>
              </span>
            ))}
          </p>
        )}
      </div>
    </Card>
  );
}
